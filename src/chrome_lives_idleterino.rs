// Idleterino d98ba6bb: platforms/twitch.js 843–895 and platforms/kick.js 194,308–321.
// One WebKit session per Hub account, with direct top-level player and chat documents.
use super::*;
use crate::chrome_lives_auto::Destination;
use webkit6::{WebView, prelude::*};

pub(crate) fn enabled() -> bool {
    #[cfg(test)]
    {
        cfg!(feature = "dev-logs") && std::env::var_os("FIXTURE_IDLETERINO").is_some()
    }
    #[cfg(not(test))]
    {
        cfg!(feature = "dev-logs")
    }
}

pub(crate) struct Routes {
    pub player: String,
    pub chat: String,
}

impl Routes {
    pub(crate) fn new(destination: Destination<'_>) -> Self {
        match destination {
            Destination::Twitch(slug) => Self {
                player: format!(
                    "https://player.twitch.tv/?channel={slug}&muted=true&parent=www.twitch.tv"
                ),
                chat: format!("https://www.twitch.tv/popout/{slug}/chat?popout="),
            },
            Destination::Kick(slug) => Self {
                player: format!("https://kick.com/{slug}"),
                chat: format!("https://kick.com/popout/{slug}/chat"),
            },
        }
    }

    pub(crate) fn for_view(destination: Destination<'_>) -> Self {
        #[cfg(test)]
        if std::env::var_os("FIXTURE_LOCAL_LOADS").is_some() {
            let (slug, query) = match destination {
                Destination::Twitch(s) => (s, "?popout="),
                Destination::Kick(s) => (s, ""),
            };
            return Self {
                player: format!(
                    "http://127.0.0.1:18765/player.html?stream={}",
                    destination.fixture_stream_id()
                ),
                chat: format!("http://127.0.0.1:18766/popout/{slug}/chat.html{query}"),
            };
        }
        Self::new(destination)
    }
}

impl Channel {
    pub(super) fn direct_routes(&self) -> Routes {
        Routes::for_view(match self.platform {
            Platform::Twitch => Destination::Twitch(&self.name),
            Platform::Kick => Destination::Kick(&self.name),
        })
    }
}

pub(crate) fn start(view: &WebView, target: &str) {
    if let Some(settings) = WebViewExt::settings(view) {
        settings.set_media_playback_requires_user_gesture(false);
    }
    let expected = target.to_owned();
    let script = include_str!("idleterino_watch.js").replace(
        "__PK_URL__",
        &serde_json::to_string(target).expect("player URL"),
    );
    let player = view.downgrade();
    let pending = Rc::new(Cell::new(false));
    let generation = Rc::new(Cell::new(0_u64));
    let sample = Rc::new(Cell::new(None));
    let started = Rc::new(Cell::new(false));
    let previous_state = Rc::new(Cell::new(("", 0u32)));
    view.connect_load_changed({
        let (generation, sample, started) = (generation.clone(), sample.clone(), started.clone());
        move |_, event| {
            if event == webkit6::LoadEvent::Started {
                generation.set(generation.get().wrapping_add(1));
                sample.set(None);
                started.set(false);
            }
        }
    });
    #[cfg(feature = "dev-logs")]
    let id = {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    };
    gtk::glib::timeout_add_local(std::time::Duration::from_secs(1), move || {
        use gtk::glib::ControlFlow;
        let Some(view) = player.upgrade().filter(|v| v.parent().is_some()) else {
            return ControlFlow::Break;
        };
        if view.uri().as_deref() != Some(expected.as_str()) || pending.replace(true) {
            return ControlFlow::Continue;
        }
        let (pending, previous_state, owner, url) = (
            pending.clone(),
            previous_state.clone(),
            player.clone(),
            expected.clone(),
        );
        let (sample, started, generation) = (sample.clone(), started.clone(), generation.clone());
        let revision = generation.get();
        let script = script.replace("__PK_START__", if started.get() { "false" } else { "true" });
        view.evaluate_javascript(
            &script,
            Some("pokehub-direct-player"),
            None,
            gtk::gio::Cancellable::NONE,
            move |result| {
                pending.set(false);
                if generation.get() != revision
                    || !owner
                        .upgrade()
                        .is_some_and(|v| v.parent().is_some() && v.uri().as_deref() == Some(&url))
                {
                    return;
                }
                let raw = result.ok().filter(|v| v.is_string()).map(|v| v.to_str());
                let reading = raw
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<(String, f64, u64)>(s).ok());
                let (state, seconds, frames) = reading.unwrap_or_default();
                let last = sample.take();
                let state = match state.as_str() {
                    "playing" => {
                        started.set(true);
                        sample.set(Some((seconds, frames)));
                        if last.is_some_and(|(time, count)| seconds > time && frames > count) {
                            "advancing"
                        } else {
                            "waiting"
                        }
                    }
                    "starting" => {
                        started.set(true);
                        "starting"
                    }
                    "paused" => "paused",
                    "notice" => "notice",
                    "missing" => "missing",
                    "waiting" => "waiting",
                    "error" => "error",
                    _ => "unavailable",
                };
                let (previous, n) = previous_state.get();
                #[cfg(feature = "dev-logs")]
                if previous != state || n >= 29 {
                    eprintln!(
                        "LIVES_DIRECT view={id} state={state} time={seconds:.2} frames={frames}"
                    );
                }
                previous_state.set((
                    state,
                    if previous == state && n < 29 {
                        n + 1
                    } else {
                        0
                    },
                ));
            },
        );
        ControlFlow::Continue
    });
    view.load_uri(target);
}

#[derive(Clone)]
pub(super) struct Owner {
    pub(super) player: WebView,
    pub(super) chat: Option<WebView>,
}

impl LivesPage {
    pub(crate) fn register_direct_auto(
        self: &Rc<Self>,
        account: u8,
        url: &str,
        view: &WebView,
        chat: Option<&WebView>,
    ) {
        self.direct_players.borrow_mut().insert(
            (account, url.to_owned()),
            Owner {
                player: view.clone(),
                chat: chat.cloned(),
            },
        );
        self.observe_media_errors(view, account, "video", "Não foi possível carregar o vídeo.");
        if let Some(chat) = chat {
            self.observe_media_errors(chat, account, "chat", "Não foi possível carregar o chat.");
            self.observe_chat_balance(chat, account);
        }
    }

    pub(crate) fn direct_chat_parked(&self, chat: &WebView) -> bool {
        self.auto_video_parking
            .borrow()
            .as_ref()
            .is_some_and(|stage| chat.parent().as_ref() == Some(stage.upcast_ref()))
    }

    pub(crate) fn direct_registered(&self, account: u8, url: &str, view: &WebView) -> bool {
        self.direct_players
            .borrow()
            .get(&(account, url.to_owned()))
            .is_some_and(|o| o.player == *view)
            && self
                .media_sessions
                .borrow()
                .get(usize::from(account.saturating_sub(1)))
                .and_then(Option::as_ref)
                .is_some_and(|s| view.network_session().as_ref() == Some(s))
    }

    pub(crate) fn direct_focused(&self, account: u8, view: &WebView) -> bool {
        self.media
            .borrow()
            .as_ref()
            .is_some_and(|(slot, media)| *slot == account && media.player == *view)
    }

    pub(crate) fn unregister_direct_auto(&self, account: u8, url: &str, view: &WebView) {
        let key = (account, url.to_owned());
        self.direct_players
            .borrow_mut()
            .retain(|k, owner| *k != key || owner.player != *view);
    }

    pub(super) fn park_direct_auto(&self, media: &Media) -> bool {
        let stage = self.auto_video_parking.borrow();
        let Some(stage) = stage.as_ref() else {
            return false;
        };
        let owners = self.direct_players.borrow();
        let Some(owner) = owners.values().find(|o| o.player == media.player) else {
            return false;
        };
        for view in
            std::iter::once(&media.player).chain(owner.chat.as_ref().filter(|v| **v == media.chat))
        {
            view.set_can_target(false);
            view.set_can_focus(false);
            view.set_halign(gtk::Align::Start);
            view.set_valign(gtk::Align::Start);
            let (width, height) = if view == &media.player {
                (480, 270)
            } else {
                view.set_zoom_level(1.0);
                (360, 400)
            };
            view.set_size_request(width, height);
            stage.add_overlay(view);
            stage.set_measure_overlay(view, false);
        }
        true
    }

    pub(super) fn update_direct(
        self: &Rc<Self>,
        selected: Option<&Channel>,
        recover: bool,
    ) -> bool {
        let account = self.shown_account.get();
        let selected = selected.filter(|_| self.account.get() == account);
        let current = selected.is_some()
            && self.loaded_channel.borrow().as_ref() == selected
            && self.media.borrow().as_ref().is_some_and(|(owner, media)| {
                *owner == account
                    && media.player.parent().is_some()
                    && self.media_session(account).is_some_and(|s| {
                        media.player.network_session().as_ref() == Some(&s)
                            && media.chat.network_session().as_ref() == Some(&s)
                    })
            });
        if current {
            if recover
                && self.root.is_mapped()
                && let Some(channel) = selected
            {
                let routes = channel.direct_routes();
                if let Some((_, media)) = self.media.borrow().as_ref() {
                    for (view, uri) in
                        [(&media.player, &routes.player), (&media.chat, &routes.chat)]
                    {
                        if !view.is_visible() {
                            view.set_visible(true);
                            view.load_uri(uri);
                        }
                    }
                }
            }
            return true;
        }
        self.loaded_channel.borrow_mut().take();
        let previous = self.media.borrow_mut().take();
        if let Some((_, old)) = previous {
            self.discard_media(old);
        }
        self.composer.set_visible(true);
        let Some(channel) = selected.filter(|_| self.root.is_mapped()) else {
            return false;
        };
        let Some(session) = self.media_session(account) else {
            return false;
        };
        if !self.prepare_manual_admission(channel) {
            return false;
        }
        #[cfg(test)]
        if FIXTURE_REFUSE_MANUAL_MOUNT.with(Cell::get) {
            return false;
        }
        let existing = self
            .direct_players
            .borrow()
            .get(&(account, channel.url()))
            .cloned();
        let reused = existing.is_some();
        let reuse_chat = existing.as_ref().is_some_and(|owner| owner.chat.is_some());
        let media = if let Some(owner) = existing {
            let stage = self.auto_video_parking.borrow();
            let Some(stage) = stage.as_ref() else {
                return false;
            };
            if owner.player.uri().as_deref() != Some(channel.direct_routes().player.as_str())
                || std::iter::once(&owner.player)
                    .chain(owner.chat.iter())
                    .any(|view| {
                        view.parent().as_ref() != Some(stage.upcast_ref())
                            || view.network_session().as_ref() != Some(&session)
                    })
            {
                return false;
            }
            for view in std::iter::once(&owner.player).chain(owner.chat.iter()) {
                stage.remove_overlay(view);
                view.set_size_request(-1, -1);
                view.set_halign(gtk::Align::Fill);
                view.set_valign(gtk::Align::Fill);
                view.set_can_target(true);
                view.set_can_focus(true);
            }
            Media {
                player: owner.player,
                chat: owner.chat.unwrap_or_else(|| Media::new_view(&session)),
            }
        } else {
            Media::with_session(&session)
        };
        self.attach_video(&media.player, account);
        self.chat.root.add_overlay(&media.chat);
        if !reuse_chat {
            self.observe_media_errors(
                &media.chat,
                account,
                "chat",
                "Não foi possível carregar o chat.",
            );
            self.observe_chat_balance(&media.chat, account);
        }
        let (player, chat) = (media.player.clone(), media.chat.clone());
        self.media.replace(Some((account, media)));
        self.loaded_channel.replace(Some(channel.clone()));
        self.video_crash_retried.set(false);
        self.composer.set_visible(false);
        let routes = channel.direct_routes();
        if !reused {
            start(&player, &routes.player);
        }
        if !reuse_chat
            || !chat.is_visible()
            || chat.uri().as_deref() != Some(routes.chat.as_str())
            || self.balance_login_suspended.get()[channel.platform.index()]
        {
            chat.set_visible(true);
            chat.load_uri(&routes.chat);
        }
        true
    }

    pub(super) fn resume_direct(self: &Rc<Self>, channel: &Channel) {
        if !self.root.is_mapped()
            || self.video_cover.is_visible()
            || self.selected.borrow().as_ref() != Some(channel)
            || self.loaded_channel.borrow().as_ref() != Some(channel)
        {
            return;
        }
        let Some((account, player, chat)) = self
            .media
            .borrow()
            .as_ref()
            .map(|(owner, media)| (*owner, media.player.clone(), media.chat.clone()))
        else {
            return;
        };
        if account != self.account.get()
            || account != self.shown_account.get()
            || !self.media_session(account).is_some_and(|s| {
                player.network_session().as_ref() == Some(&s)
                    && chat.network_session().as_ref() == Some(&s)
            })
        {
            return;
        }
        let routes = channel.direct_routes();
        if !chat.is_visible() || chat.uri().as_deref() != Some(routes.chat.as_str()) {
            chat.set_visible(true);
            chat.load_uri(&routes.chat);
        }
        if !player.is_visible()
            || player.uri().as_deref() != Some(routes.player.as_str())
            || channel.platform == Platform::Kick
        {
            player.set_visible(true);
            player.load_uri(&routes.player);
            return;
        }
        if player.is_loading() {
            return;
        }
        let url = serde_json::to_string(&routes.player).expect("player URL");
        let js = format!(
            r#"
            if (location.href !== {url}) return 'cancel';
            const warning = document.querySelector('[aria-modal="true"],[role="alertdialog"],dialog[open],[data-a-target="player-overlay-content-gate"],[data-a-target="video-ad-label"]');
            if (warning?.getClientRects().length) return 'notice';
            const videos = document.querySelectorAll('video');
            if (videos.length !== 1 || videos[0].error) return 'reload';
            if (videos[0].paused) await videos[0].play();
            return 'playing';
        "#
        );
        let owner = player.downgrade();
        player.call_async_javascript_function(
            &js,
            None,
            Some("pokehub-direct-player"),
            None,
            gtk::gio::Cancellable::NONE,
            move |result| {
                if result.is_ok_and(|value| value.to_str() == "reload")
                    && let Some(view) = owner.upgrade().filter(|v| {
                        v.can_target()
                            && v.is_mapped()
                            && v.uri().as_deref() == Some(&routes.player)
                    })
                {
                    view.reload();
                }
            },
        );
    }
}

#[test]
fn idleterino_routes_match_the_reference() {
    let t = Routes::new(Destination::Twitch("alpha"));
    // The player sorts the query on startup. Its canonical URL must survive exact URI checks.
    assert_eq!(
        t.player,
        "https://player.twitch.tv/?channel=alpha&muted=true&parent=www.twitch.tv"
    );
    assert_eq!(t.chat, "https://www.twitch.tv/popout/alpha/chat?popout=");
    let k = Routes::new(Destination::Kick("alpha"));
    assert_eq!(k.player, "https://kick.com/alpha");
    assert_eq!(k.chat, "https://kick.com/popout/alpha/chat");
}
