// Idleterino d98ba6bb, platforms/twitch.js:524–584, 1172–1195, 1377–1387.
// Refresh account rows independently of selection. Borrow a chat if available;
// an unopened partner can share this reader with the dedicated free-bonus queue.
use super::*;
use crate::chrome_lives_auto::{Scope, TwitchOwner};
use crate::chrome_restock::with_live_document;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use webkit6::{NetworkSession, WebView, prelude::*};

pub(super) const INTERVAL: Duration = Duration::from_secs(60);
const BONUS_CHECK_INTERVAL: Duration = Duration::from_secs(15 * 60);
const MAX_MISSES: u8 = 3;

#[derive(Default)]
pub(super) struct Refresh {
    next: Cell<Option<Instant>>,
    manual: Cell<bool>,
    requested: RefCell<HashSet<(u8, String)>>,
    misses: RefCell<HashMap<(u8, String), u8>>,
    bonus_checks: RefCell<HashMap<(u8, String), Instant>>,
    pub(super) list_changed: Cell<bool>,
    pub(super) task: RefCell<Option<gtk::glib::JoinHandle<()>>>,
    pub(super) viewer: RefCell<Option<String>>,
    #[cfg(test)]
    pub(super) fixture_chat: Cell<Option<&'static str>>,
    #[cfg(test)]
    pub(super) reader_creations: Cell<usize>,
    #[cfg(test)]
    pub(super) read_channels: RefCell<Vec<String>>,
}

impl Refresh {
    pub(super) fn request_refresh(&self) {
        self.manual.set(true);
        self.misses.borrow_mut().clear();
        self.bonus_checks.borrow_mut().clear();
        self.next.set(None);
    }

    pub(super) fn request_channel(&self, account: u8, channel: &Channel) {
        if channel.platform != Platform::Twitch {
            return;
        }
        let key = (account, channel.name.clone());
        self.requested.borrow_mut().insert(key.clone());
        self.misses.borrow_mut().remove(&key);
        self.next.set(None);
    }

    pub(super) fn reset_owner(&self, account: u8) {
        self.requested.borrow_mut().retain(|(slot, _)| *slot != account);
        self.misses.borrow_mut().retain(|(slot, _), _| *slot != account);
        self.bonus_checks.borrow_mut().retain(|(slot, _), _| *slot != account);
        self.next.set(None);
    }

    pub(super) fn cancel(&self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.next.set(None);
    }

    pub(super) fn running(&self) -> bool {
        self.task
            .borrow()
            .as_ref()
            .is_some_and(|task| !task.source().is_destroyed())
    }
}

impl Drop for Refresh {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl LivesPage {
    pub(super) fn points_viewer(&self, name: &str) {
        let viewer = name.to_ascii_lowercase();
        if self.account.get()==self.shown_account.get()
            && let Some((character,session))=self.auto_scope.borrow().clone(){
            self.bind_program(self.account.get(),&character,&session,&viewer);
        }
        let previous = self.points.viewer.replace(Some(viewer.clone()));
        if previous.as_ref() != Some(&viewer) {
            self.clear_default_chat();
            self.points.next.set(None);
            self.points.list_changed.set(true);
        }
        if previous.is_some_and(|previous| previous != viewer) {
            self.twitch_menu.popdown();
            self.clear_platform_balance_history(Platform::Twitch);
            if self
                .selected
                .borrow()
                .as_ref()
                .is_some_and(|channel| channel.platform == Platform::Twitch)
            {
                self.invalidate_chat_balance();
            }
        }
        self.refresh_twitch_feed();
    }

    pub(super) fn points_current(&self, scope: &Scope, session: &NetworkSession) -> bool {
        self.account.get() == scope.account
            && self.direct_points_session().as_ref() == Some(session)
            && self
                .auto_scope
                .borrow()
                .as_ref()
                .is_some_and(|(character, id)| {
                    *character == scope.character && *id == scope.session
                })
    }

    pub(super) fn open_points_chat(&self, account: u8, channel: &Channel) -> Option<WebView> {
        if self.loaded_channel.borrow().as_ref() == Some(channel)
            && let Some((owner, media)) = self.media.borrow().as_ref()
            && *owner == account
        {
            return Some(media.chat.clone());
        }
        self.direct_players
            .borrow()
            .get(&(account, channel.url()))
            .and_then(|owner| owner.chat.clone())
    }

    pub(super) fn points_reader_session(&self, owner: &TwitchOwner) -> Option<NetworkSession> {
        let account = owner.account;
        if self.account.get() != account || self.twitch_owner(account).as_ref() != Some(owner) {
            return None;
        }
        let session = self.direct_points_session()?;
        // Auto verifies the slot before Lives has a foreground viewer. Never bind the store here.
        if self
            .auto_dir
            .as_deref()
            .is_some_and(|dir| self.auto_twitch_confirmation(dir, account).is_some())
        {
            return self.program.borrow()[self.account_index()]
                .matches_owner(owner)
                .then_some(session);
        }
        (self.points.viewer.borrow().as_ref() == Some(&owner.viewer)).then_some(session)
    }

    pub(super) fn points_game_channel(&self, scope: &Scope, channel: &Channel) -> bool {
        if self.catalog.borrow().contains(channel) {
            return true;
        }
        // The toolbar publishes the game catalog to Lives only while it is visible.
        let states = self.program.borrow();
        let state = &states[self.account_index()];
        !self.root.is_mapped()
            && state.scope.as_ref() == Some(scope)
            && state.partners.contains(&channel.name)
            && self
                .auto_dir
                .as_deref()
                .is_some_and(|dir| self.auto_twitch_confirmation(dir, scope.account).is_some())
            && self
                .twitch_candidates(scope.account)
                .contains(&channel.url())
    }

    pub(crate) fn refresh_twitch_points(
        self: &Rc<Self>,
        scope: &Scope,
        urls: &[String],
        now: Instant,
    ) {
        self.refresh_points(scope.account, urls, now, Some(scope));
    }

    pub(crate) fn refresh_slot_points(self: &Rc<Self>, account: u8, urls: &[String], now: Instant) {
        self.refresh_points(account, urls, now, None);
    }

    fn refresh_points(
        self: &Rc<Self>,
        account: u8,
        urls: &[String],
        now: Instant,
        scope: Option<&Scope>,
    ) {
        if !idleterino::enabled()
            || urls.is_empty()
            || self.points.running()
            || self.rewards.busy.get()
            || !self.rewards.waiting.borrow().is_empty()
        {
            return;
        }
        let manual = self.points.manual.get();
        let requested: HashSet<_> = self
            .points
            .requested
            .borrow()
            .iter()
            .filter(|(slot, _)| *slot == account)
            .map(|(_, channel)| channel.clone())
            .collect();
        let targeted = !manual
            && requested.iter().any(|name| {
                urls.iter().any(|url| {
                    Channel::link(url).is_some_and(|channel| channel.name == *name)
                })
            });
        if self.points.next.get().is_some_and(|at| now < at) && !manual && !targeted {
            return;
        }
        let Some(owner) = self.twitch_owner(account) else {
            return;
        };
        let Some(session) = self.points_reader_session(&owner) else {
            return;
        };
        let game = if let Some(scope) = scope {
            let Some(dir) = self.media_dir.borrow().clone() else {
                return;
            };
            if !self.points_current(scope, &session)
                || with_live_document(&dir, scope, || ()).is_none()
            {
                return;
            }
            Some((dir, scope.clone()))
        } else {
            None
        };
        let online = game.is_none().then(|| self.twitch_candidates(account));
        let auto_chest = self.twitch_auto_enabled(account);
        let mut channels = Vec::new();
        let accounts = self.program.borrow();
        let state = &accounts[self.account_index()];
        let hidden = &state.saved.prefs.removed;
        let retries = self.points.misses.borrow();
        let bonus_checks = self.points.bonus_checks.borrow();
        for url in urls {
            if let Some(channel) = points_channel(url, online.as_deref())
                && !hidden.contains(&channel.name)
                && !channels.contains(&channel)
            {
                let key = (account, channel.name.clone());
                let known = state
                    .channels
                    .get(&channel.name)
                    .is_some_and(|live| live.balance.is_some() || live.points_disabled);
                let misses = retries.get(&key).copied().unwrap_or_default();
                let balance_due = (!known || misses > 0) && misses < MAX_MISSES;
                // Mounted chats have a dedicated free-chest watcher.
                let watched_chat = self.open_points_chat(account, &channel).is_some()
                    || game.is_none() && self.default_points_chat(account, &channel).is_some();
                let bonus_due = auto_chest
                    && state.saved.prefs.auto_chest
                    && misses < MAX_MISSES
                    && !watched_chat
                    && bonus_checks.get(&key).is_none_or(|at| {
                        now.saturating_duration_since(*at) >= BONUS_CHECK_INTERVAL
                    });
                if manual
                    || requested.contains(&channel.name)
                    || !targeted && (balance_due || bonus_due)
                {
                    channels.push(channel);
                }
            }
        }
        drop(bonus_checks);
        drop(retries);
        drop(accounts);
        self.points.next.set(Some(now + INTERVAL));
        if manual {
            self.points.manual.set(false);
            self.points
                .requested
                .borrow_mut()
                .retain(|(slot, _)| *slot != account);
        } else if targeted {
            self.points
                .requested
                .borrow_mut()
                .retain(|(slot, name)| {
                    *slot != account
                        || !urls.iter().any(|url| {
                            Channel::link(url).is_some_and(|channel| channel.name == *name)
                        })
                });
        }
        if channels.is_empty() {
            return;
        }
        let weak = Rc::downgrade(self);
        let task = gtk::glib::spawn_future_local(async move {
            let current = |p: &LivesPage| {
                p.points_reader_session(&owner).as_ref() == Some(&session)
                    && game
                        .as_ref()
                        .is_none_or(|(_, scope)| p.points_current(scope, &session))
            };
            let eligible = |p: &LivesPage, channel: &Channel| {
                !p.program.borrow()[p.account_index()]
                    .saved
                    .prefs
                    .removed
                    .contains(&channel.name)
                    && if let Some((_, scope)) = &game {
                        p.points_game_channel(scope, channel)
                    } else {
                        p.twitch_candidates(account).contains(&channel.url())
                    }
            };
            let chat = |p: &LivesPage, channel: &Channel| {
                p.open_points_chat(account, channel).or_else(|| {
                    if game.is_none() {
                        p.default_points_chat(account, channel)
                    } else {
                        None
                    }
                })
            };
            // One disposable reader at a time. No player or recurring observer.
            let mut spare = None;
            for part in channels.chunks(10) {
                for channel in part {
                    let Some(page) = weak.upgrade().filter(|p| current(p)) else {
                        return;
                    };
                    if !eligible(&page, channel) {
                        continue;
                    }
                    let uri = channel.direct_routes().chat;
                    let existing = chat(&page, channel);
                    let revision = page.chat_balance_revision.get();
                    let started = Instant::now();
                    let view = if let Some(view) = &existing {
                        view.clone()
                    } else {
                        let reader = spare.get_or_insert_with(|| {
                            #[cfg(test)]
                            page.points
                                .reader_creations
                                .set(page.points.reader_creations.get() + 1);
                            Reader::new(&session)
                        });
                        let load = || {
                            #[cfg(test)]
                            if let Some(markup) = page.points.fixture_chat.get() {
                                return reader.local(&uri, markup);
                            }
                            reader.load(&uri);
                        };
                        if let Some((dir, scope)) = &game {
                            if with_live_document(dir, scope, load).is_none() {
                                return;
                            }
                        } else {
                            load();
                        }
                        reader.view.clone()
                    };
                    if view.network_session().as_ref() != Some(&session) {
                        continue;
                    }
                    drop(page);
                    #[cfg(test)]
                    if let Some(page) = weak.upgrade().filter(|p| current(p)) {
                        page.points.read_channels.borrow_mut().push(channel.name.clone());
                    }
                    let Some(reading) = read(&view, &uri).await else {
                        if let Some(page) = weak.upgrade().filter(|p| current(p))
                            && eligible(&page, channel)
                            && chat(&page, channel) == existing
                            && (existing.is_none()
                                || page.chat_balance_revision.get() == revision)
                            && view.network_session().as_ref() == Some(&session)
                        {
                            let mut misses = page.points.misses.borrow_mut();
                            let count = misses.entry((account, channel.name.clone()))
                                .or_default();
                            *count = count.saturating_add(1);
                        }
                        continue;
                    };
                    let Some(page) = weak.upgrade().filter(|p| current(p)) else {
                        return;
                    };
                    if !eligible(&page, channel)
                        || chat(&page, channel) != existing
                        || existing.is_some() && page.chat_balance_revision.get() != revision
                        || view.network_session().as_ref() != Some(&session)
                    {
                        continue;
                    }
                    let apply = || match reading {
                        Reading::Amount(..) | Reading::Disabled => {
                            {
                                let mut states = page.program.borrow_mut();
                                let a = &mut states[page.account_index()];
                                if a.matches_owner(&owner)
                                    && game.as_ref().is_none_or(|(_, scope)| {
                                        a.character == scope.character && a.session == scope.session
                                    })
                                {
                                    let live = a.channels.entry(channel.name.clone()).or_default();
                                    live.points_disabled = matches!(reading, Reading::Disabled);
                                    live.tier = match reading {
                                        Reading::Amount(_, tier) => tier,
                                        _ => 0,
                                    };
                                    if live.points_disabled {
                                        live.balance_at = None;
                                    }
                                }
                            }
                            page.points
                                .misses
                                .borrow_mut()
                                .remove(&(account, channel.name.clone()));
                            if let Reading::Amount(amount, _) = reading {
                                page.save_points(channel, amount, started)
                            }
                            page.update_twitch_detail(&channel.name);
                        }
                        Reading::SignIn => {
                            // Clearing history cancels outstanding work. This is the current task.
                            page.points.task.take();
                            page.forget_twitch_confirmation(account);
                        }
                    };
                    if let Some((dir, scope)) = &game {
                        if with_live_document(dir, scope, apply).is_none() {
                            return;
                        }
                    } else {
                        apply();
                    }
                    if existing.is_none() && matches!(reading, Reading::Amount(..)) {
                        page.check_list_bonus(&view, &owner, game.as_ref().map(|(_, s)| s), channel).await;
                        // Read a claimed chest on the same chat before releasing the reader.
                        if page.points.requested.borrow_mut().remove(&(account,channel.name.clone())) {
                            let started = Instant::now();
                            if let Some(Reading::Amount(amount, _)) = read(&view, &uri).await
                                && current(&page) && eligible(&page, channel)
                                && chat(&page, channel).is_none()
                                && view.network_session().as_ref() == Some(&session)
                            {
                                page.save_points(channel, amount, started);
                            }
                        }
                    }
                    if auto_chest
                        && current(&page)
                        && eligible(&page, channel)
                        && chat(&page, channel) == existing
                        && (existing.is_none()
                            || page.chat_balance_revision.get() == revision)
                        && view.network_session().as_ref() == Some(&session)
                        && matches!(reading, Reading::Amount(..))
                    {
                        page.points
                            .bonus_checks
                            .borrow_mut()
                            .insert((account, channel.name.clone()), now);
                    }
                    if matches!(reading, Reading::SignIn) {
                        page.recheck_twitch_profile();
                        return;
                    }
                }
            }
        });
        self.points.task.replace(Some(task));
    }

    pub(super) fn save_points(&self, channel: &Channel, amount: u64, started: Instant) {
        if !self.current_points_read(self.account.get(), &channel.name, started) {
            return;
        }
        let history = self.balance_history.borrow();
        if history
            .iter()
            .any(|(row, _, at)| row == channel && *at > started)
            || self.auto_balance_history.borrow().iter().any(|entry| {
                entry.scope.account == self.account.get()
                    && entry.channel == *channel
                    && entry.at > started
            })
        {
            return;
        }
        drop(history);
        self.remember_points(channel, amount);
        if !self
            .chat_balance
            .borrow()
            .as_ref()
            .is_some_and(|(_, row, _)| row == channel)
        {
            self.paint_saved_balance(channel);
        }
    }
}

fn points_channel(url: &str, online: Option<&[String]>) -> Option<Channel> {
    Channel::link(url).filter(|c| {
        c.platform == Platform::Twitch
            && c.url() == url
            && online.is_none_or(|urls| urls.iter().any(|candidate| candidate == url))
    })
}

#[test]
fn points_only_accept_canonical_twitch_channels() {
    let online = ["https://www.twitch.tv/alpha".to_owned()];
    assert_eq!(
        points_channel(&online[0], Some(&online)).unwrap().name,
        "alpha"
    );
    assert!(points_channel("https://www.twitch.tv/beta", Some(&online)).is_none());
    for url in [
        "https://kick.com/alpha",
        "http://www.twitch.tv/alpha",
        "https://www.twitch.tv/alpha?channel=beta",
        "https://www.twitch.tv/popout/alpha/chat",
    ] {
        assert!(points_channel(url, None).is_none(), "{url}");
    }
}

pub(super) struct Reader {
    pub(super) view: WebView,
    expected: Rc<RefCell<String>>,
    #[cfg(test)]
    local_markup: Cell<bool>,
}

impl Reader {
    pub(super) fn new(session: &NetworkSession) -> Self {
        let view = Media::new_view(session);
        view.allocate(360, 480, -1, None);
        view.connect_create(|_, _| None);
        view.connect_authenticate(|_, request| {
            request.cancel();
            true
        });
        view.connect_permission_request(|_, request| {
            request.deny();
            true
        });
        view.connect_script_dialog(|_, _| true);
        let expected = Rc::new(RefCell::new(String::new()));
        view.connect_decide_policy({
            let expected = expected.clone();
            move |_, decision, kind| {
                if kind != webkit6::PolicyDecisionType::NavigationAction {
                    return false;
                }
                let uri = decision
                    .downcast_ref::<webkit6::NavigationPolicyDecision>()
                    .and_then(|d| d.navigation_action())
                    .and_then(|a| a.request())
                    .and_then(|r| r.uri());
                if uri.as_deref() == Some(expected.borrow().as_str()) {
                    return false;
                }
                decision.ignore();
                true
            }
        });
        Self { view, expected, #[cfg(test)] local_markup: Cell::new(false) }
    }

    #[cfg(test)]
    pub(super) fn local(&self, uri:&str, markup:&str) {
        self.expected.replace(uri.to_owned());
        assert!(self.view.network_session().unwrap().is_ephemeral());
        self.local_markup.set(true);
        self.view.load_html(markup, Some(uri));
    }

    pub(super) fn load(&self, uri: &str) {
        self.expected.replace(uri.to_owned());
        self.view.load_uri(uri);
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.view.stop_loading();
        // libtest finalizes the WebKit cache on a different thread. Retire only
        // the explicitly supplied synthetic documents while GTK can service them.
        #[cfg(test)]
        if self.local_markup.get() { self.view.terminate_web_process(); }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(super) enum Reading {
    Amount(u64, u8),
    Disabled,
    SignIn,
}

pub(super) async fn read(view: &WebView, uri: &str) -> Option<Reading> {
    let balance = TWITCH_CHAT_BALANCE.replace("/*channel-details*/false", "true");
    let script = format!(
        "(()=>{{if(location.href!=={})return '#scope';return ({balance});}})()",
        serde_json::to_string(uri).ok()?
    );
    let same = || view.uri().as_deref() == Some(uri) && !view.is_loading();
    let wait = async {
        loop {
            gtk::glib::timeout_future(Duration::from_millis(300)).await;
            if !same() {
                continue;
            }
            let result = view
                .evaluate_javascript_future(&script, twitch_balance_world(), None)
                .await
                .ok()?;
            if !same() || !result.is_string() {
                return None;
            }
            let raw = result.to_str();
            if raw == "#twitch_signin" {
                return Some(Reading::SignIn);
            }
            if raw == "#disabled" { return Some(Reading::Disabled); }
            if raw.starts_with('[') {
                let (amount, tier) = serde_json::from_str::<(u64, u8)>(&raw).ok()?;
                return (amount > 0 && amount <= 2_147_483_647 && tier <= 4)
                    .then_some(Reading::Amount(amount, tier));
            }
            if let Some(points) = parse_chat_balance(&raw) {
                return Some(Reading::Amount(points, 0));
            }
            if matches!(raw.as_str(), "#scope" | "#ambiguous" | "#invalid_number") {
                return None;
            }
        }
    };
    gtk::glib::future_with_timeout(Duration::from_secs(7), wait)
        .await
        .ok()
        .flatten()
}
