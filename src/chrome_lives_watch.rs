// Idleterino d98ba6bb renderer/app.js:311–323 and platforms/twitch.js:573–576,948–955.
// The ring is an estimate. Only the existing verified balance readers report a gain.
use super::*;
use std::time::{Duration, Instant};
use webkit6::{WebView, prelude::*};

const CYCLE: u64 = 5 * 60;
const IDLE: u64 = 13 * 60;

#[derive(Clone, Copy, Default)]
struct Progress {
    state: &'static str,
    last: Option<Instant>,
    played: Duration,
    watched: Duration,
    unanswered: Duration,
    stalled: Duration,
    amount: Option<u64>,
    gain: Option<Instant>,
}

impl Progress {
    fn sample(&mut self, state: &'static str, now: Instant) {
        // A suspended compositor is neither observed playback nor a series of missed replies.
        let gap = self
            .last
            .map(|t| now.saturating_duration_since(t))
            .filter(|d| *d <= Duration::from_secs(3))
            .unwrap_or_default();
        if state == "pending" && matches!(self.state, "paused" | "notice" | "action") {
            return;
        }
        if state == "advancing" && self.state == "advancing" {
            self.played += gap;
            self.watched += gap;
        }
        // Atauan live-player-watchdog.js:4–29. A responsive document can have no
        // decoded frames. Never treat an advert, a user pause or sleep as a stall.
        let stalled = |s| matches!(s, "waiting" | "missing" | "error");
        if stalled(state) && stalled(self.state) && !gap.is_zero() {
            self.stalled += gap;
        } else {
            self.stalled = Duration::ZERO;
        }
        if state == "pending" && self.state == state && !gap.is_zero() {
            self.unanswered += gap;
        } else {
            self.unanswered = Duration::ZERO;
        }
        self.last = Some(now);
        self.state = state;
    }

    #[cfg(feature = "dev-logs")]
    fn needs_recycle(&self, age: Duration) -> bool {
        // Idleterino twitch.js:919–941,1034–1040. One pending request spans three
        // 30 s deadlines spaced a minute apart. Never issue probes in parallel.
        (self.state == "pending" && self.unanswered.as_secs() >= 30 + 2 * 60 && age.as_secs() > 180)
            || self.state == "advancing" && age.as_secs() >= 3 * 3600
    }

    fn balance(&mut self, value: u64, now: Instant) {
        if self.amount.replace(value).is_some_and(|old| value > old) {
            self.gain = Some(now);
            self.played = Duration::ZERO;
            self.last = Some(now);
        }
    }

    fn status(self) -> (&'static str, &'static str) {
        let seconds = self.played.as_secs();
        match self.state {
            "paused" => ("Pausado", "waiting"),
            "notice" => ("Intervalo", "waiting"),
            "action" => ("Ver aviso", "late"),
            "error" => ("Falha no vídeo", "late"),
            "advancing" if self.amount.is_none() => ("Lendo saldo", "waiting"),
            "advancing" if seconds >= IDLE => ("Sem ganho", "late"),
            "advancing" => ("Ativo", "active"),
            _ => ("Iniciando", "waiting"),
        }
    }
}

#[cfg(feature = "dev-logs")]
fn rotation_countdown(deadline: Option<Instant>, now: Instant) -> Option<String> {
    let seconds = deadline?.saturating_duration_since(now).as_secs();
    Some(if seconds == 0 {
        "Avaliação do rodízio prevista agora; pode manter este canal.".into()
    } else {
        format!(
            "Próxima avaliação do rodízio em {}:{:02}; pode manter este canal.",
            seconds / 60,
            seconds % 60
        )
    })
}

// Idleterino renderer/app.js:299–307. The CDN request never uses the login session.
#[derive(Default)]
struct Thumbnail {
    bucket: Cell<Option<u64>>,
    loading: Cell<bool>,
    texture: RefCell<Option<gtk::gdk::Texture>>,
}

impl Thumbnail {
    fn display(self: &Rc<Self>, slot: &idleterino::Preview, url: &str) {
        let picture = &slot.image;
        let bucket = std::time::UNIX_EPOCH
            .elapsed()
            .unwrap_or_default()
            .as_secs()
            / CYCLE;
        if self.bucket.get() != Some(bucket) {
            self.bucket.set(Some(bucket));
            let target = Rc::downgrade(self);
            let Some(channel) = Channel::link(url).filter(|c| c.platform == Platform::Twitch)
            else {
                slot.thumbnail.set(false);
                picture.set_paintable(gtk::gdk::Paintable::NONE);
                return;
            };
            let name = channel.name;
            self.loading.set(true);
            gtk::glib::MainContext::default().spawn_local(async move {
                let image = Self::get(&name, bucket).await;
                if let Some(target) = target.upgrade().filter(|t| t.bucket.get() == Some(bucket)) {
                    target.loading.set(false);
                    target.texture.replace(image);
                }
            });
        }
        let paintable = self.texture.borrow();
        slot.thumbnail.set(self.loading.get() && paintable.is_none());
        if picture.paintable().as_ref() != paintable.as_ref().map(|p| p.upcast_ref()) {
            picture.set_paintable(paintable.as_ref());
        }
    }

    async fn get(channel: &str, bucket: u64) -> Option<gtk::gdk::Texture> {
        #[cfg(test)]
        if std::env::var_os("FIXTURE_LOCAL_LOADS").is_some() {
            let color = if channel == "alpha" {
                [26, 74, 102]
            } else {
                [105, 53, 100]
            };
            return Some(
                gtk::gdk::MemoryTexture::new(
                    1,
                    1,
                    gtk::gdk::MemoryFormat::R8g8b8,
                    &gtk::glib::Bytes::from_owned(color),
                    3,
                )
                .upcast(),
            );
        }
        let url = format!(
            "https://static-cdn.jtvnw.net/previews-ttv/live_user_{channel}-320x180.jpg?t={bucket}"
        );
        let bytes = gtk::gio::spawn_blocking(move || {
            let result = std::process::Command::new("/usr/bin/curl")
                .args([
                    "--disable",
                    "--silent",
                    "--fail",
                    "--max-time",
                    "7",
                    "--max-filesize",
                    "262144",
                    "--",
                    &url,
                ])
                .output()
                .ok()?;
            (result.status.success() && result.stdout.starts_with(&[0xff, 0xd8, 0xff]))
                .then_some(result.stdout)
        })
        .await
        .ok()??;
        let image = gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from_owned(bytes)).ok()?;
        (image.width() == 320 && image.height() == 180).then_some(image)
    }
}

// Idleterino twitch.js:1226–1249, main.js:451. A desktop inhibitor is temporary.
// Do not touch the screensaver, DPMS, DBus policy or compositor settings.
#[cfg(feature = "dev-logs")]
pub(crate) struct TwitchPower {
    app: gtk::glib::WeakRef<gtk::Application>,
    cookie: Option<u32>,
    last: (std::time::SystemTime, Instant),
}

#[cfg(feature = "dev-logs")]
impl TwitchPower {
    pub(crate) fn new(app: &gtk::Application) -> Self {
        Self {
            app: app.downgrade(),
            cookie: None,
            last: (std::time::SystemTime::now(), Instant::now()),
        }
    }

    fn resumed(wall: Duration, running: Duration) -> bool {
        wall.saturating_sub(running) >= Duration::from_secs(15)
    }

    pub(crate) fn tick(&mut self, page: &Rc<LivesPage>) {
        let now = (std::time::SystemTime::now(), Instant::now());
        let (wall, monotonic) = std::mem::replace(&mut self.last, now);
        if Self::resumed(
            now.0.duration_since(wall).unwrap_or_default(),
            now.1.saturating_duration_since(monotonic),
        ) {
            page.twitch_after_sleep();
        }
        let requested = page.twitch_inhibit_requested(now.1);
        if requested && self.cookie.is_none() {
            if let Some(app) = self.app.upgrade() {
                // Zero means unsupported. Retry on the next activation, never every tick.
                let cookie = app.inhibit(
                    gtk::Window::NONE,
                    gtk::ApplicationInhibitFlags::SUSPEND,
                    Some("Reprodução da Twitch no PokéHUB"),
                );
                self.cookie = Some(cookie);
                if cookie == 0 {
                    eprintln!("Twitch: proteção contra suspensão indisponível neste ambiente.");
                }
            }
        } else if !requested {
            self.release();
        }
    }
    fn release(&mut self) {
        if let Some(cookie) = self.cookie.take().filter(|id| *id != 0)
            && let Some(app) = self.app.upgrade()
        {
            app.uninhibit(cookie);
        }
    }
}

#[cfg(feature = "dev-logs")]
impl Drop for TwitchPower {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(feature = "dev-logs")]
impl LivesPage {
    #[cfg(test)]
    pub(crate) fn fixture_keep_awake(&self, slot: u8, value: bool, at: Instant) -> bool {
        self.program.borrow_mut()[usize::from(slot - 1)]
            .saved
            .prefs
            .keep_awake = value;
        self.twitch_inhibit_requested(at)
    }
    pub(super) fn twitch_inhibit_requested(&self, now: Instant) -> bool {
        let accounts = self.program.borrow();
        accounts.iter().enumerate().any(|(i, a)| {
            if !a.saved.prefs.keep_awake {
                return false;
            }
            let slot = (i + 1) as u8;
            let Some(owner) = self.twitch_owner(slot) else {
                return false;
            };
            if !a.matches_owner(&owner) {
                return false;
            }
            self.watches.borrow().iter().any(|w| {
                w.account == slot
                    && w.progress.state == "advancing"
                    && w.progress.last.is_some_and(|last| {
                        now.saturating_duration_since(last) <= Duration::from_secs(3)
                    })
                    && w.url
                        .strip_prefix("https://www.twitch.tv/")
                        .is_some_and(|slug| a.partners.contains(slug))
                    && w.player
                        .upgrade()
                        .is_some_and(|view| self.current_player(w, &view))
            })
        })
    }
    pub(super) fn twitch_after_sleep(self: &Rc<Self>) {
        // Wake invalidates short monotonic leases. Preserve actual receipts, user
        // pauses and the selected player. The normal dispatcher rechecks each account.
        self.points.cancel();
        if let Some(task) = self.store_task.take() {
            task.abort();
        }
        let rechecking = self.auto_twitch_foreground_waiting.replace(false)
            || self.profile_recheck.borrow().is_some();
        self.cancel_profile_recheck();
        self.cancel_auto_twitch_work();
        for slot in 1..=4 {
            self.revoke_twitch_profile(slot);
        }
        self.auto_twitch_next.replace(Default::default());
        self.twitch_menu.popdown();
        for (i, a) in self.program.borrow_mut().iter_mut().enumerate() {
            if a.file.is_none() {
                continue;
            }
            a.trial = None;
            a.outside.clear();
            for data in a.channels.values_mut() {
                data.balance_at = None;
                data.offers_at = None;
                data.shop_checked = None;
            }
            self.reset_watch_balances((i + 1) as u8);
        }
        if self.login_owner.get().is_none()
            && self.root.is_mapped()
            && (rechecking || self.points.viewer.borrow().is_some())
        {
            self.recheck_twitch_profile();
        }
    }
}

#[cfg(all(test, feature = "dev-logs"))]
#[test]
fn wake_requires_time_missing_from_the_monotonic_clock() {
    let s = Duration::from_secs;
    assert!(TwitchPower::resumed(s(302), s(2)));
    assert!(!TwitchPower::resumed(s(302), s(302)));
    assert!(!TwitchPower::resumed(s(0), s(60)));
    assert!(!TwitchPower::resumed(s(15), s(2)));
}

pub(super) struct Watch {
    player: gtk::glib::WeakRef<WebView>,
    account: u8,
    url: String,
    progress: Progress,
    retried: bool,
    #[cfg(feature = "dev-logs")]
    opened: Instant,
    #[cfg(feature = "dev-logs")]
    next_follow_probe: Option<Instant>,
    photo: Rc<Thumbnail>,
}

impl LivesPage {
    // Idleterino d98ba6bb twitch.js:850,862,1358–1369. Keep the same view and
    // use Atauan live-media-controls.js:6–16 for per-player sound.
    pub(super) fn silence_twitch(&self) {
        for view in self
            .watches
            .borrow()
            .iter()
            .filter_map(|w| w.player.upgrade())
        {
            if !view.is_muted() {
                view.set_is_muted(true);
            }
        }
    }

    fn control_target(&self, button: &gtk::Button) -> Option<(WebView, String)> {
        let slot = self
            .previews
            .iter()
            .find(|s| &s.footer.sound == button || &s.footer.pause == button)?;
        let view = slot.footer.player.upgrade()?;
        let account = self.shown_account.get();
        if self.account.get() != account
            || !self.root.is_mapped()
            || !self.twitch_pair.get()
            || !button.is_mapped()
            || !view.is_mapped()
            || view.is_loading()
            || self.video_cover.is_visible()
            || self
                .media_sessions
                .borrow()
                .get(usize::from(account.checked_sub(1)?))?
                .as_ref()
                != Some(&view.network_session()?)
        {
            return None;
        }
        let watches = self.watches.borrow();
        let watch = watches
            .iter()
            .find(|w| w.account == account && w.player.upgrade().as_ref() == Some(&view))?;
        let channel = Channel::link(&watch.url).filter(|c| c.platform == Platform::Twitch)?;
        let expected = channel.direct_routes().player;
        let manual = self.direct_focused(account, &view)
            && self.loaded_channel.borrow().as_ref() == Some(&channel);
        if (!manual && !self.direct_registered(account, &watch.url, &view))
            || view.uri().as_deref() != Some(&expected)
        {
            return None;
        }
        Some((view, expected))
    }

    pub(super) fn player_control(self: &Rc<Self>, button: &gtk::Button, sound: bool) {
        let Some((view, url)) = self.control_target(button) else {
            return;
        };
        if sound && !view.is_muted() {
            view.set_is_muted(true);
            return;
        }
        let play = self
            .previews
            .iter()
            .any(|slot| slot.footer.pause == *button && slot.footer.paused.get());
        let action = if sound {
            "video.muted=false; if (video.volume===0) video.volume=0.3; return !video.muted;"
        } else if play {
            "if(video.paused) await video.play(); return !video.paused;"
        } else {
            "video.pause(); return video.paused;"
        };
        let script = format!(
            r#"
            if (window!==top || location.href!=={} ||
                [...document.querySelectorAll('[aria-modal="true"],[role="alertdialog"],dialog[open],[data-a-target="player-overlay-content-gate"],[data-a-target="video-ad-label"],[data-a-target="content-classification-gate-overlay-start-watching-button"],[data-a-target="player-overlay-mature-accept"]')].some(n=>n.getClientRects().length)) return false;
            const videos=document.querySelectorAll('video');
            if (videos.length!==1 || videos[0].error) return false;
            const video=videos[0];
            {action}
        "#,
            serde_json::to_string(&url).expect("player route")
        );
        let weak = Rc::downgrade(self);
        let owner = view.downgrade();
        let control = button.downgrade();
        let revision = self.video_recovery_revision.get();
        view.call_async_javascript_function(
            &script,
            None,
            Some("pokehub-direct-player"),
            None,
            gtk::gio::Cancellable::NONE,
            move |result| {
                let (Some(page), Some(button), Some(view)) =
                    (weak.upgrade(), control.upgrade(), owner.upgrade())
                else {
                    return;
                };
                if page.video_recovery_revision.get() != revision
                    || page.control_target(&button) != Some((view.clone(), url))
                {
                    return;
                }
                if result.is_ok_and(|v| v.is_boolean() && v.to_boolean()) {
                    if sound {
                        page.silence_twitch();
                        view.set_is_muted(false);
                    } else {
                        page.sample_video(&view, if play { "waiting" } else { "paused" });
                    }
                } else {
                    page.error
                        .show("Controle indisponível.", "Confira o vídeo do canal.");
                }
            },
        );
    }

    pub(super) fn track_video(&self, view: &WebView, account: u8, url: &str) {
        let mut watches = self.watches.borrow_mut();
        watches.retain(|w| {
            !(w.account == account && w.url == url)
                && w.player.upgrade().is_some_and(|v| v.parent().is_some())
        });
        if url.starts_with("https://www.twitch.tv/") {
            watches.push(Watch {
                player: view.downgrade(),
                account,
                url: url.into(),
                progress: Progress::default(),
                retried: false,
                #[cfg(feature = "dev-logs")]
                opened: Instant::now(),
                #[cfg(feature = "dev-logs")]
                next_follow_probe: None,
                photo: Rc::default(),
            });
        }
    }

    pub(super) fn refresh_thumbnail(&self, slot: &idleterino::Preview, view: &WebView) {
        if let Some(watch) = self.watches.borrow().iter().find(|watch| {
            watch.player.upgrade().as_ref() == Some(view)
                && watch.account == self.shown_account.get()
        }) {
            watch.photo.display(slot, &watch.url);
        } else {
            slot.thumbnail.set(false);
            slot.image.set_paintable(gtk::gdk::Paintable::NONE);
        }
    }

    fn current_player(&self, watch: &Watch, view: &WebView) -> bool {
        let Some(channel) = Channel::link(&watch.url) else {
            return false;
        };
        let account = watch.account;
        channel.platform == Platform::Twitch
            && channel.url() == watch.url
            && view.parent().is_some()
            && view.uri().as_deref() == Some(channel.direct_routes().player.as_str())
            && (self.direct_registered(account, &watch.url, view)
                || (self.account.get() == account
                    && self.shown_account.get() == account
                    && self.direct_focused(account, view)
                    && self.loaded_channel.borrow().as_ref() == Some(&channel)
                    && self.media_sessions.borrow()[usize::from(account - 1)]
                        .as_ref()
                        .is_some_and(|s| view.network_session().as_ref() == Some(s))))
    }

    pub(super) fn sample_video(self: &Rc<Self>, view: &WebView, state: &'static str) {
        let mut watches = self.watches.borrow_mut();
        let Some(watch) = watches
            .iter_mut()
            .find(|w| w.player.upgrade().as_ref() == Some(view))
        else {
            return;
        };
        let owner = self.twitch_owner(watch.account);
        if state == "reset" || owner.is_none() || !self.current_player(watch, view) {
            watch.progress = Progress::default();
        } else {
            if state == "offline" && let Some(owner) = &owner {
                let url = watch.url.clone();
                watch.progress = Progress::default();
                drop(watches);
                self.confirm_twitch_offline(owner, &url);
                return;
            }
            #[cfg(feature = "dev-logs")]
            let before = watch.progress.watched;
            watch.progress.sample(state, Instant::now());
            if state == "advancing" {
                watch.retried = false;
                #[cfg(feature = "dev-logs")]
                if let Some(owner) = owner.as_ref() {
                    self.follow_playing_channel(watch, view, owner);
                }
            }
            #[cfg(feature = "dev-logs")]
            if watch.progress.watched > before
                && let Some(slug) = watch.url.strip_prefix("https://www.twitch.tv/")
                && let Ok(mut accounts) = self.program.try_borrow_mut()
                && let Some(a) = accounts.get_mut(usize::from(watch.account.saturating_sub(1)))
                && owner.as_ref().is_some_and(|o| a.matches_owner(o))
                && a.partners.contains(slug)
                && let Some(data) = a.channels.get_mut(slug)
            {
                data.watched += watch.progress.watched - before;
            }
        }
        if watch.account == self.shown_account.get() && watch.account == self.account.get() {
            for slot in &self.previews {
                slot.footer.update(self, view, watch.progress);
                if slot.photo.is_visible() && slot.footer.player.upgrade().as_ref() == Some(view) {
                    watch.photo.display(slot, &watch.url);
                }
            }
        }
        if watch.retried
            || watch.progress.stalled < Duration::from_secs(3 * 60)
            || view.is_loading()
            || view.parent().is_none()
            || !view.is_visible()
        {
            return;
        }
        if !self.twitch_candidates(watch.account).contains(&watch.url) {
            return;
        }
        // A new load resets Progress but must not grant another retry before playback.
        watch.retried = true;
        drop(watches);
        view.reload();
    }

    #[cfg(all(test, feature = "dev-logs"))]
    pub(crate) fn fixture_stalled(&self, view: &WebView) -> bool {
        let mut watches = self.watches.borrow_mut();
        let w = watches
            .iter_mut()
            .find(|w| w.player.upgrade().as_ref() == Some(view))
            .unwrap();
        if w.progress.state != "missing" {
            return false;
        }
        w.progress.stalled = Duration::from_secs(180);
        true
    }

    pub(super) fn watch_balance(&self, account: u8, channel: &Channel, value: u64) {
        if channel.platform != Platform::Twitch
            || !idleterino::enabled()
            || self.twitch_owner(account).is_none()
        {
            return;
        }
        #[cfg(feature = "dev-logs")]
        self.track_points(account, &channel.name, value);
        let url = channel.url();
        if let Some(watch) = self
            .watches
            .borrow_mut()
            .iter_mut()
            .find(|w| w.account == account && w.url == url)
            && let Some(view) = watch.player.upgrade()
            && self.current_player(watch, &view)
        {
            watch.progress.balance(value, Instant::now());
        }
    }

    #[cfg(feature = "dev-logs")]
    pub(super) fn advancing_channels(&self, slot: u8, at: Instant) -> std::collections::BTreeSet<String> {
        self.watches.borrow().iter().filter(|w| w.account == slot)
            .filter_map(|w| Channel::link(&w.url))
            .filter(|c| self.twitch_playing(slot, &c.name, at, false))
            .map(|c| c.name).collect()
    }

    #[cfg(feature = "dev-logs")]
    pub(super) fn advancing_twitch(&self, account: u8, slug: &str, at: Instant) -> bool {
        self.twitch_playing(account, slug, at, true)
    }

    #[cfg(feature = "dev-logs")]
    pub(super) fn twitch_playing(
        &self,
        account: u8,
        slug: &str,
        at: Instant,
        need_points: bool,
    ) -> bool {
        if self.twitch_owner(account).is_none() {
            return false;
        }
        let Some(c) = Channel::named(Platform::Twitch, slug) else {
            return false;
        };
        let url = c.url();
        self.watches.borrow().iter().any(|w| {
            w.account == account
                && w.url == url
                && w.progress.state == "advancing"
                && (!need_points
                    || (w.progress.amount.is_some() && w.progress.played.as_secs() < IDLE))
                && w.progress.last.is_some_and(|last| {
                    at.saturating_duration_since(last) <= Duration::from_secs(3)
                })
                && w.player
                    .upgrade()
                    .is_some_and(|v| self.current_player(w, &v))
        })
    }

    #[cfg(feature = "dev-logs")]
    pub(crate) fn playing_pair(&self, slot: u8, starting: bool) -> Option<program::Pair> {
        let i = usize::from(slot.checked_sub(1)?);
        let owner = self.twitch_owner(slot)?;
        let states = self.program.borrow();
        let a = states.get(i)?;
        if !a.matches_owner(&owner) || a.saved.prefs.limit != 2 {
            return None;
        }
        let sessions = self.media_sessions.borrow();
        let session = sessions.get(i)?.as_ref()?;
        let now = Instant::now();
        let mut pair = Vec::new();
        for w in self.watches.borrow().iter().filter(|w| w.account == slot) {
            let Some(v) = w.player.upgrade().filter(|v| v.parent().is_some()) else {
                continue;
            };
            let c = Channel::link(&w.url)?;
            let focused =
                self.direct_focused(slot, &v) && self.loaded_channel.borrow().as_ref() == Some(&c);
            if !focused && !self.direct_registered(slot, &w.url, &v) {
                continue;
            }
            if !a.partners.contains(&c.name)
                || v.network_session().as_ref() != Some(session)
                || v.uri().as_deref() != Some(c.direct_routes().player.as_str())
                || w.progress.amount.is_none()
                || w.progress
                    .last
                    .is_none_or(|last| now.saturating_duration_since(last) > Duration::from_secs(3))
                || (w.progress.state != "advancing"
                    && (starting || !matches!(w.progress.state, "notice" | "waiting")))
            {
                return None;
            }
            a.channels.get(&c.name)?.recent_balance(now)?;
            pair.push((c.name, w.opened));
        }
        pair.sort_unstable();
        let pair: program::Pair = pair.try_into().ok()?;
        (pair[0].0 != pair[1].0).then_some(pair)
    }

    #[cfg(feature = "dev-logs")]
    pub(super) fn recycle_twitch(&self, account: u8, url: &str, now: Instant) -> bool {
        if self.twitch_owner(account).is_none() {
            return false;
        }
        self.watches.borrow().iter().any(|watch| {
            watch.account == account
                && watch.url == url
                && watch
                    .progress
                    .needs_recycle(now.saturating_duration_since(watch.opened))
                && watch.player.upgrade().is_some_and(|v| {
                    !self.direct_focused(account, &v) && self.current_player(watch, &v)
                })
        })
    }
    #[cfg(feature = "dev-logs")]
    pub(super) fn stalled_twitch(&self, account: u8, url: &str) -> bool {
        if self.twitch_owner(account).is_none() {
            return false;
        }
        self.watches.borrow().iter().any(|w| {
            w.account == account
                && w.url == url
                && w.player
                    .upgrade()
                    .is_some_and(|view| self.current_player(w, &view))
                && w.progress.amount.is_some()
                && w.progress.state == "advancing"
                && w.progress.played.as_secs() >= IDLE
        })
    }
    pub(super) fn reset_watch_balances(&self, account: u8) {
        for watch in self
            .watches
            .borrow_mut()
            .iter_mut()
            .filter(|w| w.account == account)
        {
            watch.progress = Progress::default();
            if let Some(view) = watch.player.upgrade() {
                for slot in &self.previews {
                    slot.footer.update(self, &view, watch.progress);
                }
            }
        }
    }
}

pub(super) struct Footer {
    pub(super) root: gtk::Box,
    pub(super) caption: gtk::Label,
    pub(super) status: gtk::Label,
    #[cfg(feature = "dev-logs")]
    pub(super) metrics: gtk::Label,
    player: gtk::glib::WeakRef<WebView>,
    pub(super) sound: gtk::Button,
    pub(super) pause: gtk::Button,
    paused: Cell<bool>,
    ring: gtk::DrawingArea,
    seconds: Rc<Cell<u64>>,
}

impl Footer {
    pub(super) fn new() -> Self {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        root.add_css_class("lives-watch-info");
        root.set_visible(false);
        let dial = gtk::Overlay::new();
        dial.set_valign(gtk::Align::Center);
        let ring = gtk::DrawingArea::new();
        ring.set_content_width(38);
        ring.set_content_height(38);
        let seconds = Rc::new(Cell::new(0));
        let progress = seconds.clone();
        ring.set_draw_func(move |_, cr, width, height| {
            use std::f64::consts::{FRAC_PI_2, TAU};
            let r = f64::from(width.min(height)) / 2.0 - 2.0;
            cr.translate(f64::from(width) / 2., f64::from(height) / 2.);
            cr.set_line_width(3.0);
            cr.set_source_rgb(0.31, 0.34, 0.38);
            cr.arc(0., 0., r, 0., TAU);
            let _ = cr.stroke();
            cr.set_source_rgb(0.79, 1., 0.28);
            cr.arc(
                0.,
                0.,
                r,
                -FRAC_PI_2,
                -FRAC_PI_2 + TAU * progress.get() as f64 / CYCLE as f64,
            );
            let _ = cr.stroke();
        });
        dial.set_child(Some(&ring));
        let goal = label("+10", "lives-watch-goal");
        goal.set_halign(gtk::Align::Center);
        dial.add_overlay(&goal);
        let hint = "Estimativa de 10 pontos a cada 5 minutos de vídeo. Só o aumento do saldo confirma o ganho.";
        dial.set_tooltip_text(Some(hint));
        goal.update_property(&[gtk::accessible::Property::Label(hint)]);
        dial.set_halign(gtk::Align::Center);
        root.append(&dial);
        let status = label("", "lives-watch-state");
        status.set_xalign(0.);
        status.set_ellipsize(gtk::pango::EllipsizeMode::End);

        let info = gtk::Box::new(gtk::Orientation::Vertical, 0);
        info.set_valign(gtk::Align::Start);
        info.set_hexpand(true);
        root.append(&info);
        let heading = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        let caption = label("", "lives-stream");
        caption.set_hexpand(true);
        caption.set_ellipsize(gtk::pango::EllipsizeMode::End);
        heading.append(&status);
        heading.append(&caption);
        let pause = gtk::Button::new();
        let sound = gtk::Button::new();
        for b in [&pause, &sound] {
            b.add_css_class("lives-stream-control");
            b.set_cursor_from_name(Some("pointer"));
            heading.append(b);
        }
        info.append(&heading);
        #[cfg(feature = "dev-logs")]
        let metrics = {
            let metrics = label("", "lives-watch-metrics");
            metrics.set_ellipsize(gtk::pango::EllipsizeMode::End);
            metrics.set_lines(2);
            metrics.set_visible(false);
            info.append(&metrics);
            let line = metrics.clone();
            root.connect_hide(move |_| {
                line.set_visible(false);
                line.set_text("");
                line.set_tooltip_text(None);
            });
            metrics
        };
        Self {
            root,
            sound,
            pause,
            paused: Cell::new(false),
            caption,
            status,
            #[cfg(feature = "dev-logs")]
            metrics,
            player: gtk::glib::WeakRef::new(),
            ring,
            seconds,
        }
    }

    pub(super) fn bind(&self, page: &LivesPage, name: &str, view: Option<&WebView>) {
        self.root.set_visible(view.is_some());
        self.player.set(view);
        let Some(view) = view else { return };
        self.caption.set_label(name);
        self.caption.set_tooltip_text(Some(name));
        let progress = page
            .watches
            .borrow()
            .iter()
            .find(|w| {
                w.player.upgrade().as_ref() == Some(view) && w.account == page.shown_account.get()
            })
            .map(|w| w.progress)
            .unwrap_or_default();
        self.update(page, view, progress);
    }

    #[cfg(feature = "dev-logs")]
    pub(super) fn set_metrics(&self, text: &str, compact: &str) {
        let hint = (!text.is_empty()).then_some(text);
        if self.metrics.tooltip_text().as_deref() != hint {
            self.metrics.set_tooltip_text(hint);
        }
        // The video column caps at 373 px. Measure the space left beside the ring.
        let width = self.metrics.parent().unwrap().width();
        let fits = |value: &str| {
            self.metrics.create_pango_layout(Some(value)).pixel_size().0 <= width
        };
        let inline;
        let text = if text.is_empty() || width == 0 {
            text
        } else if self.root.width() >= 350 && text.contains('\n') {
            let full = text.replace('\n', " · ");
            inline = if fits(&full) {
                full
            } else {
                compact.replace('\n', " · ")
            };
            inline.as_str()
        } else if self.root.width() < 206 || !fits(text) {
            compact
        } else {
            text
        };
        if self.metrics.text() != text {
            self.metrics.set_text(text);
            self.metrics.set_visible(!text.is_empty());
        }
    }

    #[cfg(test)]
    pub(super) fn elapsed(&self) -> u64 {
        self.seconds.get()
    }

    fn update(&self, _page: &LivesPage, view: &WebView, progress: Progress) {
        if !self.root.is_visible() || self.player.upgrade().as_ref() != Some(view) {
            return;
        }
        #[cfg(feature = "dev-logs")]
        _page.update_twitch_detail(&self.caption.text());
        let seconds = if progress.amount.is_some() {
            progress.played.as_secs().min(CYCLE)
        } else {
            0
        };
        if self.seconds.replace(seconds) != seconds {
            self.ring.queue_draw();
        }
        #[cfg(feature = "dev-logs")]
        let now = Instant::now();
        let minutes = progress.watched.as_secs() / 60;
        let hint = if progress.state == "action" {
            "Abra o vídeo para conferir o aviso da Twitch.".to_owned()
        } else {
            format!("Nesta transmissão · {minutes} min de vídeo reproduzido")
        };
        #[cfg(feature = "dev-logs")]
        let hint = {
            let account = _page.shown_account.get();
            let deadline = if _page.auto.is_active() {
                _page.program
                    .borrow()
                    .get(usize::from(account.saturating_sub(1)))
                    .filter(|program| program.saved.prefs.rotation && program.trial.is_none())
                    .and_then(|program| program.rotate_after)
            } else {
                None
            };
            let mut hint = hint;
            if let Some(rotation) = rotation_countdown(deadline, now) {
                hint.push('\n');
                hint.push_str(&rotation);
            }
            hint
        };
        if self.status.tooltip_text().as_deref() != Some(hint.as_str()) {
            self.status.set_tooltip_text(Some(&hint));
        }
        let paused = progress.state == "paused";
        self.paused.set(paused);
        self.pause
            .set_sensitive(matches!(progress.state, "paused" | "advancing" | "waiting"));
        let muted = view.is_muted();
        for (button, action, icon) in [
            if paused {
                (&self.pause, "Reproduzir", "media-playback-start-symbolic")
            } else {
                (&self.pause, "Pausar", "media-playback-pause-symbolic")
            },
            if muted {
                (&self.sound, "Ativar som", "audio-volume-muted-symbolic")
            } else {
                (&self.sound, "Silenciar", "audio-volume-high-symbolic")
            },
        ] {
            let title = format!("{action} · {}", self.caption.text());
            if button.tooltip_text().as_deref() != Some(title.as_str()) {
                button.set_icon_name(icon);
                button.set_tooltip_text(Some(&title));
                button.update_property(&[gtk::accessible::Property::Label(&title)]);
            }
        }
        let (text, class) = progress.status();
        if self.status.text() != text {
            self.status.set_label(text);
            self.status.set_css_classes(&["lives-watch-state", class]);
        }
    }
}

impl LivesPage {
    #[cfg(test)]
    pub(super) fn fixture_watch_gain(&self, view: &WebView) -> Option<Option<Instant>> {
        let account = self.shown_account.get();
        self.watches
            .borrow()
            .iter()
            .find(|watch| {
                watch.account == account && watch.player.upgrade().as_ref() == Some(view)
            })
            .map(|watch| watch.progress.gain)
    }
}

#[test]
fn replying_without_frames_requires_three_uninterrupted_minutes() {
    let mut p = Progress::default();
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    for s in 0..180 {
        p.sample("waiting", at(s));
    }
    assert_eq!(p.stalled, Duration::from_secs(179));
    p.sample("missing", at(180));
    assert_eq!(p.stalled, Duration::from_secs(180));
    for state in [
        "paused",
        "notice",
        "action",
        "advancing",
        "pending",
        "unavailable",
        "starting",
    ] {
        let mut protected = p;
        protected.sample(state, at(181));
        protected.sample("waiting", at(182));
        assert_eq!(protected.stalled, Duration::ZERO, "{state}");
    }
    p.sample("waiting", at(900));
    assert_eq!(p.stalled, Duration::ZERO);
    assert_eq!(p.watched, Duration::ZERO);
}

#[test]
fn watch_progress_requires_frames_and_a_real_increase() {
    let mut p = Progress::default();
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    p.sample("advancing", start);
    assert_eq!(p.status().0, "Lendo saldo");
    p.balance(0, start);
    for s in 1..=300 {
        p.sample("advancing", at(s));
    }
    assert_eq!(p.status().0, "Ativo");
    assert_eq!(p.amount, Some(0));
    p.sample("paused", at(301));
    p.sample("advancing", at(500));
    p.sample("advancing", at(700));
    assert_eq!(p.played.as_secs(), 300);
    p.balance(0, at(700));
    assert_eq!(p.gain, None);
    p.balance(50, at(700));
    assert_eq!(p.played, Duration::ZERO);
    assert_eq!(p.status().0, "Ativo");
    p.balance(20, at(700));
    for s in 701..=1480 {
        p.sample("advancing", at(s));
    }
    assert_eq!(p.watched.as_secs(), 1080);
    assert_eq!(p.gain, Some(at(700)));
    assert_eq!(p.status().0, "Sem ganho");
    p.balance(30, at(1480));
    assert_eq!(p.status().0, "Ativo");
    assert_eq!(p.gain, Some(at(1480)));
}

#[test]
fn watch_gain_survives_pause_but_does_not_leak_to_another_slot() {
    let start = Instant::now();
    let at = |seconds| start + Duration::from_secs(seconds);
    let mut first = Progress::default();
    first.sample("advancing", at(0));
    first.balance(0, at(0));
    first.balance(10, at(1));
    first.sample("paused", at(2));
    first.sample("advancing", at(30));
    assert_eq!(first.gain, Some(at(1)), "pausing preserves this channel's observed gain");

    let mut second = Progress::default();
    second.sample("advancing", at(30));
    second.balance(0, at(30));
    assert_eq!(second.gain, None, "a new slot starts without another channel's gain");
    second.balance(10, at(31));
    assert_eq!(second.gain, Some(at(31)));
}

#[test]
#[cfg(feature = "dev-logs")]
fn rotation_countdown_requires_a_deadline_and_never_promises_a_switch() {
    let now = Instant::now();
    assert_eq!(rotation_countdown(None, now), None);
    assert_eq!(
        rotation_countdown(Some(now + Duration::from_secs(65)), now).as_deref(),
        Some("Próxima avaliação do rodízio em 1:05; pode manter este canal.")
    );
    assert_eq!(
        rotation_countdown(Some(now - Duration::from_secs(1)), now).as_deref(),
        Some("Avaliação do rodízio prevista agora; pode manter este canal.")
    );
}

#[cfg(all(test, feature = "dev-logs"))]
#[test]
fn unresponsive_auto_requires_three_missed_checks_outside_warmup() {
    let mut p = Progress::default();
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    let age = Duration::from_secs(190);
    for s in 0..=149 {
        p.sample("pending", at(s));
    }
    assert!(!p.needs_recycle(age));
    p.sample("pending", at(150));
    assert!(!p.needs_recycle(Duration::from_secs(179)));
    assert!(p.needs_recycle(age));
    p.sample("pending", at(1000));
    assert!(!p.needs_recycle(age));
    p.sample("waiting", at(1001));
    for protected in ["action", "notice", "paused"] {
        p.sample(protected, at(1002));
        for t in 1003..=1160 {
            p.sample("pending", at(t));
        }
        assert!(!p.needs_recycle(Duration::from_secs(4 * 3600)));
        assert_eq!(p.state, protected);
    }
    p.sample("advancing", at(1161));
    assert!(!p.needs_recycle(age));
    assert!(p.needs_recycle(Duration::from_secs(3 * 3600)));
    assert_eq!(p.played, Duration::ZERO);
}
impl LivesPage {
    // Atauan live-follow-service.js:4–34. Only use the button on the registered player.
    #[cfg(feature = "dev-logs")]
    fn follow_playing_channel(
        self: &Rc<Self>,
        watch: &mut Watch,
        view: &WebView,
        owner: &crate::chrome_lives_auto::TwitchOwner,
    ) {
        let now = Instant::now();
        if watch.next_follow_probe.is_some_and(|at| at > now) || view.is_loading() {
            return;
        }
        let Some(slug) = watch.url.strip_prefix("https://www.twitch.tv/") else {
            return;
        };
        let index = usize::from(owner.account - 1);
        if !self.program.borrow()[index].wants_follow(owner, slug)
            || !self.twitch_auto_enabled(owner.account)
            || self.media_sessions.borrow()[index].as_ref() != view.network_session().as_ref()
        {
            return;
        }
        let first_probe = watch.next_follow_probe.is_none();
        watch.next_follow_probe = Some(now + Duration::from_secs(15));
        let (page, player) = (Rc::downgrade(self), view.downgrade());
        let (owner, slug) = (owner.clone(), slug.to_owned());
        let script = |click: bool| {
            format!(
                "({})({},{click})",
                include_str!("lives_twitch_follow.js"),
                serde_json::to_string(&slug).unwrap()
            )
        };
        let probe = script(false);
        let click = script(true);
        let world = Some("pokehub-follow");
        view.evaluate_javascript(
            &probe,
            world,
            None,
            gtk::gio::Cancellable::NONE,
            move |result| {
                let Some(status) = result.ok().filter(|v| v.is_string()).map(|v| v.to_str()) else {
                    return;
                };
                if !matches!(status.as_str(), "#ready" | "#following") {
                    if first_probe && let Some(page) = page.upgrade()
                        && let Some(dir) = page.auto_dir.as_deref()
                    {
                        let message = if status.as_str() == "#absent" {
                            "O player não exibiu o botão Seguir."
                        } else {
                            "O player não permitiu identificar o botão Seguir."
                        };
                        crate::chrome_activity::emit(dir, None, "info", "lives.follow.probe", message);
                    }
                    return;
                }
                let (Some(page), Some(view)) = (page.upgrade(), player.upgrade()) else {
                    return;
                };
                if page.twitch_owner(owner.account).as_ref() != Some(&owner)
                    || !page.twitch_auto_enabled(owner.account)
                    || view.is_loading()
                    || page.media_sessions.borrow()[index].as_ref()
                        != view.network_session().as_ref()
                    || !page.watches.borrow().iter().any(|w| {
                        w.account == owner.account
                            && w.player.upgrade().as_ref() == Some(&view)
                            && w.url.strip_prefix("https://www.twitch.tv/") == Some(slug.as_str())
                            && w.progress.state == "advancing"
                            && w.progress
                                .last
                                .is_some_and(|at| at.elapsed() <= Duration::from_secs(3))
                            && page.current_player(w, &view)
                    })
                {
                    return;
                }
                if !page.program.borrow_mut()[index].claim_follow(&owner, &slug) {
                    return;
                }
                if status.as_str() == "#following" {
                    if let Some(dir) = page.auto_dir.as_deref() {
                        crate::chrome_activity::emit(
                            dir,
                            None,
                            "info",
                            "lives.follow.already_following",
                            "A conta já seguia o canal.",
                        );
                    }
                    return;
                }
                view.evaluate_javascript(
                    &click,
                    world,
                    None,
                    gtk::gio::Cancellable::NONE,
                    move |result| {
                        let dispatched = result
                            .is_ok_and(|v| v.is_string() && v.to_str().as_str() == "#clicked");
                        if let Some(dir) = page.auto_dir.as_deref() {
                            crate::chrome_activity::emit(
                                dir,
                                None,
                                if dispatched { "info" } else { "warn" },
                                "lives.follow.click",
                                if dispatched { "Clique em Seguir enviado." } else { "Clique em Seguir sem confirmação." },
                            );
                        }
                    },
                );
            },
        );
    }
}
