// Idleterino d98ba6bb, platforms/twitch.js:524–584, 1172–1195, 1377–1387.
// Refresh account rows independently of selection. Borrow a chat if available;
// an unopened partner can share this reader with the dedicated free-bonus queue.
use super::*;
use crate::chrome_lives_auto::Scope;
use crate::chrome_restock::with_live_document;
use std::time::{Duration, Instant};
use webkit6::{NetworkSession, WebView, prelude::*};

pub(super) const INTERVAL: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Refresh {
    next: Cell<Option<Instant>>,
    pub(super) list_changed: Cell<bool>,
    pub(super) task: RefCell<Option<gtk::glib::JoinHandle<()>>>,
    pub(super) viewer: RefCell<Option<String>>,
}

impl Refresh {
    pub(super) fn request_refresh(&self) {
        // A manual refresh during a sweep queues exactly one new pass.
        self.next.set(None);
    }
    pub(super) fn due_soon(&self) -> bool {
        self.next.get().is_some_and(|next| {
            let now = Instant::now();
            next > now && next - now < Duration::from_secs(13)
        })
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
            self.points.request_refresh();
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

    pub(crate) fn refresh_twitch_points(
        self: &Rc<Self>,
        scope: &Scope,
        urls: &[String],
        now: Instant,
    ) {
        if !idleterino::enabled()
            || urls.is_empty()
            || self.points.next.get().is_some_and(|at| now < at)
            || self.points.running() || self.shop_running() || self.rewards.busy.get()
            || !self.rewards.waiting.borrow().is_empty()
        {
            return;
        }
        let Some(session) = self.direct_points_session() else {
            return;
        };
        let Some(dir) = self.media_dir.borrow().clone() else {
            return;
        };
        if !self.points_current(scope, &session) || with_live_document(&dir, scope, || ()).is_none()
        {
            return;
        }
        // A cached WebKit session may precede the returning account's profile.
        let Some(viewer) = self.points.viewer.borrow().clone() else { return };
        let mut channels = Vec::new();
        let accounts = self.program.borrow();
        let state = &accounts[self.account_index()];
        let hidden = &state.saved.prefs.removed;
        for url in urls {
            if let Some(channel) = Channel::link(url)
                && channel.platform == Platform::Twitch
                && !hidden.contains(&channel.name)
                && !channels.contains(&channel)
            {
                channels.push(channel);
            }
        }
        drop(accounts);
        if channels.is_empty() {
            return;
        }
        self.points.next.set(Some(now + INTERVAL));
        let weak = Rc::downgrade(self);
        let scope = scope.clone();
        let task = gtk::glib::spawn_future_local(async move {
            // One disposable reader at a time. No player or recurring observer.
            let mut spare = None;
            for part in channels.chunks(10) {
                for channel in part {
                    let Some(page) = weak
                        .upgrade()
                        .filter(|p| p.points_current(&scope, &session) && p.points.viewer.borrow().as_ref() == Some(&viewer))
                    else {
                        return;
                    };
                    if !page.catalog.borrow().contains(channel) {
                        continue;
                    }
                    let uri = channel.direct_routes().chat;
                    let existing = page.open_points_chat(scope.account, channel);
                    let revision = page.chat_balance_revision.get();
                    let started = Instant::now();
                    let view = if let Some(view) = &existing {
                        view.clone()
                    } else {
                        let reader = spare.get_or_insert_with(|| Reader::new(&session));
                        if with_live_document(&dir, &scope, || reader.load(&uri)).is_none() {
                            return;
                        }
                        reader.view.clone()
                    };
                    drop(page);
                    let Some(reading) = read(&view, &uri).await else {
                        continue;
                    };
                    let Some(page) = weak
                        .upgrade()
                        .filter(|p| p.points_current(&scope, &session) && p.points.viewer.borrow().as_ref() == Some(&viewer))
                    else {
                        return;
                    };
                    if !page.catalog.borrow().contains(channel)
                        || page.open_points_chat(scope.account, channel) != existing
                        || existing.is_some() && page.chat_balance_revision.get() != revision
                        || view.network_session().as_ref() != Some(&session)
                    {
                        continue;
                    }
                    if with_live_document(&dir, &scope, || match reading {
                        Reading::Amount(..) | Reading::Disabled => {
                            {
                                let mut states = page.program.borrow_mut();
                                let a = &mut states[page.account_index()];
                                if a.file.is_some() && viewer == a.viewer
                                    && a.character == scope.character && a.session == scope.session {
                                    let live = a.channels.entry(channel.name.clone()).or_default();
                                    live.points_disabled = matches!(reading, Reading::Disabled);
                                    live.tier = match reading { Reading::Amount(_, tier) => tier, _ => 0 };
                                    if live.points_disabled { live.balance_at = None; }
                                }
                            }
                            if let Reading::Amount(amount, _) = reading {
                                page.save_points(channel, amount, started)
                            }
                            page.update_twitch_detail(&channel.name);
                        }
                        Reading::SignIn => {
                            // Clearing history cancels outstanding work. This is the current task.
                            page.points.task.take();
                            page.forget_twitch_confirmation(scope.account);
                        }
                    })
                    .is_none()
                    {
                        return;
                    }
                    if existing.is_none() && matches!(reading, Reading::Amount(..)) {
                        page.check_list_bonus(&view, &scope, channel).await;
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
