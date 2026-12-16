// Idleterino twitch.js:501–544 keeps names across refreshes. Atauan live-status.js:60–83
// distinguishes a live channel, a confirmed end and an inconclusive lookup.
use super::{Channel, LivesPage, Platform};
#[cfg(feature = "lives-media")]
use crate::chrome_lives_auto::{PlaybackOwner, TwitchOwner};
use crate::chrome_restock::{self, PartnerNames, valid_live_channel_urls};
use gtk4::{gio, glib};
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::Path,
    process::Command,
    rc::Rc,
    time::{Duration, Instant},
};

const CHECK: Duration = Duration::from_secs(60);
const VALID: Duration = Duration::from_secs(180);
const PREVIEW_MISSING: &str = "302 https://static-cdn.jtvnw.net/ttv-static/404_preview-320x180.jpg";

#[derive(Default)]
pub(super) struct Directory {
    known: RefCell<BTreeMap<String, Status>>,
    busy: Cell<bool>,
    read_after: Cell<Option<Instant>>,
    last_feed: Cell<u64>,
    enabled: Cell<Option<bool>>,
}

#[derive(Default)]
struct Status {
    until: Option<Instant>,
    checked: Option<Instant>,
    offline_at: Option<Instant>,
    offline: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Setting {
    account: u8,
    enabled: bool,
}

fn read<T: serde::de::DeserializeOwned>(file: &Path) -> io::Result<T> {
    let mut data = Vec::new();
    fs::File::open(file)?.take(8193).read_to_end(&mut data)?;
    if data.len() > 8192 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(serde_json::from_slice(&data)?)
}

fn write(file: &Path, value: &impl Serialize) -> io::Result<()> {
    glib::file_set_contents_full(
        file,
        &serde_json::to_vec(value)?,
        glib::FileSetContentsFlags::CONSISTENT | glib::FileSetContentsFlags::DURABLE,
        0o600,
    )
    .map_err(io::Error::other)
}

impl Directory {
    fn learn(&self, urls: &[String], until: Option<Instant>) {
        if !valid_live_channel_urls("twitch", urls) {
            return;
        }
        let mut known = self.known.borrow_mut();
        for url in urls {
            let status = known.entry(url.clone()).or_default();
            // The game can seed playback, but only Twitch can reverse a confirmed end.
            if let Some(until) = until
                && !status.offline
            {
                status.until = Some(status.until.map_or(until, |current| current.max(until)));
            }
        }
    }

    fn online(&self, now: Instant) -> Vec<String> {
        self.known
            .borrow()
            .iter()
            .filter(|(_, state)| state.until.is_some_and(|t| t > now))
            .map(|(url, _)| url.clone())
            .collect()
    }

    fn observed(&self, url: &str, checked: Instant, live: Option<bool>) {
        if let Some(status) = self.known.borrow_mut().get_mut(url)
            && status.checked == Some(checked)
            && status.offline_at.is_none_or(|offline_at| checked > offline_at)
            && let Some(live) = live
        {
            status.offline = !live;
            status.until = live.then_some(checked + VALID);
            status.offline_at = (!live).then_some(checked);
        }
    }

    #[cfg(any(feature = "lives-media", test))]
    fn confirmed_offline(&self, url: &str, at: Instant) -> bool {
        let mut known = self.known.borrow_mut();
        let Some(status) = known.get_mut(url) else {
            return false;
        };
        status.checked = Some(at);
        status.offline_at = Some(at);
        status.offline = true;
        status.until = None;
        true
    }
}

impl LivesPage {
    #[cfg(feature = "lives-media")]
    pub(crate) fn confirm_twitch_offline(self: &Rc<Self>, owner: &TwitchOwner, url: &str) -> bool {
        if !owner.valid() || self.twitch_owner(owner.account).as_ref() != Some(owner) {
            return false;
        }
        let Some(channel) = Channel::link(url)
            .filter(|channel| channel.platform == Platform::Twitch && channel.url() == url)
        else {
            return false;
        };
        let Some(directory) = self.directory(owner.account) else {
            return false;
        };
        let canonical = channel.url();
        directory.learn(std::slice::from_ref(&canonical), None);
        let confirmed = directory.confirmed_offline(&canonical, Instant::now());
        #[cfg(feature = "lives-media")]
        if confirmed && self.shown_account.get() == owner.account && self.account.get() == owner.account
            && self.selected.borrow().as_ref() == Some(&channel)
        {
            self.cancel_selection_resume();
            self.selected.take();
            self.show_selection(false);
        }
        confirmed
    }

    fn directory(&self, account: u8) -> Option<&Directory> {
        self.twitch_directory
            .get(usize::from(account.checked_sub(1)?))
    }

    pub(crate) fn twitch_auto_enabled(&self, account: u8) -> bool {
        let Some((dir, state)) = self.auto_dir.as_deref().zip(self.directory(account)) else {
            return false;
        };
        if let Some(enabled) = state.enabled.get() {
            return enabled;
        }
        let path = dir.join(format!("conta-{account}-twitch-auto.json"));
        match read::<Setting>(&path) {
            Ok(setting) if setting.account == account => {
                state.enabled.set(Some(setting.enabled));
                setting.enabled
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                chrome_restock::playback_setting(dir, account, None)
            }
            _ => false,
        }
    }

    pub(crate) fn set_twitch_auto_enabled(&self, account: u8, enabled: bool) -> bool {
        let Some((dir, state)) = self.auto_dir.as_deref().zip(self.directory(account)) else {
            return false;
        };
        let path = dir.join(format!("conta-{account}-twitch-auto.json"));
        if write(&path, &Setting { account, enabled }).is_err() {
            return false;
        }
        state.enabled.set(Some(enabled));
        true
    }

    pub(crate) fn twitch_candidates(&self, account: u8) -> Vec<String> {
        self.directory(account)
            .map(|d| d.online(Instant::now()))
            .unwrap_or_default()
    }

    pub(crate) fn remember_twitch_partners(&self, account: u8, urls: &[String], until: Instant) {
        let Some(state) = self.directory(account) else {
            return;
        };
        if urls.is_empty() || !valid_live_channel_urls("twitch", urls) {
            return;
        }
        state.learn(urls, Some(until));
        // Persist names only. A restart must observe the provider again.
        if let Some(dir) = self.auto_dir.as_deref() {
            let path = dir.join(format!("conta-{account}-twitch-canais.json"));
            if read::<Vec<String>>(&path).ok().as_deref() != Some(urls)
                && write(&path, &urls).is_err()
            {
                self.error.show(
                    "Não foi possível guardar os canais.",
                    "A lista continua disponível nesta sessão.",
                );
            }
        }
    }

    pub(crate) fn update_twitch_directory(self: &Rc<Self>, account: u8) {
        let Some((dir, state)) = self.auto_dir.as_deref().zip(self.directory(account)) else {
            return;
        };
        let now = Instant::now();
        if state.read_after.get().is_none_or(|next| now >= next) {
            if state.read_after.get().is_none()
                && let Ok(urls) =
                    read::<Vec<String>>(&dir.join(format!("conta-{account}-twitch-canais.json")))
            {
                state.learn(&urls, None);
            }
            state.read_after.set(Some(now + Duration::from_secs(5)));
            if let Ok(feed) = read::<PartnerNames>(&PartnerNames::path(dir, account))
                && feed.account == account
                && feed.at > state.last_feed.get()
                && !feed.urls.is_empty()
                && valid_live_channel_urls("twitch", &feed.urls)
            {
                state.last_feed.set(feed.at);
                state.learn(&feed.urls, None);
            }
        }
        let Some(owner) = self.twitch_owner(account) else {
            return;
        };
        #[cfg(feature = "dev-logs")]
        self.sync_twitch_candidates(account, &state.online(now));
        if cfg!(test) || state.busy.get() {
            return;
        }
        let mut known = state.known.borrow_mut();
        let Some((url, status)) = known
            .iter_mut()
            .filter(|(_, s)| s.checked.is_none_or(|at| now.duration_since(at) >= CHECK))
            .min_by_key(|(_, s)| s.checked)
        else {
            return;
        };
        status.checked = Some(now);
        let url = url.clone();
        drop(known);
        state.busy.set(true);
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let channel = url.clone();
            let live = gio::spawn_blocking(move || lookup(&channel))
                .await
                .ok()
                .flatten();
            let Some(page) = weak.upgrade() else { return };
            let Some(state) = page.directory(account) else {
                return;
            };
            state.busy.set(false);
            if page.twitch_owner(account).as_ref() == Some(&owner) {
                // A moving player can corroborate an inconclusive lookup, never an explicit end.
                #[cfg(feature = "dev-logs")]
                let live = live.or_else(|| {
                    if state.known.borrow().get(&url)?.offline {
                        return None;
                    }
                    let channel = Channel::link(&url)?;
                    page.twitch_playing(account, &channel.name, Instant::now(), false)
                        .then_some(true)
                });
                state.observed(&url, now, live);
                #[cfg(feature = "lives-media")]
                if live == Some(false) && state.known.borrow().get(&url)
                    .is_some_and(|s| s.offline_at == Some(now))
                {
                    page.confirm_twitch_offline(&owner, &url);
                }
            }
        });
    }

    #[cfg(test)]
    pub(crate) fn fixture_twitch_live(&self, account: u8, urls: &[String]) {
        let state = self.directory(account).unwrap();
        for (url, s) in state.known.borrow_mut().iter_mut() {
            s.until = urls.contains(url).then(|| Instant::now() + VALID);
        }
    }
}

// Public channel metadata only. A missing tag or network error is not an offline event.
fn broadcast(html: &str, channel: &Channel) -> Option<bool> {
    let raw = html
        .split_once(r#"<script type="application/ld+json">"#)?
        .1
        .split_once("</script>")?
        .0;
    let data: serde_json::Value = serde_json::from_str(raw).ok()?;
    let graph = data.get("@graph")?.as_array()?;
    let profile = graph
        .iter()
        .find(|entry| entry["@type"] == "ProfilePage")?
        .get("mainEntity")?;
    if profile["url"] != channel.url() || profile["alternateName"] != channel.name {
        return None;
    }
    let mut videos = graph.iter().filter(|item| item["@type"] == "VideoObject");
    let video = videos.next()?;
    if videos.next().is_some() {
        return None;
    }
    let publication = &video["publication"];
    (video["embedUrl"].as_str()?.starts_with(&format!(
        "https://player.twitch.tv/?channel={}&",
        channel.name
    )) && publication["@type"] == "BroadcastEvent")
        .then(|| publication["isLiveBroadcast"].as_bool())
        .flatten()
}

fn lookup(url: &str) -> Option<bool> {
    let channel =
        Channel::link(url).filter(|c| c.platform == Platform::Twitch && c.url() == url)?;
    let request = || {
        let mut cmd = Command::new("/usr/bin/curl");
        cmd.args([
            "--disable",
            "--silent",
            "--fail",
            "--proto",
            "=https",
            "--max-time",
            "7",
        ]);
        cmd
    };
    let response = request()
        .args(["--max-filesize", "1048576", "--compressed", "--", url])
        .output()
        .ok()?;
    if !response.status.success() {
        return None;
    }
    let metadata = broadcast(std::str::from_utf8(&response.stdout).ok()?, &channel)?;
    let preview = format!(
        "https://static-cdn.jtvnw.net/previews-ttv/live_user_{}-320x180.jpg",
        channel.name
    );
    let head = request()
        .args([
            "--head",
            "--output",
            "/dev/null",
            "--write-out",
            "%{http_code} %{redirect_url}",
            "--",
            &preview,
        ])
        .output()
        .ok()?;
    let preview_head = head.status.success().then_some(head.stdout.as_slice());
    corroborated(Some(metadata), preview_head)
}

fn corroborated(metadata: Option<bool>, preview_head: Option<&[u8]>) -> Option<bool> {
    let preview_missing = preview_head.and_then(|head| {
        if head == PREVIEW_MISSING.as_bytes() { Some(true) }
        else if head.starts_with(b"200 ") { Some(false) }
        else { None }
    });
    match (metadata, preview_missing) {
        (Some(true), Some(false)) => Some(true),
        (Some(false), Some(true)) => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn twitch_directory_separates_identity_availability_and_unknown() {
        let a = Directory::default();
        let b = Directory::default();
        let url = "https://www.twitch.tv/alpha".to_owned();
        let now = Instant::now();
        a.learn(std::slice::from_ref(&url), None);
        a.learn(&["https://www.twitch.tv/alpha?x".into()], Some(now + VALID));
        assert!(a.online(now).is_empty());
        a.learn(std::slice::from_ref(&url), Some(now + VALID));
        let at = now;
        a.known.borrow_mut().get_mut(&url).unwrap().checked = Some(at);
        a.observed(&url, now - CHECK, Some(false));
        a.observed(&url, at, None);
        assert_eq!(a.online(now), [url.clone()]);
        assert!(b.online(now).is_empty());
        assert!(a.online(now + VALID).is_empty());
        a.observed(&url, at, Some(false));
        assert!(a.online(now).is_empty());
    }

    #[test]
    fn player_offline_releases_only_the_confirmed_channel_and_rejects_stale_lookup() {
        let dir = Directory::default();
        let url = "https://www.twitch.tv/alpha".to_owned();
        let now = Instant::now();
        dir.learn(std::slice::from_ref(&url), Some(now + VALID));
        dir.known.borrow_mut().get_mut(&url).unwrap().checked = Some(now);

        assert!(dir.confirmed_offline(&url, now + Duration::from_millis(1)));
        assert!(dir.online(now).is_empty());
        dir.observed(&url, now, Some(true));
        assert!(dir.online(now).is_empty(), "a lookup started before OFFLINE cannot revive the channel");

        let later = now + Duration::from_secs(1);
        dir.known.borrow_mut().get_mut(&url).unwrap().checked = Some(later);
        dir.observed(&url, later, Some(true));
        assert_eq!(dir.online(now), [url]);
    }

    #[test]
    fn metadata_and_preview_must_agree_before_provider_status_changes() {
        let missing = PREVIEW_MISSING.as_bytes();
        let present = b"200 https://static-cdn.jtvnw.net/previews-ttv/live_user_alpha-320x180.jpg";
        assert_eq!(corroborated(Some(true), Some(missing)), None);
        assert_eq!(corroborated(Some(false), Some(present)), None);
        assert_eq!(corroborated(Some(true), None), None);
        assert_eq!(corroborated(Some(true), Some(b"503 ")), None);
        assert_eq!(corroborated(Some(true), Some(b"302 unrelated")), None);
        assert_eq!(corroborated(None, Some(missing)), None);
        assert_eq!(corroborated(Some(true), Some(present)), Some(true));
        assert_eq!(corroborated(Some(false), Some(missing)), Some(false));
    }

    #[test]
    fn new_game_lists_cannot_postpone_twitch_or_revive_an_offline_channel() {
        let dir = Directory::default();
        let urls = ["https://www.twitch.tv/alpha".to_owned()];
        let now = Instant::now();
        dir.learn(&urls, Some(now + VALID));
        assert!(dir.known.borrow()[&urls[0]].checked.is_none());
        let checked = now - CHECK;
        dir.known.borrow_mut().get_mut(&urls[0]).unwrap().checked = Some(checked);
        dir.learn(&urls, Some(now + VALID));
        assert_eq!(dir.known.borrow()[&urls[0]].checked, Some(checked));
        dir.observed(&urls[0], checked, Some(false));
        dir.learn(&urls, Some(now + VALID));
        assert!(dir.online(now).is_empty());
        let later = checked + CHECK;
        dir.known.borrow_mut().get_mut(&urls[0]).unwrap().checked = Some(later);
        dir.observed(&urls[0], later, Some(true));
        assert_eq!(dir.online(now), urls);
    }

    #[test]
    fn twitch_public_response_requires_the_requested_login_and_its_live_event() {
        let profile = r#"<script type="application/ld+json">{"@graph":[{"@type":"ProfilePage","mainEntity":{"alternateName":"alpha","url":"https://www.twitch.tv/alpha"}},"#;
        let video = r#"{"@type":"VideoObject","embedUrl":"https://player.twitch.tv/?channel=alpha&parent=meta.tag","publication":{"@type":"BroadcastEvent","isLiveBroadcast":true}}]}</script>"#;
        let channel = Channel::link("https://www.twitch.tv/alpha").unwrap();
        let html = format!("{profile}{video}");
        assert_eq!(broadcast(&html, &channel), Some(true));
        assert_eq!(
            broadcast(&html.replace("channel=alpha", "channel=other"), &channel),
            None
        );
        assert_eq!(
            broadcast(&html.replace("Name\":\"alpha", "Name\":\"beta"), &channel),
            None
        );
        assert_eq!(
            broadcast(&html.replace("true", "false"), &channel),
            Some(false)
        );
        let no_video = r#"<script type="application/ld+json">{"@graph":[{"@type":"ProfilePage","mainEntity":{"alternateName":"alpha","url":"https://www.twitch.tv/alpha"}}]}</script>"#;
        assert_eq!(broadcast(no_video, &channel), None);
        assert_eq!(broadcast("", &channel), None);
    }
}
