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
                chat: Media::twitch_chat_url(slug),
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
                Destination::Twitch(s) => (s, "?darkpopout"),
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

pub(crate) fn start(page: &Rc<LivesPage>, account: u8, url: &str, view: &WebView, target: &str) {
    page.track_video(view, account, url);
    if url.starts_with("https://www.twitch.tv/") {
        view.set_background_color(&gtk::gdk::RGBA::new(0.098, 0.110, 0.129, 1.0));
        let weak = Rc::downgrade(page);
        view.connect_load_changed(move |view, event| {
            if matches!(event, webkit6::LoadEvent::Started | webkit6::LoadEvent::Finished)
                && let Some(page) = weak.upgrade()
                && page.direct_focused(account, view)
            {
                page.refresh_previews();
            }
        });
    }
    #[cfg(feature = "dev-logs")]
    let minimum = page
        .program
        .borrow()
        .get(usize::from(account.saturating_sub(1)))
        .is_none_or(|s| s.saved.prefs.minimum);
    #[cfg(not(feature = "dev-logs"))]
    let minimum = true;
    let page = Rc::downgrade(page);
    if let Some(settings) = WebViewExt::settings(view) {
        settings.set_media_playback_requires_user_gesture(false);
    }
    let expected = target.to_owned();
    let url = serde_json::to_string(target).expect("player URL");
    if target.starts_with("https://player.twitch.tv/?channel=")
        && let Some(manager) = view.user_content_manager()
    {
        // Atauan webview-preload.js:189, applied before the first load to avoid a reload.
        manager.add_script(&webkit6::UserScript::for_world(
            &include_str!("twitch_low_quality.js")
                .replace("__PK_URL__", &url)
                .replace("/*pk-minimum*/true", if minimum { "true" } else { "false" }),
            webkit6::UserContentInjectedFrames::TopFrame,
            webkit6::UserScriptInjectionTime::Start,
            "pokehub-direct-player",
            &["https://player.twitch.tv/*"],
            &[],
        ));
    }
    let script = include_str!("idleterino_watch.js").replace("__PK_URL__", &url);
    let player = view.downgrade();
    let pending = Rc::new(Cell::new(false));
    let generation = Rc::new(Cell::new(0_u64));
    let sample = Rc::new(Cell::new(None));
    let started = Rc::new(Cell::new(false));
    let previous_state = Rc::new(Cell::new(("", 0u32)));
    view.connect_load_changed({
        let (generation, sample, started) = (generation.clone(), sample.clone(), started.clone());
        let pending = pending.clone();
        let page = page.clone();
        move |view, event| {
            if event == webkit6::LoadEvent::Started {
                if let Some(page) = page.upgrade() {
                    view.set_is_muted(true);
                    page.sample_video(view, "reset");
                    #[cfg(feature = "dev-logs")]
                    page.refresh_twitch_overview();
                }
                generation.set(generation.get().wrapping_add(1));
                pending.set(false);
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
        let Some(page) = page.upgrade() else {
            return ControlFlow::Break;
        };
        let Some(view) = player.upgrade() else {
            #[cfg(feature = "dev-logs")]
            page.refresh_twitch_overview();
            return ControlFlow::Break;
        };
        if view.parent().is_none() {
            #[cfg(feature = "dev-logs")]
            page.refresh_twitch_overview();
            return ControlFlow::Break;
        }
        if view.uri().as_deref() != Some(expected.as_str()) {
            let previous = previous_state.get().0;
            page.sample_video(&view, "waiting");
            if previous != "waiting" {
                previous_state.set(("waiting", 0));
                #[cfg(feature = "dev-logs")]
                if previous == "advancing" {
                    page.refresh_twitch_overview();
                }
            }
            return ControlFlow::Continue;
        }
        if pending.replace(true) {
            let previous = previous_state.get().0;
            page.sample_video(&view, "pending");
            if previous != "pending" {
                previous_state.set(("pending", 0));
                #[cfg(feature = "dev-logs")]
                if previous == "advancing" {
                    page.refresh_twitch_overview();
                }
            }
            return ControlFlow::Continue;
        }
        let page = Rc::downgrade(&page);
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
                if generation.get() != revision {
                    return;
                }
                pending.set(false);
                let Some(view) = owner
                    .upgrade()
                    .filter(|v| v.parent().is_some() && v.uri().as_deref() == Some(&url))
                else {
                    return;
                };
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
                    "offline" => "offline",
                    "paused" => "paused",
                    "notice" => "notice",
                    "action" => "action",
                    "missing" => "missing",
                    "waiting" => "waiting",
                    "error" => "error",
                    _ => "unavailable",
                };
                #[cfg(feature = "dev-logs")]
                let previous = previous_state.get().0;
                #[cfg(feature = "dev-logs")]
                let refresh_overview = state == "advancing"
                    || (state == "paused" && previous != "paused")
                    || (previous == "advancing" && state != "advancing");
                if let Some(page) = page.upgrade() {
                    page.sample_video(&view, state);
                    #[cfg(feature = "dev-logs")]
                    if refresh_overview {
                        page.refresh_twitch_overview();
                    }
                }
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
    committed: Rc<Cell<bool>>,
}

// Idleterino renderer/app.js: one central chat, with the watched channels at
// its right. Reparent each WebView instead of starting another player.
pub(super) struct Preview {
    pub(super) tile: gtk::Box,
    pub(super) loading: gtk::Label,
    pub(super) picture: gtk::Overlay,
    pub(super) cover: Cover,
    pub(super) thumbnail: Cover,
    pub(super) footer: watch::Footer,
    pub(super) mode: gtk::ToggleButton,
    pub(super) official: gtk::Button,
    target: RefCell<Option<(u8, Channel)>>,
    pub(super) photo: gtk::Button,
    pub(super) image: gtk::Picture,
    pub(super) button: gtk::Button,
}

impl Preview {
    pub(super) fn new(slot: &gtk::Overlay) -> Self {
        let button = gtk::Button::new();
        button.set_cursor_from_name(Some("pointer"));
        button.add_css_class("lives-preview");
        button.set_visible(false);
        slot.add_overlay(&button);
        slot.set_clip_overlay(&button, true);
        let photo = gtk::Button::new();
        photo.add_css_class("lives-preview");
        photo.set_cursor_from_name(Some("pointer"));
        photo.set_visible(false);
        let surface = gtk::Overlay::new();
        let fallback = Platform::Twitch.icon();
        fallback.set_pixel_size(36);
        surface.set_child(Some(&fallback));
        let image = gtk::Picture::new();
        image.set_content_fit(gtk::ContentFit::Cover);
        image.set_can_shrink(true);
        surface.add_overlay(&image);
        let thumbnail = Cover::new(&surface, Shape::Video);
        photo.set_child(Some(&surface));
        let loading = label("", "lives-video-cover");
        loading.add_css_class("lives-empty-title");
        loading.add_css_class("video");
        loading.set_can_target(false);
        loading.set_xalign(0.5);
        loading.set_ellipsize(gtk::pango::EllipsizeMode::End);
        loading.set_visible(false);
        let picture = gtk::Overlay::new();
        picture.add_overlay(&photo);
        picture.set_clip_overlay(&photo, true);
        picture.add_overlay(&loading);
        picture.set_clip_overlay(&loading, true);
        let cover = Cover::new(&picture, Shape::Video);
        let mode = gtk::ToggleButton::new();
        let official = gtk::Button::new();
        #[cfg(feature = "dev-logs")]
        official.set_child(Some(&options::channel_icon(options::ChannelIcon::Open)));
        official.set_tooltip_text(Some("Abrir no canal oficial"));
        for (control, edge) in [
            (mode.upcast_ref::<gtk::Button>(), gtk::Align::Start),
            (&official, gtk::Align::End),
        ] {
            control.add_css_class("lives-thumb-action");
            control.set_cursor_from_name(Some("pointer"));
            control.set_halign(edge);
            control.set_valign(gtk::Align::Start);
            control.set_visible(false);
            picture.add_overlay(control);
            picture.set_clip_overlay(control, true);
        }
        Self {
            mode,
            official,
            target: RefCell::new(None),
            picture,
            cover,
            thumbnail,
            tile: gtk::Box::new(gtk::Orientation::Vertical, 0),
            loading,
            photo,
            image,
            footer: watch::Footer::new(),
            button,
        }
    }

    fn clear_actions(&self) {
        self.target.take();
        self.mode.set_visible(false);
        self.official.set_visible(false);
    }

    pub(super) fn action_target(&self, page: &LivesPage) -> Option<(u8, Channel)> {
        let (account, channel) = self.target.borrow().clone()?;
        (self.mode.is_mapped()
            && page.twitch_pair.get()
            && account == page.shown_account.get()
            && account == page.account.get()
            && (page.selected.borrow().as_ref() == Some(&channel)
                || page.direct_players.borrow().contains_key(&(account, channel.url()))))
            .then_some((account, channel))
    }

    pub(super) fn toggle_mode(&self, page: &Rc<LivesPage>) {
        let Some((account, channel)) = self.action_target(page) else { return };
        let key = (account, channel.url());
        let changed = if self.mode.is_active() {
            page.live_videos.borrow_mut().insert(key)
        } else {
            page.live_videos.borrow_mut().remove(&key)
        };
        // Rebinding a tile can also emit toggled. Only a new choice changes its display.
        if !changed { return; }
        if page.selected.borrow().as_ref() == Some(&channel) {
            if page.video_cover.is_visible() {
                page.set_video_hidden(false);
            }
            self.present_focused(page, &channel);
        } else {
            self.present(page, &channel, self.player().as_ref(), false);
        }
    }

    fn bind_actions(&self, page: &LivesPage, channel: &Channel) -> bool {
        let account = page.shown_account.get();
        let video = page.live_videos.borrow().contains(&(account, channel.url()));
        self.target.replace(Some((account, channel.clone())));
        self.mode.set_active(video);
        let (action, icon) = if video {
            ("Ver foto", "image-x-generic-symbolic")
        } else {
            ("Ver vídeo", "camera-video-symbolic")
        };
        if self.mode.tooltip_text().as_deref() != Some(action) {
            self.mode.set_icon_name(icon);
            self.mode.set_tooltip_text(Some(action));
            self.mode.update_property(&[gtk::accessible::Property::Label(action)]);
        }
        let title = format!("Abrir {} no canal oficial", channel.name);
        self.official.update_property(&[gtk::accessible::Property::Label(&title)]);
        self.mode.set_visible(true);
        self.official.set_visible(true);
        video
    }

    fn present_focused(&self, page: &LivesPage, channel: &Channel) {
        let media = page.media.borrow();
        let player = media
            .as_ref()
            .filter(|(account, _)| {
                *account == page.shown_account.get()
                    && page.loaded_channel.borrow().as_ref() == Some(channel)
            })
            .map(|(_, media)| &media.player);
        self.present(page, channel, player, true);
        let loading = !page.video_cover.is_visible()
            && player.is_some_and(|view| view.is_visible() && view.is_loading());
        self.loading_channel(loading.then_some(channel));
        self.footer.caption.add_css_class("selected");
    }

    fn present(
        &self,
        page: &LivesPage,
        channel: &Channel,
        player: Option<&WebView>,
        focused: bool,
    ) {
        let video = self.bind_actions(page, channel);
        if focused {
            page.video_toggle.set_visible(video);
        }
        let photos = !video && !(focused && page.video_cover.is_visible());
        self.footer.bind(page, &channel.name, player);
        let Some(view) = player else {
            self.photo.set_visible(false);
            self.thumbnail.set(false);
            self.image.set_paintable(gtk::gdk::Paintable::NONE);
            return;
        };
        let can_interact = focused
            && !photos
            && !page.video_cover.is_visible()
            && view.parent().as_ref() == Some(page.player.root.upcast_ref());
        view.set_can_target(can_interact);
        view.set_can_focus(can_interact);
        // Keep the WebView mapped and decoding. Skip compositing it under a static thumbnail.
        view.set_opacity(if photos { 0.0 } else { 1.0 });
        self.photo.set_visible(photos);
        if !photos { self.thumbnail.set(false); }
        if photos {
            let action = if focused { "Ver vídeo" } else { "Abrir chat" };
            let title = format!(
                "{action} · {} · Foto atualizada a cada 5 minutos",
                channel.name
            );
            self.photo.set_tooltip_text(Some(&title));
            self.photo
                .update_property(&[gtk::accessible::Property::Label(&title)]);
            page.refresh_thumbnail(self, view);
        }
    }

    fn loading_channel(&self, channel: Option<&Channel>) {
        if let Some(channel) = channel {
            self.loading.set_text(&format!("Carregando {}…", channel.name));
        }
        self.loading.set_visible(channel.is_some());
        self.cover.set_document(channel.is_some());
    }

    fn player(&self) -> Option<WebView> {
        self.button.child().and_downcast::<WebView>()
    }

    fn release(&self, stage: &gtk::Overlay) {
        if let Some(view) = self.player() {
            self.button.set_child(gtk::Widget::NONE);
            park(&view, stage, 320, 180);
        }
        self.button.set_visible(false);
        self.clear_actions();
        self.loading_channel(None);
        self.thumbnail.set(false);
        self.photo.set_visible(false);
        self.image.set_paintable(gtk::gdk::Paintable::NONE);
        self.footer.root.set_visible(false);
    }
}

pub(super) fn park(view: &WebView, stage: &gtk::Overlay, width: i32, height: i32) {
    view.set_can_focus(false);
    view.set_can_target(false);
    view.set_halign(gtk::Align::Start);
    view.set_valign(gtk::Align::Start);
    view.set_size_request(width, height);
    stage.add_overlay(view);
    stage.set_measure_overlay(view, false);
}

fn fill(view: &WebView) {
    view.set_size_request(-1, -1);
    view.set_halign(gtk::Align::Fill);
    view.set_valign(gtk::Align::Fill);
}

impl LivesPage {
    pub(crate) fn previewing(&self, view: &WebView) -> bool {
        self.previews
            .iter()
            .any(|slot| slot.player().as_ref() == Some(view))
    }

    pub(crate) fn park_preview(&self, view: &WebView) {
        #[cfg(feature = "dev-logs")]
        self.release_preview_chat(view);
        if let Some(stage) = self.auto_video_parking.borrow().as_ref()
            && let Some(slot) = self
                .previews
                .iter()
                .find(|s| s.player().as_ref() == Some(view))
        {
            slot.release(stage);
        }
    }

    pub(super) fn park_previews(&self) {
        #[cfg(feature = "dev-logs")]
        self.clear_default_chat();
        if let Some(stage) = self.auto_video_parking.borrow().as_ref() {
            for slot in &self.previews {
                slot.release(stage);
            }
        }
    }

    fn preview_current(&self, channel: &Channel, owner: &Owner) -> bool {
        let account = self.shown_account.get();
        account == self.account.get()
            && owner.committed.get()
            && owner.player.is_visible()
            && (self.direct_chat_parked(&owner.player) || self.previewing(&owner.player))
            && owner.player.uri().as_deref() == Some(channel.direct_routes().player.as_str())
            && self.direct_registered(account, &channel.url(), &owner.player)
    }

    pub(super) fn refresh_previews(self: &Rc<Self>) {
        if !enabled() {
            return;
        }
        if !self.twitch_pair.get() {
            self.silence_twitch();
        }
        let stage = self.auto_video_parking.borrow();
        let account = self.shown_account.get();
        let active =
            self.root.is_mapped() && account == self.account.get() && self.twitch_pair.get();
        let selected = self.selected.borrow();
        let focus = selected.as_ref().filter(|_| active);
        let platform = focus
            .map(|c| c.platform)
            .or(self.filter.get())
            .unwrap_or(Platform::Twitch);
        let owners = self.direct_players.borrow();
        let catalog = self.catalog.borrow();
        let mut candidates = catalog.iter().filter_map(|channel| {
            if !active
                || platform != Platform::Twitch
                || channel.platform != platform
                || Some(channel) == focus
            {
                return None;
            }
            let owner = owners.get(&(account, channel.url()))?;
            if self.preview_current(channel, owner) {
                return Some((channel, Some(&owner.player), false));
            }
            // Reserve the tile only. A pending document must stay in parking.
            (!owner.committed.get()
                && owner.player.is_visible()
                && self.direct_chat_parked(&owner.player)
                && self.direct_registered(account, &channel.url(), &owner.player)
                && owner.player.uri().is_none_or(|uri| uri.as_str() == channel.direct_routes().player))
                .then_some((channel, None, true))
        });
        let first = focus.map(|c| (c, None, false)).or_else(|| candidates.next());
        let next = candidates.find(|(c, _, _)| first.is_none_or(|(f, _, _)| *c != f));
        let mut tiles = [first, next];
        // A catalog reorder alone must not move a running video to the other tile.
        if focus.is_none() && next.is_some()
            && (first.and_then(|(_, v, _)| v).is_some_and(|v| self.previews[1].player().as_ref() == Some(v))
                || next.and_then(|(_, v, _)| v).is_some_and(|v| self.previews[0].player().as_ref() == Some(v)))
        {
            tiles.swap(0, 1);
        }
        self.previews[1].tile.set_visible(next.is_some());
        if focus.is_none() {
            self.video_toggle.set_visible(selected.is_some());
        }
        // Release both old positions before a swap. No page or URI is reloaded.
        for (slot, target) in self.previews.iter().zip(tiles) {
            if slot.player().as_ref() != target.and_then(|(_, v, _)| v)
                && let Some(stage) = stage.as_ref()
            {
                slot.release(stage);
            }
        }
        for (slot, target) in self.previews.iter().zip(tiles) {
            let Some((channel, view, pending)) = target else {
                slot.clear_actions();
                slot.loading_channel(None);
                slot.thumbnail.set(false);
                slot.photo.set_visible(false);
                slot.image.set_paintable(gtk::gdk::Paintable::NONE);
                slot.footer.root.set_visible(false);
                continue;
            };
            if pending {
                slot.loading_channel(Some(channel));
                slot.present(self, channel, None, false);
                continue;
            }
            if let Some(view) = view {
                slot.loading_channel(None);
                let Some(stage) = stage.as_ref() else {
                    continue;
                };
                slot.present(self, channel, Some(view), false);
                slot.footer.caption.remove_css_class("selected");
                if slot.player().is_none() {
                    stage.remove_overlay(view);
                    fill(view);
                    slot.button.set_child(Some(view));
                    let title = format!("Abrir chat de {}", channel.name);
                    slot.button.set_tooltip_text(Some(&title));
                    slot.button
                        .update_property(&[gtk::accessible::Property::Label(&title)]);
                    slot.button.set_visible(true);
                }
            } else {
                slot.present_focused(self, channel);
            }
        }
        #[cfg(feature = "dev-logs")]
        self.sync_default_chat(tiles[0].map(|(channel, _, _)| channel));
    }

    pub(super) fn focus_preview(self: &Rc<Self>, button: &gtk::Button) {
        let Some(view) = button.child().and_downcast::<WebView>() else {
            return;
        };
        let account = self.shown_account.get();
        let channel = self
            .catalog
            .borrow()
            .iter()
            .find(|channel| {
                self.root.is_mapped()
                    && channel.platform == Platform::Twitch
                    && self
                        .direct_players
                        .borrow()
                        .get(&(account, channel.url()))
                        .is_some_and(|owner| {
                            owner.player == view && self.preview_current(channel, owner)
                        })
            })
            .cloned();
        if let Some(channel) = channel {
            self.select_channel(&channel);
        }
    }

    #[cfg(test)]
    pub(crate) fn fixture_watching(&self) -> [(gtk::Button, Option<WebView>); 2] {
        self.previews
            .each_ref()
            .map(|slot| (slot.button.clone(), slot.player()))
    }

    #[cfg(test)]
    pub(crate) fn fixture_audio(&self) -> [gtk::Button; 2] {
        self.previews
            .each_ref()
            .map(|slot| slot.footer.sound.clone())
    }

    #[cfg(test)]
    pub(crate) fn fixture_photos(&self) -> [Option<gtk::gdk::Paintable>; 2] {
        self.previews.each_ref().map(|slot| slot.image.paintable())
    }

    #[cfg(test)]
    pub(crate) fn fixture_watch_info(&self) -> [(String, String, u64, gtk::graphene::Rect); 2] {
        self.previews.each_ref().map(|slot| {
            let footer = &slot.footer;
            let name = footer.caption.text();
            assert!(
                footer.root.is_mapped()
                    && !footer.status.layout().is_ellipsized()
            );
            assert_eq!(footer.caption.tooltip_text().as_deref(), Some(name.as_str()));
            (
                name.to_string(),
                footer.status.text().to_string(),
                footer.elapsed(),
                footer.root.compute_bounds(&self.root).unwrap(),
            )
        })
    }

    #[cfg(test)]
    pub(crate) fn fixture_watching_geometry(&self) -> [gtk::graphene::Rect; 3] {
        [
            self.chat.root.upcast_ref::<gtk::Widget>(),
            self.player.root.upcast_ref(),
            self.previews[1].button.upcast_ref(),
        ]
        .map(|widget| widget.compute_bounds(&self.root).unwrap())
    }

    pub(super) fn new_direct_chat(
        self: &Rc<Self>,
        account: u8,
        session: &webkit6::NetworkSession,
    ) -> WebView {
        let chat = Media::new_view(session);
        chat.connect_create(|_, _| None);
        chat.connect_permission_request(|_, request| {
            request.deny();
            true
        });
        chat.connect_authenticate(|_, request| {
            request.cancel();
            true
        });
        chat.connect_script_dialog(|_, _| true);
        #[cfg(feature = "dev-logs")]
        self.prepare_twitch_chat(&chat, account);
        self.observe_media_errors(&chat, account, "chat", "Não foi possível carregar o chat.");
        chat
    }

    pub(crate) fn prepare_auto_chat(
        self: &Rc<Self>,
        account: u8,
        session: &webkit6::NetworkSession,
        stage: &gtk::Overlay,
        uri: &str,
    ) -> WebView {
        #[cfg(feature = "dev-logs")]
        if let Some(chat) = self.take_standalone_chat(account, session, uri) {
            park(&chat, stage, 360, 400);
            return chat;
        }
        let chat = self.new_direct_chat(account, session);
        park(&chat, stage, 360, 400);
        chat.load_uri(uri);
        chat
    }

    pub(crate) fn register_direct_auto(
        self: &Rc<Self>,
        account: u8,
        url: &str,
        view: &WebView,
        chat: Option<&WebView>,
    ) {
        let committed = Rc::new(Cell::new(false));
        self.direct_players.borrow_mut().insert(
            (account, url.to_owned()),
            Owner {
                player: view.clone(),
                chat: chat.cloned(),
                committed: committed.clone(),
            },
        );
        #[cfg(feature = "dev-logs")]
        if account == self.shown_account.get() && chat.is_some() {
            self.points.list_changed.set(true);
        }
        let weak = Rc::downgrade(self);
        view.connect_load_changed(move |_, event| {
            if matches!(
                event,
                webkit6::LoadEvent::Started | webkit6::LoadEvent::Committed
            ) {
                committed.set(event == webkit6::LoadEvent::Committed);
                if let Some(page) = weak.upgrade() {
                    page.refresh_previews();
                }
            }
        });
        let weak = Rc::downgrade(self);
        view.connect_uri_notify(move |_| {
            if let Some(page) = weak.upgrade() {
                page.refresh_previews();
            }
        });
        self.observe_media_errors(view, account, "video", "Não foi possível carregar o vídeo.");
        if let Some(chat) = chat {
            self.observe_chat_balance(chat, account);
            #[cfg(feature = "dev-logs")]
            {
                let weak = Rc::downgrade(self);
                chat.connect_uri_notify(move |_| {
                    if let Some(page) = weak.upgrade() {
                        page.refresh_previews();
                    }
                });
                self.refresh_previews();
            }
        }
    }

    pub(crate) fn direct_chat_parked(&self, chat: &WebView) -> bool {
        #[cfg(feature = "dev-logs")]
        if self.borrowed_auto_chat(chat) {
            return true;
        }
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

    pub(crate) fn release_revoked_focus(self: &Rc<Self>, account: u8, view: &WebView) {
        if self.direct_focused(account, view) {
            self.selected.take();
            self.show_selection(false);
        }
    }

    pub(crate) fn unregister_direct_auto(self: &Rc<Self>, account: u8, url: &str, view: &WebView) {
        #[cfg(feature = "dev-logs")]
        self.release_preview_chat(view);
        let key = (account, url.to_owned());
        self.direct_players.borrow_mut().retain(|k, owner| {
            let remove = *k == key && owner.player == *view;
            #[cfg(feature = "dev-logs")]
            if remove && account == self.shown_account.get() && owner.chat.is_some() {
                self.points.list_changed.set(true);
            }
            !remove
        });
        self.refresh_previews();
    }

    // Manual picks do not have the background reader installed by Auto.
    pub(super) fn parked_manual_scope(
        &self,
        account: u8,
        channel: &Channel,
        view: &WebView,
    ) -> Option<crate::chrome_lives_auto::TwitchOwner> {
        if !enabled()
            || !self.auto.is_active()
            || channel.platform != Platform::Twitch
            || !self.direct_chat_parked(view)
            || !self.owns_visible_chat(account, view)
            || self
                .direct_players
                .borrow()
                .contains_key(&(account, channel.url()))
            || self.selected.borrow().as_ref() != Some(channel)
            || self.loaded_channel.borrow().as_ref() != Some(channel)
            || self.direct_points_session().as_ref() != Some(&view.network_session()?)
            || self.account.get() != account
            || view.uri().as_deref() != Some(channel.direct_routes().chat.as_str())
            || view.is_loading()
        {
            return None;
        }
        if !self.twitch_auto_enabled(account) || !self.twitch_candidates(account).contains(&channel.url()) {
            return None;
        }
        self.twitch_owner(account)
    }

    // Preserve the selected chat and its owner when Lives is hidden.
    pub(super) fn park_selected_chat(&self, account: u8, media: &Media) {
        let Some(stage) = self.auto_video_parking.borrow().clone() else {
            return;
        };
        let Some(channel) = self.loaded_channel.borrow().clone() else {
            return;
        };
        if channel.platform != Platform::Twitch
            || media.chat.parent().as_ref() != Some(self.chat.root.upcast_ref())
            || self.selected.borrow().as_ref() != Some(&channel)
            || !self.owns_visible_chat(account, &media.chat)
            || self
                .direct_players
                .borrow()
                .get(&(account, channel.url()))
                .map_or(!self.auto.is_active(), |owner| {
                    owner.player != media.player || owner.chat.as_ref() != Some(&media.chat)
                })
            || self
                .media_sessions
                .borrow()
                .get(usize::from(account.saturating_sub(1)))
                .and_then(Option::as_ref)
                .is_none_or(|session| {
                    media.player.network_session().as_ref() != Some(session)
                        || media.chat.network_session().as_ref() != Some(session)
                })
        {
            return;
        }
        self.chat.root.remove_overlay(&media.chat);
        media.chat.set_zoom_level(1.0);
        park(&media.chat, &stage, 360, 400);
    }

    pub(super) fn unpark_selected_chat(&self, view: &WebView) -> bool {
        if let Some(stage) = self.auto_video_parking.borrow().as_ref()
            && view.parent().as_ref() == Some(stage.upcast_ref())
        {
            stage.remove_overlay(view);
            fill(view);
            return true;
        }
        false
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
            if view == &media.player {
                if owner.chat.is_some() {
                    park(view, stage, 320, 180);
                } else {
                    park(view, stage, 480, 270);
                }
            } else {
                view.set_zoom_level(1.0);
                park(view, stage, 360, 400);
            }
        }
        true
    }

    pub(super) fn update_direct(
        self: &Rc<Self>,
        selected: Option<&Channel>,
        recover: bool,
    ) -> bool {
        let account = self.shown_account.get();
        #[cfg(feature = "dev-logs")]
        if self.account.get() != account {
            self.clear_default_chat();
        }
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
        let routes = channel.direct_routes();
        #[cfg(feature = "dev-logs")]
        let standalone = {
            let chat = if existing.is_none() && channel.platform == Platform::Twitch {
                self.take_standalone_chat(account, &session, &routes.chat)
            } else {
                None
            };
            self.clear_default_chat();
            chat
        };
        #[cfg(not(feature = "dev-logs"))]
        let standalone = None;
        let reused = existing.is_some();
        let auto_chat = existing.as_ref().is_some_and(|owner| owner.chat.is_some());
        let reuse_chat = auto_chat || standalone.is_some();
        let media = if let Some(owner) = existing {
            self.park_preview(&owner.player);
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
                fill(view);
                view.set_can_target(true);
                view.set_can_focus(true);
            }
            Media {
                player: owner.player,
                chat: owner.chat.unwrap_or_else(|| Media::new_view(&session)),
            }
        } else if let Some(chat) = standalone {
            Media { player: Media::new_view(&session), chat }
        } else {
            Media::with_session(&session)
        };
        self.attach_video(&media.player, account);
        self.chat.root.add_overlay(&media.chat);
        if !reuse_chat {
            #[cfg(feature = "dev-logs")]
            if channel.platform == Platform::Twitch {
                self.prepare_twitch_chat(&media.chat, account);
            } else {
                self.chat_cover.observe(&media.chat, &self.chat.root);
            }
            self.observe_media_errors(
                &media.chat,
                account,
                "chat",
                "Não foi possível carregar o chat.",
            );
        }
        if !auto_chat {
            self.observe_chat_balance(&media.chat, account);
        }
        let (player, chat) = (media.player.clone(), media.chat.clone());
        self.media.replace(Some((account, media)));
        self.loaded_channel.replace(Some(channel.clone()));
        self.video_crash_retried.set(false);
        self.composer.set_visible(false);
        if !reused {
            start(self, account, &channel.url(), &player, &routes.player);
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
            const warning = [...document.querySelectorAll('[aria-modal="true"],[role="alertdialog"],dialog[open],[data-a-target="player-overlay-content-gate"],[data-a-target="video-ad-label"],[data-a-target="content-classification-gate-overlay-start-watching-button"],[data-a-target="player-overlay-mature-accept"]')].some(n => n.getClientRects().length);
            if (warning) return 'notice';
            const videos = document.querySelectorAll('video');
            if (videos.length !== 1 || videos[0].error) return 'reload';
            if (videos[0].paused) await videos[0].play();
            return 'playing';
        "#
        );
        let owner = player.downgrade();
        let page = Rc::downgrade(self);
        let revision = self.video_recovery_revision.get();
        player.call_async_javascript_function(
            &js,
            None,
            Some("pokehub-direct-player"),
            None,
            gtk::gio::Cancellable::NONE,
            move |result| {
                if result.is_ok_and(|value| value.to_str() == "reload")
                    && let Some(page) = page.upgrade()
                    && page.video_recovery_revision.get() == revision
                    && page.account.get() == account
                    && page.shown_account.get() == account
                    && !page.video_cover.is_visible()
                    && let Some(view) = owner.upgrade()
                    && page.direct_focused(account, &view)
                    && view.is_mapped()
                    && !view.is_loading()
                    && view.uri().as_deref() == Some(&routes.player)
                    && page
                        .media_session(account)
                        .is_some_and(|s| view.network_session().as_ref() == Some(&s))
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
    assert_eq!(t.chat, "https://www.twitch.tv/popout/alpha/chat?darkpopout");
    let k = Routes::new(Destination::Kick("alpha"));
    assert_eq!(k.player, "https://kick.com/alpha");
    assert_eq!(k.chat, "https://kick.com/popout/alpha/chat");
}
