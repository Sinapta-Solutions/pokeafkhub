// Idleterino d98ba6bb, platforms/twitch.js:524–584, 1172–1195, 1377–1387.
// Refresh account rows independently of selection. Borrow a chat if available;
// never extract browser credentials, play a video or claim a bonus here.
use super::*;
use crate::chrome_lives_auto::Scope;
use crate::chrome_restock::with_live_document;
use std::time::{Duration, Instant};
use webkit6::{NetworkSession, WebView, prelude::*};

const INTERVAL: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Refresh {
    next: Cell<Option<Instant>>,
    task: RefCell<Option<gtk::glib::JoinHandle<()>>>,
    pub(super) viewer: RefCell<Option<String>>,
}

impl Refresh {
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
        if self
            .points
            .viewer
            .replace(Some(viewer.clone()))
            .is_some_and(|previous| previous != viewer)
        {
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
    }

    fn points_current(&self, scope: &Scope, session: &NetworkSession) -> bool {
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

    fn open_points_chat(&self, account: u8, channel: &Channel) -> Option<WebView> {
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
            || self.points.running()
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
        let mut channels = Vec::new();
        for url in urls {
            if let Some(channel) = Channel::link(url)
                && channel.platform == Platform::Twitch
                && !channels.contains(&channel)
            {
                channels.push(channel);
            }
        }
        if channels.is_empty() {
            return;
        }
        self.points.next.set(Some(now + INTERVAL));
        let weak = Rc::downgrade(self);
        let scope = scope.clone();
        let task = gtk::glib::spawn_future_local(async move {
            // One disposable reader at a time, with no player, input or bonus observer.
            let mut spare = None;
            for part in channels.chunks(10) {
                for channel in part {
                    let Some(page) = weak
                        .upgrade()
                        .filter(|p| p.points_current(&scope, &session))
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
                        .filter(|p| p.points_current(&scope, &session))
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
                        Reading::Amount(amount) => page.save_points(channel, amount, started),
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
                    if matches!(reading, Reading::SignIn) {
                        page.recheck_twitch_profile();
                        return;
                    }
                }
            }
        });
        self.points.task.replace(Some(task));
    }

    fn save_points(&self, channel: &Channel, amount: u64, started: Instant) {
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

struct Reader {
    view: WebView,
    expected: Rc<RefCell<String>>,
}

impl Reader {
    fn new(session: &NetworkSession) -> Self {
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
        Self { view, expected }
    }

    fn load(&self, uri: &str) {
        self.expected.replace(uri.to_owned());
        self.view.load_uri(uri);
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.view.stop_loading();
    }
}

enum Reading {
    Amount(u64),
    SignIn,
}

async fn read(view: &WebView, uri: &str) -> Option<Reading> {
    let script = format!(
        "(()=>{{if(location.href!=={})return '#scope';return ({TWITCH_CHAT_BALANCE});}})()",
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
            if let Some(points) = parse_chat_balance(&raw) {
                return Some(Reading::Amount(points));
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
