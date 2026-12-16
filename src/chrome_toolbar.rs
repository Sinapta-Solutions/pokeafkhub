#[cfg(feature = "dev-logs")]
use crate::chrome_log::ActivityPanel;
use crate::{chrome_lives, chrome_pages};
#[cfg(feature = "lives-media")]
use crate::chrome_lives_auto::{PlaybackOwner, TwitchOwner};
use crate::chrome_restock::{
    LiveDiscoveryResult, LiveDiscoveryStatus, LiveDiscoveryTicket, Status,
    live_catalog_discovery_ready, load_control, load_lives_status, load_status,
    valid_avatar,
};
use crate::chrome_update::{self, DOWNLOAD, DownloadProgress, MAX_NOTES, ReleaseNotes};
use gtk::cairo;
#[cfg(not(feature = "lives-media"))]
use gtk::prelude::*;
use gtk4 as gtk;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
#[cfg(feature = "lives-media")]
use webkit6::prelude::*;
use serde::de::DeserializeOwned;
use std::{
    cell::{Cell, RefCell},
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::unix::fs::FileTypeExt,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    rc::Rc,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(crate) const OUTER_WAYLAND_DISPLAY_ENV: &str = "POKEAFK_HUB_OUTER_WAYLAND_DISPLAY";
pub(crate) const OUTER_XDG_RUNTIME_DIR_ENV: &str = "POKEAFK_HUB_OUTER_XDG_RUNTIME_DIR";

const TOOLBAR_SPACING: i32 = 48;
const TOOLBAR_CSS: &str = "
    @define-color visor_menu #202228;
    @define-color visor_raised #2b2e34;
    @define-color visor_edge #50545d;
    @define-color visor_stroke #090a0c;
    @define-color visor_accent #c9ff47;

    tooltip, tooltip.background {
        background: #202228;
        color: #f6f7fa;
        opacity: 1;
        border: 1px solid #68707b;
    }
    tooltip label { color: #f6f7fa; opacity: 1; text-shadow: none; }

    .hub-update-banner > contents {
        padding: 0;
        border: 0;
        border-radius: 0;
        box-shadow: none;
        background: transparent;
    }
    .hub-update {
        background-color: #2a3726;
        color: #eff0f2;
        border-bottom: 1px solid #698747;
        padding: 4px 10px;
        font-size: 13px;
        font-weight: 700;
    }
    .hub-update-icon { color: @visor_accent; }
    .hub-update button {
        background: @visor_accent;
        color: #18200a;
        border: 1px solid @visor_accent;
        border-radius: 0;
        box-shadow: none;
        min-height: 26px;
        font-size: 12px;
        font-weight: 700;
        padding: 0 9px;
    }
    .hub-update button:hover { background: #e0ff9c; }
    .hub-update button:disabled {
        background: @visor_raised;
        border-color: @visor_edge;
        color: #c3c8cf;
    }
    .hub-update button:focus-visible {
        outline: 1px solid #eff0f2;
        outline-offset: 2px;
    }
    .hub-update-progress trough, .hub-update-progress progress {
        border: 0;
        border-radius: 0;
        min-height: 8px;
        min-width: 2px;
    }
    .hub-update-progress trough {
        background: repeating-linear-gradient(to right, @visor_edge 0px, @visor_edge 10px,
            @visor_menu 10px, @visor_menu 13px);
    }
    .hub-update-progress progress {
        background: repeating-linear-gradient(to right, @visor_accent 0px, @visor_accent 10px,
            @visor_menu 10px, @visor_menu 13px);
    }
    .hub-update-progress text { color: #d8dbe0; }
    .hub-update-notes > contents {
        border-radius: 0;
        background-color: @visor_menu;
        color: #eff0f2;
        border: 1px solid @visor_edge;
        border-top: 2px solid @visor_accent;
        padding: 10px 12px;
    }
    .hub-update-notes-title { color: @visor_accent; font-weight: 700; }
    .hub-update-notes-item { border-top: 1px solid @visor_edge; padding-top: 6px; }
    .hub-update-notes-item-title { font-weight: 700; }
    .hub-update-notes-summary { color: #d8dbe0; }


    .hub-toolbar {
        background-color: @visor_raised;
        color: #eff0f2;
        border-bottom: 1px solid @visor_stroke;
        font-family: 'Tektur', sans-serif;
    }
    .hub-nav .nav-tab {
        padding: 0 24px;
        color: #b9bec8;
        font-family: 'UAV OSD Sans Mono', 'Tektur', sans-serif;
        font-size: 22px;
        font-weight: 400;
    }
    .hub-nav button.nav-tab {
        background: transparent;
        border: 0;
        border-radius: 0;
        box-shadow: none;
    }
    .hub-nav button.nav-tab:hover { background: #363a42; }
    .hub-nav button.nav-tab:focus-visible { outline: 1px solid @visor_accent; }
    .hub-nav .nav-tab + .nav-tab { border-left: 1px solid #2e3137; }
    .hub-nav .current-page { background-color: #1d1f24; color: @visor_accent; }
    .hub-nav button.current-page { background-color: #1d1f24; }
    .hub-toolbar button.hub-dev-tool {
        background: #24262b;
        color: #dbe1df;
        border: 1px solid #60666c;
        border-radius: 0;
        min-width: 32px;
        min-height: 32px;
        padding: 0;
        box-shadow: none;
    }
    .hub-toolbar button.hub-dev-tool:focus-visible { outline: 1px solid @visor_accent; }
    .hub-toolbar button.hub-dev-tool:hover,
    .hub-toolbar button.hub-dev-tool:checked {
        background: #2d3428;
        border-color: #839568;
        color: @visor_accent;
    }

    .hub-log-button {
        background: #202228;
        color: #eff0f2;
        border: 1px solid @visor_edge;
        border-radius: 2px;
        box-shadow: none;
        padding: 0 12px;
        min-height: 34px;
        font-size: 13px;
        font-weight: 700;
    }
    .hub-log-button:hover, .hub-log-button:checked { color: @visor_accent; border-color: @visor_accent; }
    .hub-log-button image { -gtk-icon-size: 16px; }
    .hub-page, .hub-log-panel { background: #1d1f24; color: #eff0f2; font-family: 'Tektur', sans-serif; }
    .hub-log-panel { background: @visor_menu; border-left: 1px solid @visor_edge; }
    .hub-page-frame { padding: 24px 28px; }
    .hub-page-title { color: #eff0f2; font-size: 30px; font-weight: 700; }
    .hub-page-note { color: #c4c9d1; font-size: 14px; }
    .hub-schedule-icon { color: #e6efda; }
    .hub-schedule-icon.sale { color: #e9daee; }
    .hub-schedule-label { font-size: 10px; font-weight: 650; color: #c6cbd0; }
    .hub-schedule-time { font-family: 'Quantico', monospace; font-size: 16px; font-weight: 700; }
    .hub-schedule-time.waiting { font-family: 'Tektur', sans-serif; font-size: 13px; }
    .hub-chrome-stacked .hub-nav { border-top: 1px solid #393c42; }
    .hub-chrome-stacked .hub-nav .nav-tab { font-size: 16px; padding: 0 12px; }
    .hub-chrome-narrow .hub-nav .nav-tab { font-size: 12px; padding: 0 3px; min-width: 0; }
    .hub-chrome-narrow button.hub-dev-tool { min-width: 28px; min-height: 28px; }

    .visor-select > button {
        background: @visor_raised;
        color: #eff0f2;
        border: 1px solid @visor_edge;
        border-radius: 100px;
        box-shadow: none;
        padding: 0;
        min-height: 34px;
    }
    .visor-select > button:hover, .visor-select > button:checked {
        background: #363a42;
        border-color: @visor_accent;
    }
    .visor-select > button:focus-visible {
        outline: 1px solid @visor_accent;
        outline-offset: 2px;
    }
    .profile-identity { font-weight: 650; }
    .profile-subtitle { font-weight: 400; }
    .profile-avatar {
        background: @visor_stroke;
        border: 1px solid @visor_accent;
        border-radius: 100px;
        color: @visor_accent;
    }
    .visor-select > button .profile-avatar-frame { margin: 6px 0 6px 6px; }
    .visor-select > button .profile-slot {
        background: #ececee;
        color: #18191c;
        border-left: 1px solid @visor_stroke;
        border-radius: 0 100px 100px 0;
        padding: 0 11px 0 9px;
        font-size: 11px;
        font-weight: 700;
    }
    .visor-select > button .profile-slot.numbered {
        min-width: 27px;
        font-family: 'Quantico', monospace;
        font-size: 23px;
        font-weight: 700;
    }
    .visor-select > button:hover .profile-slot,
    .visor-select > button:checked .profile-slot { background: #fff; }
    .visor-select > popover,
    .visor-select > popover > contents {
        background: transparent;
        border: 0;
        border-radius: 0;
        box-shadow: none;
        padding: 0;
    }
    .visor-select popover list {
        background: @visor_menu;
        color: #eff0f2;
        border: 1px solid @visor_edge;
        border-radius: 0 0 5px 0;
        box-shadow: none;
        padding: 3px;
        margin: 0;
    }
    .visor-select popover row {
        min-height: 24px;
        margin: 0;
        padding: 3px;
        border-radius: 0;
        color: #eff0f2;
        background: transparent;
        font-weight: 600;
    }
    .visor-select popover row + row { border-top: 1px solid @visor_raised; }
    .visor-select popover row:hover { background-color: #363a42; }
    .visor-select popover row:selected {
        background-color: @visor_accent;
        color: #171b0c;
    }
    .visor-select popover .profile-selection { opacity: 0; }
    .visor-select popover row:selected .profile-selection { opacity: 1; }
    .visor-select popover row:focus-visible {
        outline: 1px solid #eff0f2;
        outline-offset: -1px;
    }
    .visor-select popover row:selected:focus-visible { outline-color: #36451c; }
";

#[derive(Clone, Debug, PartialEq, Eq)]
struct HostDisplay {
    wayland_display: OsString,
    runtime_dir: OsString,
}

impl HostDisplay {
    fn from_env() -> Option<Self> {
        Self::from_values(
            std::env::var_os(OUTER_WAYLAND_DISPLAY_ENV),
            std::env::var_os(OUTER_XDG_RUNTIME_DIR_ENV),
        )
    }

    fn from_values(
        wayland_display: Option<OsString>,
        runtime_dir: Option<OsString>,
    ) -> Option<Self> {
        let wayland_display = wayland_display.filter(|value| !value.is_empty())?;
        let runtime_dir = runtime_dir.filter(|value| !value.is_empty())?;
        if !Path::new(&runtime_dir).is_absolute() {
            return None;
        }
        let display = Path::new(&wayland_display);
        if !display.is_absolute() {
            let mut parts = display.components();
            if !matches!(parts.next(), Some(Component::Normal(_))) || parts.next().is_some() {
                return None;
            }
        }
        Some(Self {
            wayland_display,
            runtime_dir,
        })
    }

    fn socket_path(&self) -> PathBuf {
        let display = Path::new(&self.wayland_display);
        if display.is_absolute() {
            display.to_path_buf()
        } else {
            Path::new(&self.runtime_dir).join(display)
        }
    }

    fn is_available(&self) -> bool {
        let path = self.socket_path();
        fs::metadata(&path).is_ok_and(|metadata| metadata.file_type().is_socket())
            && std::os::unix::net::UnixStream::connect(path).is_ok()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LiveListScope {
    account: u8,
    character: String,
    session: String,
    href: String,
    token: String,
}

impl LiveListScope {
    #[cfg(feature = "lives-media")]
    fn playback(&self) -> crate::chrome_lives_auto::Scope {
        crate::chrome_lives_auto::Scope {
            account: self.account, character: self.character.clone(), session: self.session.clone(),
            document_href: self.href.clone(), document_token: self.token.clone(),
        }
    }

    fn current(account: u8, status: &Status) -> Option<Self> {
        Some(Self {
            account,
            character: status.character.clone().filter(|_| status.connected)?,
            session: status.session.clone().filter(|_| status.connected)?,
            href: status.document_href.clone()?,
            token: status.document_token.clone()?,
        })
    }
}

#[cfg(feature = "lives-media")]
fn auto_surface_supported() -> bool {
    #[cfg(test)]
    return std::env::var_os("FIXTURE_AUTO_LOCAL").is_some();
    #[cfg(not(test))]
    true
}

#[cfg(all(test, feature = "lives-media"))]
thread_local! {
    static TEST_RUNTIME_MEDIA: RefCell<Vec<(bool, u8, String, gtk::glib::WeakRef<webkit6::WebView>)>> = RefCell::new(Vec::new());
    static TEST_KICK_CONFIRMATION: RefCell<Option<crate::chrome_lives_auto::SessionConfirmation>> = const { RefCell::new(None) };
    static TEST_STOP_AUTO_TICK: Cell<bool> = const { Cell::new(false) };
    static TEST_AUTO_TICK_STOPPED: Cell<bool> = const { Cell::new(false) };
}

#[cfg(all(test, feature = "lives-media"))]
pub(crate) fn fixture_manual_media_event(started: bool, account: u8, url: &str, view: &webkit6::WebView) {
    TEST_RUNTIME_MEDIA.with(|events| events.borrow_mut().push((started, account, format!("manual:{url}"), view.downgrade())));
}

#[cfg(all(test, feature = "lives-media"))]
pub(crate) fn fixture_stop_auto_tick() {
    TEST_STOP_AUTO_TICK.with(|stop| stop.set(true));
}

#[cfg(all(test, feature = "lives-media"))]
pub(crate) fn fixture_auto_tick_stopped() -> bool {
    TEST_AUTO_TICK_STOPPED.with(Cell::get)
}

#[cfg(all(test, feature = "lives-media"))]
fn fixture_kick_confirmation(
    scope: &crate::chrome_lives_auto::Scope,
    now: u64,
) -> Option<crate::chrome_lives_auto::SessionConfirmation> {
    TEST_KICK_CONFIRMATION.with(|proof| {
        proof.borrow().clone().filter(|proof| {
            proof.scope == *scope && proof.valid_until > now
        })
    })
}

#[cfg(feature = "lives-media")]
struct AutoRuntimePlayer {
    lives: std::rc::Weak<chrome_lives::LivesPage>,
    dir: PathBuf,
    stage_available: bool,
    retry_after: std::collections::BTreeMap<(u8, String), Instant>,
    #[cfg(test)] fail_close: Rc<Cell<bool>>,
}
#[cfg(feature = "lives-media")]
struct AutoRuntimeHandle<S> {
    scope: S,
    channel: crate::chrome_lives_auto::Channel,
    #[cfg(test)] account: u8,
    #[cfg(test)] url: String,
    view: webkit6::WebView,
    direct_chat: Option<webkit6::WebView>,
    stage: gtk::Overlay,
    failed: Rc<Cell<bool>>,
}

#[cfg(all(test, feature = "lives-media"))]
fn auto_media_uri() -> Option<&'static str> {
    if auto_surface_supported() { return Some("http://127.0.0.1:18765/player.html"); }
    None
}

#[cfg(feature = "lives-media")]
fn auto_scope_is_current(dir: &Path, scope: &crate::chrome_lives_auto::Scope) -> bool {
    let status = load_lives_status(dir, scope.account);
    LiveListScope::current(scope.account, &status).is_some_and(|current| {
        current.character == scope.character && current.session == scope.session
            && current.href == scope.document_href && current.token == scope.document_token
            && crate::chrome_restock::live_playback_preference(dir, scope.account, &scope.character)
    })
}

#[cfg(feature = "lives-media")]
fn with_auto_owner<S: PlaybackOwner, T>(
    dir: &Path, page: &chrome_lives::LivesPage, scope: &S,
    channel: &crate::chrome_lives_auto::Channel, effect: impl FnOnce() -> T,
) -> Option<T> {
    use crate::chrome_lives_auto::Platform;
    if let Some(owner) = scope.twitch() {
        return (channel.platform == Platform::Twitch && page.auto_twitch_confirmation(dir, owner.account).is_some()
            && page.twitch_owner(owner.account).as_ref() == Some(owner)
            && page.twitch_candidates(owner.account).contains(&channel.url)).then(effect);
    }
    let game = scope.game()?;
    let authorized = match channel.platform {
        Platform::Kick => auto_kick_admission(game).is_some(),
        Platform::Twitch => cfg!(test) && page.auto_twitch_confirmation(dir, game.account).is_some(),
    };
    if !authorized { return None }
    crate::chrome_restock::with_live_document(dir, game, || auto_scope_is_current(dir, game).then(effect))?
}

#[cfg(feature = "lives-media")]
impl<S: PlaybackOwner + 'static> crate::chrome_lives_auto::Player<S> for AutoRuntimePlayer {
    type Handle = AutoRuntimeHandle<S>;
    type Error = ();
    fn start(&mut self, scope: &S, channel: &crate::chrome_lives_auto::Channel) -> Result<Self::Handle, crate::chrome_lives_auto::StartError<()>> {
        use crate::chrome_lives_auto::StartError::Unavailable;
        if !auto_surface_supported() || !self.stage_available { return Err(Unavailable(())); }
        let page = self.lives.upgrade().ok_or(Unavailable(()))?;
        use crate::chrome_lives_auto::Platform;
        let destination = channel.destination().ok_or(Unavailable(()))?;
        let now = Instant::now();
        self.retry_after.retain(|_, until| *until > now);
        if self.retry_after.contains_key(&(scope.account(), channel.url.clone())) {
            return Err(crate::chrome_lives_auto::StartError::LocalNoEffect(()));
        }
        let failed = Rc::new(Cell::new(false));
        #[cfg(test)]
        let fixture_target = auto_media_uri().map(|target| {
            if std::env::var_os("FIXTURE_AUTO_STREAM_ID").is_some() {
                format!("{target}?stream={}", destination.fixture_stream_id())
            } else {
                target.to_owned()
            }
        });
        #[cfg(test)]
        let target = fixture_target.unwrap_or_else(|| destination.url());
        #[cfg(not(test))]
        let target = destination.url();
        let direct = chrome_lives::idleterino::enabled()
            .then(|| chrome_lives::idleterino::Routes::for_view(destination));
        let target = direct.as_ref().map_or(target, |routes| routes.player.clone());
        let start = || {
            let (view, stage) = page.mount_auto_video(scope.account(), &channel.url)
                .ok_or(crate::chrome_lives_auto::StartError::LocalNoEffect(()))?;
            view.set_halign(gtk::Align::Start);
            view.set_valign(gtk::Align::Start);
            if direct.is_some() && channel.platform == Platform::Twitch {
                view.set_size_request(320, 180);
            } else {
                view.set_size_request(480, 270);
            }
            if !view.is_mapped() {
                stage.remove_overlay(&view);
                return Err(crate::chrome_lives_auto::StartError::LocalNoEffect(()));
            }
            view.connect_create(|_, _| None);
            view.connect_permission_request(|_, request| { request.deny(); true });
            view.connect_authenticate(|_, request| { request.cancel(); true });
            view.connect_script_dialog(|_, _| true);
            let expected = target.clone();
            let committed = Rc::new(Cell::new(false));
            view.connect_load_changed({
                let failed = failed.clone();
                let expected = expected.clone();
                let committed = committed.clone();
                move |view, event| {
                    if event == webkit6::LoadEvent::Committed {
                        committed.set(true);
                        if view.uri().as_deref() != Some(expected.as_str()) {
                            failed.set(true);
                        }
                    }
                }
            });
            view.connect_uri_notify({
                let failed = failed.clone();
                move |view| {
                    if committed.get() && view.uri().as_deref() != Some(expected.as_str()) {
                        failed.set(true);
                    }
                }
            });
            view.connect_web_process_terminated({
                let failed = failed.clone();
                move |_, _| failed.set(true)
            });
            view.connect_load_failed({
                let failed = failed.clone();
                move |_, _, _, error| {
                    if !error.matches(webkit6::NetworkError::Cancelled) {
                        failed.set(true);
                    }
                    !chrome_lives::idleterino::enabled()
                }
            });
            let mut direct_chat = None;
            if let Some(routes) = direct.as_ref() {
                if channel.platform == Platform::Twitch {
                    let Some(session) = view.network_session() else {
                        stage.remove_overlay(&view);
                        return Err(Unavailable(()));
                    };
                    let chat = page.prepare_auto_chat(scope.account(), &session, &stage, &routes.chat);
                    direct_chat = Some(chat);
                }
                page.register_direct_auto(scope.account(), &channel.url, &view, direct_chat.as_ref());
                chrome_lives::idleterino::start(&page, scope.account(), &channel.url, &view, &target);
            } else {
                if channel.platform == Platform::Twitch {
                    crate::chrome_lives_media::Media::start_twitch_channel(&view, &target);
                }
                view.load_uri(&target);
            }
            Ok((view, stage, direct_chat))
        };
        let (view, stage, direct_chat) = with_auto_owner(&self.dir, &page, scope, channel, start)
            .ok_or(Unavailable(()))??;
        if channel.platform == Platform::Twitch {
            let balance_uri = direct.as_ref().map_or(&target, |routes| &routes.chat);
            observe_auto_balance(&page, &self.dir, scope, channel, balance_uri, direct_chat.as_ref().unwrap_or(&view));
        }
        #[cfg(test)]
        TEST_RUNTIME_MEDIA.with(|events| events.borrow_mut().push((true, scope.account(), channel.url.clone(), view.downgrade())));
        Ok(AutoRuntimeHandle {
            scope: scope.clone(), channel: channel.clone(),
            #[cfg(test)] account: scope.account(),
            #[cfg(test)] url: channel.url.clone(),
            view, direct_chat, stage, failed,
        })
    }
    #[cfg(feature="dev-logs")]
    fn twitch_limit(&self, scope:&S) -> usize {
        self.lives.upgrade().map_or(2, |lives| match scope.twitch() {
            Some(owner) => lives.twitch_owner_limit(owner),
            None => scope.game().map_or(2, |game| lives.twitch_limit(game)),
        })
    }
    #[cfg(feature="dev-logs")]
    fn twitch_plan(&self, scope:&S, eligible:&std::collections::BTreeSet<&crate::chrome_lives_auto::Channel>, running:&std::collections::BTreeSet<&crate::chrome_lives_auto::Channel>, manual:bool) -> Option<std::collections::BTreeSet<crate::chrome_lives_auto::Channel>> {
        let lives = self.lives.upgrade()?;
        match scope.twitch() {
            Some(owner) => lives.choose_twitch_for_owner(owner, eligible, running, manual),
            None => lives.choose_twitch(scope.game()?, eligible, running, manual),
        }
    }
    fn failed(&self, handle: &Self::Handle) -> bool {
        handle.failed.get()
    }
    fn focused(&self, handle: &Self::Handle) -> bool {
        chrome_lives::idleterino::enabled() && self.lives.upgrade()
            .is_some_and(|page| page.direct_focused(handle.scope.account(), &handle.view))
    }
    fn can_focus(&self, handle: &Self::Handle) -> bool {
        if !chrome_lives::idleterino::enabled() || handle.failed.get() || !handle.view.is_visible() { return false; }
        let Some(page) = self.lives.upgrade() else { return false };
        let Some(destination) = handle.channel.destination() else { return false };
        let target = chrome_lives::idleterino::Routes::for_view(destination).player;
        let account = handle.scope.account();
        handle.view.uri().as_deref() == Some(target.as_str())
            && page.direct_registered(account, &handle.channel.url, &handle.view)
            && (handle.view.parent().as_ref() == Some(handle.stage.upcast_ref()) || page.direct_focused(account, &handle.view)
                || page.previewing(&handle.view))
            && with_auto_owner(&self.dir, &page, &handle.scope, &handle.channel, || ()).is_some()
    }
    fn close(&mut self, handle: &mut Self::Handle) -> Result<(), ()> {
        #[cfg(test)]
        if self.fail_close.get() { return Err(()); }
        let page = self.lives.upgrade();
        if let (Some(page), Some(owner)) = (&page, handle.scope.twitch())
            && page.twitch_owner(owner.account).as_ref() != Some(owner)
        {
            page.release_revoked_focus(owner.account, &handle.view);
        }
        let focused = <Self as crate::chrome_lives_auto::Player<S>>::focused(self, handle);
        if let Some(page) = &page { page.park_preview(&handle.view); }
        let owned = || std::iter::once(&handle.view).chain(handle.direct_chat.iter()).filter(|_| !focused);
        if owned().any(|v|
            v.parent().as_ref().is_some_and(|parent| parent != handle.stage.upcast_ref::<gtk::Widget>()))
        { return Err(()); }
        if handle.failed.get() {
            self.retry_after.insert((handle.scope.account(), handle.channel.url.clone()),
                Instant::now() + std::time::Duration::from_secs(20));
        }
        if chrome_lives::idleterino::enabled() && let Some(page) = page.as_ref() {
            page.unregister_direct_auto(handle.scope.account(), &handle.channel.url, &handle.view);
        }
        for view in owned() {
            if view.parent().is_some() { handle.stage.remove_overlay(view); }
            view.stop_loading();
            view.load_uri("about:blank");
        }
        if let Some(page) = self.lives.upgrade() {
            page.paint_auto_balance(handle.scope.account(), &handle.channel.url, None);
        }
        #[cfg(test)]
        TEST_RUNTIME_MEDIA.with(|events| events.borrow_mut().push((false, handle.account, handle.url.clone(), handle.view.downgrade())));
        Ok(())
    }
}

#[cfg(feature = "lives-media")]
fn observe_auto_balance<S: PlaybackOwner + 'static>(
    page: &Rc<chrome_lives::LivesPage>,
    dir: &Path,
    scope: &S,
    channel: &crate::chrome_lives_auto::Channel,
    target: &str,
    chat: &webkit6::WebView,
) {
    let Some(session) = chat.network_session() else { return };
    let expected = target.to_owned();
    let pending = Rc::new(Cell::new(false));
    let revision = Rc::new(Cell::new(0u64));
    chat.connect_load_changed({
        let revision = revision.clone();
        move |_, event| if event == webkit6::LoadEvent::Started { revision.set(revision.get().wrapping_add(1)); }
    });
    gtk::glib::timeout_add_seconds_local(5, {
        let (page, chat) = (Rc::downgrade(page), chat.downgrade());
        let (dir, scope, channel) = (dir.to_owned(), scope.clone(), channel.clone());
        move || {
            use gtk::glib::ControlFlow;
            let (Some(page), Some(chat)) = (page.upgrade(), chat.upgrade()) else { return ControlFlow::Break };
            if chat.parent().is_none() { return ControlFlow::Break }
            if chrome_lives::idleterino::enabled() && !page.direct_chat_parked(&chat) { return ControlFlow::Continue; }
            if chat.uri().as_deref() != Some(expected.as_str()) {
                page.paint_auto_balance(scope.account(), &channel.url, None);
                return ControlFlow::Continue;
            }
            if chat.is_loading() || pending.get() { return ControlFlow::Continue; }
            if with_auto_owner(&dir, &page, &scope, &channel, || ()).is_none() { return ControlFlow::Continue; }
            let Some(script) = page.auto_balance_script(scope.account(), &channel.url) else {
                page.paint_auto_balance(scope.account(), &channel.url, None);
                return ControlFlow::Continue;
            };
            #[cfg(test)]
            let script = script.replace(&channel.url, &expected);
            pending.set(true);
            let current = revision.get();
            #[cfg(feature = "dev-logs")]
            let started = Instant::now();
            let pending = pending.clone();
            let revision = revision.clone();
            let (page, owner) = (Rc::downgrade(&page), chat.downgrade());
            let (dir, scope, channel, expected, session) =
                (dir.clone(), scope.clone(), channel.clone(), expected.clone(), session.clone());
            chat.evaluate_javascript(&script, chrome_lives::twitch_balance_world(), None, gtk::gio::Cancellable::NONE, move |result| {
                pending.set(false);
                let (Some(page), Some(chat)) = (page.upgrade(), owner.upgrade()) else { return };
                if revision.get() != current || chat.parent().is_none() || chat.is_loading()
                    || (chrome_lives::idleterino::enabled() && !page.direct_chat_parked(&chat))
                    || chat.network_session().as_ref() != Some(&session) || chat.uri().as_deref() != Some(expected.as_str())
                { return }
                let _ = with_auto_owner(&dir, &page, &scope, &channel, || {
                        let raw = result.ok().filter(|value| value.is_string()).map(|value|value.to_str());
                        if raw.as_deref()==Some("#twitch_signin") {
                            page.forget_twitch_confirmation(scope.account());
                            return;
                        }
                        let points = raw.as_deref().and_then(chrome_lives::parse_chat_balance);
                        #[cfg(feature = "dev-logs")]
                        if points.is_some() && let Some(crate::chrome_lives_auto::Destination::Twitch(slug)) = channel.destination()
                            && !page.current_points_read(scope.account(), slug, started) { return }
                        page.paint_auto_balance(scope.account(), &channel.url, points);
                });
            });
            ControlFlow::Continue
        }
    });
}

#[cfg(feature = "lives-media")]
fn auto_session_confirmation(
    scope: &crate::chrome_lives_auto::Scope,
    platform: crate::chrome_lives_auto::Platform,
    until: Option<Instant>,
    instant: Instant,
    now: u64,
) -> Option<crate::chrome_lives_auto::SessionConfirmation> {
    let remaining = until?.checked_duration_since(instant)?;
    let valid_until = now.checked_add(u64::try_from(remaining.as_millis()).ok()?)?;
    Some(crate::chrome_lives_auto::SessionConfirmation { scope: scope.clone(), platform, valid_until })
}

#[cfg(feature = "lives-media")]
fn auto_kick_admission(_scope: &crate::chrome_lives_auto::Scope) -> Option<Instant> {
    #[cfg(test)]
    if auto_surface_supported() {
        let now = u64::try_from(UNIX_EPOCH.elapsed().ok()?.as_millis()).ok()?;
        if let Some(proof) = fixture_kick_confirmation(_scope, now) {
            return Instant::now().checked_add(Duration::from_millis(proof.valid_until - now));
        }
    }
    // shortcut: the login menu can confirm Kick only once, enable after a read-only check can renew it.
    None
}

#[cfg(feature = "lives-media")]
fn auto_snapshot(dir: &Path, account: u8, catalog: &LiveCatalogAccount, lives: &chrome_lives::LivesPage, now: u64) -> Option<crate::chrome_lives_auto::Snapshot> {
    use crate::chrome_lives_auto::{Channel, Platform, Snapshot};
    let status = load_lives_status(dir, account);
    let current = LiveListScope::current(account, &status)?;
    if catalog.scope.as_ref() != Some(&current) { return None; }
    let (_, result) = catalog.cached.as_ref()?;
    if !result.matches_live_scope(account, &status) { return None; }
    let instant = Instant::now();
    let deadline = |index: usize| now.checked_add(u64::try_from(catalog.fresh_until[index]?.checked_duration_since(instant)?.as_millis()).ok()?);
    let scope = current.playback();
    crate::chrome_restock::with_live_document(dir, &scope, || ())?;
    // A Twitch profile never authorizes a game-owned player.
    let twitch_session = None;
    let channels = [(Platform::Twitch, &result.twitch), (Platform::Kick, &result.kick)].into_iter().flat_map(|(platform, urls)| urls.iter().map(move |url| Channel { platform, url: url.clone() })).collect();
    let manual = lives.auto_manual_url(account).and_then(|url| {
        let platform = if url.starts_with("https://www.twitch.tv/") { Platform::Twitch }
            else if url.starts_with("https://kick.com/") { Platform::Kick }
            else { return None };
        Some(Channel { platform, url })
    });
    let kick_session = auto_session_confirmation(&scope, Platform::Kick, auto_kick_admission(&scope), instant, now);
    Some(Snapshot { preference_enabled: crate::chrome_restock::live_playback_preference(dir, account, &scope.character), current: scope.clone(), catalog_scope: scope, twitch_catalog_valid_until: deadline(0), kick_catalog_valid_until: deadline(1), twitch_session, kick_session, channels, manual })
}

struct LiveCatalogWork {
    ticket: LiveDiscoveryTicket,
    started: Instant,
}

// One request follows the lifetime of one game document.
#[derive(Default)]
struct LiveCatalogAccount {
    scope: Option<LiveListScope>,
    #[cfg(feature = "lives-media")]
    twitch_background: Option<bool>,
    #[cfg(feature = "lives-media")]
    new_twitch_feed: bool,
    work: Option<LiveCatalogWork>,
    pending_cancel: Option<LiveDiscoveryTicket>,
    next_cancel_retry: Option<Instant>,
    deferred_poll: Option<Instant>,
    cached: Option<(Instant, LiveDiscoveryResult)>,
    fresh_until: [Option<Instant>; 2],
    last_observed: [Option<u64>; 2],
    last_known: [Option<(u64, Vec<String>)>; 2],
    display_viewers: std::collections::BTreeMap<String, u32>,
    next_scan: Option<Instant>,
    failures: u8,
}

struct LiveCatalogPresentation {
    result: LiveDiscoveryResult,
    viewers: std::collections::BTreeMap<String, u32>,
    stale: [Option<Vec<String>>; 2],
}

impl LiveCatalogPresentation {
    fn publish(&self, lives: &Rc<chrome_lives::LivesPage>) {
        lives.update_catalog_with_history(&self.result.twitch, &self.result.kick, &self.viewers,
            self.result.status == LiveDiscoveryStatus::Complete,
            self.stale[0].as_deref(), self.stale[1].as_deref());
    }
}

fn live_catalog_can_request(catalogs: &[LiveCatalogAccount]) -> bool {
    !catalogs.iter().any(|catalog| catalog.work.is_some() && catalog.deferred_poll.is_none())
}

#[cfg(test)]
thread_local! {
    static TEST_BEFORE_FOCUSED_TICK: RefCell<Option<Box<dyn FnOnce(&mut LiveCatalogAccount)>>> = RefCell::new(None);
    static TEST_AFTER_FOCUSED_TICK: RefCell<Option<Box<dyn FnOnce(&mut LiveCatalogAccount)>>> = RefCell::new(None);
}

enum LiveCatalogEvent {
    Waiting,
    Requested,
    Failed(&'static str),
    Updated,
}

impl LiveCatalogAccount {
    fn cancel(&mut self, dir: &Path) {
        if let Some(work) = self.work.take() {
            self.pending_cancel = Some(work.ticket);
        }
        self.deferred_poll = None;
        self.finish_cancel(dir);
    }

    fn finish_cancel(&mut self, dir: &Path) -> bool {
        if self.pending_cancel.is_none() { return true; }
        if self.next_cancel_retry.is_some_and(|at| Instant::now() < at) { return false; }
        if crate::chrome_restock::cancel_live_discovery(dir, self.pending_cancel.as_ref().unwrap()).is_ok() {
            self.pending_cancel = None;
            self.next_cancel_retry = None;
            true
        } else {
            self.next_cancel_retry = Some(Instant::now() + Duration::from_secs(2));
            false
        }
    }

    fn sync_scope(&mut self, dir: &Path, scope: Option<LiveListScope>) -> bool {
        if self.scope == scope {
            return false;
        }
        self.cancel(dir);
        let pending_cancel = self.pending_cancel.take();
        *self = Self { scope, pending_cancel, ..Self::default() };
        true
    }

    fn retry(&mut self) {
        self.failures = self.failures.saturating_add(1);
        self.next_scan = Some(Instant::now() + live_catalog_retry_delay(self.failures));
    }

    fn cached_at(&self, now: Instant) -> Option<&LiveDiscoveryResult> {
        self.cached.as_ref()
            .filter(|_| self.fresh_until.iter().flatten().all(|until| *until > now))
            .map(|(_, result)| result)
    }

    fn cached(&self) -> Option<&LiveDiscoveryResult> {
        self.cached_at(Instant::now())
    }

    fn presentation_at(&self, now: Instant) -> Option<LiveCatalogPresentation> {
        Some(LiveCatalogPresentation {
            result: self.cached_at(now)?.clone(),
            viewers: self.display_viewers.clone(),
            stale: std::array::from_fn(|index| self.stale_platform_at(index, now).map(|(_, urls)| urls.to_vec())),
        })
    }

    #[cfg(test)]
    fn presentation(&self) -> Option<LiveCatalogPresentation> {
        self.presentation_at(Instant::now())
    }

    // Presentation only; never a source of current catalog or restore authority.
    fn stale_platform_at(&self, platform: usize, now: Instant) -> Option<(u64, &[String])> {
        if self.fresh_until.get(platform)?.is_some_and(|until| until > now) {
            return None;
        }
        self.last_known.get(platform)?.as_ref().map(|(at, urls)| (*at, urls.as_slice()))
    }

    #[cfg(test)]
    fn stale_platform(&self, platform: usize) -> Option<(u64, &[String])> {
        self.stale_platform_at(platform, Instant::now())
    }

    fn prepare_reentry(&mut self) {
        if self.work.is_none() && self.failures == 0
            && self.cached().is_none_or(|result| result.status != LiveDiscoveryStatus::Complete)
        {
            self.next_scan = None;
        }
    }

    fn expire(&mut self) -> bool {
        self.expire_at(Instant::now())
    }

    fn expire_at(&mut self, now: Instant) -> bool {
        let Some((_, result)) = self.cached.as_mut() else { return false };
        let mut changed = false;
        for (index, (urls, at)) in [(&mut result.twitch, &mut result.platform_captured_at.twitch),
            (&mut result.kick, &mut result.platform_captured_at.kick)].into_iter().enumerate() {
            if self.fresh_until[index].is_some_and(|until| until <= now) {
                for url in urls.iter() { result.viewers.remove(url); }
                urls.clear();
                *at = None;
                self.fresh_until[index] = None;
                changed = true;
            }
        }
        if changed { result.status = LiveDiscoveryStatus::Unknown; }
        changed
    }

    fn merge(&mut self, incoming: LiveDiscoveryResult) -> bool {
        let now_wall = UNIX_EPOCH.elapsed().unwrap_or_default().as_millis().min(u64::MAX as u128) as u64;
        let now = Instant::now();
        let mut aggregate = self.cached.as_ref().map(|(_, result)| result.clone()).unwrap_or_else(|| {
            let mut empty = incoming.clone();
            empty.twitch.clear(); empty.kick.clear(); empty.viewers.clear();
            empty.platform_captured_at = Default::default();
            empty.status = LiveDiscoveryStatus::Unknown;
            empty
        });
        let mut changed = false;
        for (index, (at, new_urls, old_urls, old_at)) in [
            (incoming.platform_captured_at.twitch, &incoming.twitch, &mut aggregate.twitch, &mut aggregate.platform_captured_at.twitch),
            (incoming.platform_captured_at.kick, &incoming.kick, &mut aggregate.kick, &mut aggregate.platform_captured_at.kick),
        ].into_iter().enumerate() {
            let Some(at) = at else { continue };
            // Match live-discovery.js. A panel can supersede just one side of a game feed.
            let lifetime = if incoming.platform_captured_at.feed == Some(at) {
                LIVE_FEED_CACHE_AGE
            } else {
                LIVE_CATALOG_CACHE_AGE
            };
            if at > now_wall || now_wall - at >= lifetime.as_millis() as u64
                || self.last_observed[index].is_some_and(|previous| at <= previous) { continue }
            for url in old_urls.iter() { aggregate.viewers.remove(url); }
            *old_urls = new_urls.clone();
            if let Some((_, previous)) = &self.last_known[index] {
                for url in previous { self.display_viewers.remove(url); }
            }
            self.last_known[index] = Some((at, new_urls.clone()));
            for url in new_urls {
                if let Some(count) = incoming.viewers.get(url) { self.display_viewers.insert(url.clone(), *count); }
                if let Some(count) = incoming.viewers.get(url) { aggregate.viewers.insert(url.clone(), *count); }
            }
            *old_at = Some(at);
            self.last_observed[index] = Some(at);
            #[cfg(feature = "lives-media")]
            if index == 0 && incoming.restored && incoming.status != LiveDiscoveryStatus::Failed {
                self.new_twitch_feed = true;
            }
            self.fresh_until[index] = Some(now + lifetime - Duration::from_millis(now_wall - at));
            changed = true;
        }
        if changed {
            aggregate.id = incoming.id;
            aggregate.expires = incoming.expires;
            aggregate.status = if aggregate.platform_captured_at.twitch.is_some() && aggregate.platform_captured_at.kick.is_some() {
                LiveDiscoveryStatus::Complete
            } else { LiveDiscoveryStatus::Unknown };
            self.cached = Some((now, aggregate));
        }
        changed
    }

    fn should_publish_catalog(&self, show_cached: bool, event: Option<&LiveCatalogEvent>, now: Instant) -> bool {
        show_cached || matches!(event, Some(LiveCatalogEvent::Updated))
            || (self.cached.is_some() && self.fresh_until.iter().flatten().any(|until| *until <= now))
    }

    fn prepare_presentation(&mut self, dir: &Path) -> (bool, Option<LiveCatalogPresentation>) {
        if self.cached.is_none() { return (false, None); }
        if self.scope.is_none() { return (false, None); }
        if self.invalidate_disconnected_scope(dir) {
            return (true, None);
        }
        let now = Instant::now();
        self.expire_at(now);
        (false, self.presentation_at(now))
    }

    fn invalidate_disconnected_scope(&mut self, dir: &Path) -> bool {
        let Some(scope) = self.scope.as_ref() else { return false; };
        let observed = load_lives_status(dir, scope.account);
        LiveListScope::current(scope.account, &observed).as_ref() != Some(scope)
            && self.sync_scope(dir, None)
    }

    #[cfg(test)]
    fn focused_tick_presentation(
        &mut self, dir: &Path, current: &Status, can_request: bool, show_cached: bool,
    ) -> (Option<LiveCatalogEvent>, Option<LiveCatalogPresentation>) {
        TEST_BEFORE_FOCUSED_TICK.with(|hook| {
            if let Some(hook) = hook.borrow_mut().take() { hook(self); }
        });
        let event = self.tick_for_selection(dir, current, can_request, true);
        let presentation = if show_cached || matches!(event, Some(LiveCatalogEvent::Updated)) {
            self.prepare_presentation(dir).1
        } else { None };
        (event, presentation)
    }

    fn tick_for_selection(
        &mut self,
        dir: &Path,
        current: &Status,
        can_request: bool,
        focused: bool,
    ) -> Option<LiveCatalogEvent> {
        let legacy = || self.scope.as_ref().is_some_and(|scope| {
            crate::chrome_restock::live_playback_preference(dir, scope.account, &scope.character)
        });
        #[cfg(feature = "lives-media")]
        let eligible = focused || self.twitch_background.unwrap_or_else(legacy);
        #[cfg(not(feature = "lives-media"))]
        let eligible = focused || legacy();
        self.tick(dir, current, can_request && eligible)
    }

    fn tick(
        &mut self,
        dir: &Path,
        current: &Status,
        can_request: bool,
    ) -> Option<LiveCatalogEvent> {
        if !self.finish_cancel(dir) { return Some(LiveCatalogEvent::Waiting); }
        if self.expire() { return Some(LiveCatalogEvent::Updated); }
        let scope = self.scope.as_ref()?;
        let account = scope.account;

        if self.deferred_poll.is_some_and(|at| Instant::now() < at) {
            return Some(LiveCatalogEvent::Waiting);
        }
        if let Some(work) = self.work.take() {
            let result = crate::chrome_restock::poll_live_discovery(dir, &work.ticket);
            let observed = load_status(dir, account);
            if LiveListScope::current(account, &observed).as_ref() != Some(scope) {
                self.work = Some(work);
                self.sync_scope(dir, None);
                return Some(LiveCatalogEvent::Waiting);
            }
            return match result {
                Ok(Some(result)) => {
                    self.deferred_poll = None;
                    if result.status == LiveDiscoveryStatus::Failed {
                        self.retry();
                        return Some(LiveCatalogEvent::Failed("Não foi possível ler os canais."));
                    }
                    if result.status == LiveDiscoveryStatus::Unknown {
                        self.retry();
                    } else {
                        self.failures = 0;
                        self.next_scan = Some(Instant::now() + LIVE_CATALOG_REFRESH_INTERVAL);
                    }
                    self.merge(result).then_some(LiveCatalogEvent::Updated)
                }
                Ok(None) if work.started.elapsed() < Duration::from_secs(40) => {
                    self.deferred_poll = None;
                    self.work = Some(work);
                    None
                }
                Ok(None) => {
                    self.deferred_poll = None;
                    self.work = Some(work);
                    self.cancel(dir);
                    self.retry();
                    Some(LiveCatalogEvent::Failed("Não foi possível atualizar os canais."))
                }
                Err(_) => {
                    self.deferred_poll = Some(Instant::now() + Duration::from_secs(2));
                    self.work = Some(work);
                    Some(LiveCatalogEvent::Waiting)
                }
            };
        }

        if !can_request || self.next_scan.is_some_and(|at| Instant::now() < at) {
            return None;
        }
        if !live_catalog_discovery_ready(dir, account, current) {
            // The failure delay already elapsed. Recheck readiness on the next toolbar tick.
            return Some(LiveCatalogEvent::Waiting);
        }
        if LiveListScope::current(account, current).as_ref() != Some(scope) {
            return Some(LiveCatalogEvent::Waiting);
        }
        match crate::chrome_restock::request_live_discovery(dir, account, current) {
            Ok(ticket) => {
                self.work = Some(LiveCatalogWork { ticket, started: Instant::now() });
                Some(LiveCatalogEvent::Requested)
            }
            Err(crate::chrome_restock::LiveDiscoveryRequestError::Busy | crate::chrome_restock::LiveDiscoveryRequestError::ScopeChanged) => Some(LiveCatalogEvent::Waiting),
            Err(crate::chrome_restock::LiveDiscoveryRequestError::Failed) => {
                self.retry();
                Some(LiveCatalogEvent::Failed("Não foi possível iniciar a atualização dos canais."))
            }
        }
    }
}

fn tick_catalog_queue(
    dir: &Path, catalogs: &mut [LiveCatalogAccount; 4], statuses: &[Status; 4],
    focused: usize, next_background_slot: &mut usize,
) -> ([bool; 4], Option<LiveCatalogEvent>) {
    let mut changed = [false; 4];
    let mut updated = [false; 4];
    let mut event = None;
    let mut can_request = live_catalog_can_request(catalogs);
    let slots = catalogs.len();
    let start = *next_background_slot;
    let background = (0..slots).map(move |offset| (start + offset) % slots);
    for index in std::iter::once(focused).chain(background.filter(|index| *index != focused)) {
        let had_scope = catalogs[index].scope.is_some();
        let update = catalogs[index].tick_for_selection(dir, &statuses[index], can_request, index == focused);
        if matches!(update, Some(LiveCatalogEvent::Requested)) {
            can_request = false;
            if index != focused { *next_background_slot = (index + 1) % slots; }
        }
        #[cfg(test)]
        if index == focused {
            TEST_AFTER_FOCUSED_TICK.with(|hook| {
                if let Some(hook) = hook.borrow_mut().take() { hook(&mut catalogs[index]); }
            });
        }
        changed[index] = had_scope && catalogs[index].scope.is_none();
        updated[index] = matches!(update, Some(LiveCatalogEvent::Updated));
        if index == focused { event = update; }
    }
    // A result can outlive its host while another account is being processed.
    for (index, catalog) in catalogs.iter_mut().enumerate() {
        if updated[index] && catalog.invalidate_disconnected_scope(dir) {
            changed[index] = true;
            if index == focused {
                event = Some(LiveCatalogEvent::Waiting);
            }
        }
    }
    (changed, event)
}

fn live_catalog_retry_delay(failures: u8) -> Duration {
    Duration::from_secs([5, 15, 30, 60][usize::from(failures.saturating_sub(1).min(3))])
}

const LIVE_CATALOG_REFRESH_INTERVAL: Duration = Duration::from_secs(30);
const LIVE_CATALOG_CACHE_AGE: Duration = Duration::from_secs(120);
const LIVE_FEED_CACHE_AGE: Duration = Duration::from_secs(180);

fn lives_profile_path(dir: &Path, account: u8) -> PathBuf {
    dir.with_file_name("chrome-lives")
        .join(format!("conta-{account}"))
}

fn lives_command(profile: &Path, url: &str, host: &HostDisplay) -> Command {
    let mut profile_arg = OsString::from("--user-data-dir=");
    profile_arg.push(profile);
    let mut command = Command::new(crate::CHROME);
    command
        .arg(profile_arg)
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--new-window",
            "--ozone-platform=wayland",
        ])
        .arg(url)
        .env("WAYLAND_DISPLAY", &host.wayland_display)
        .env("XDG_RUNTIME_DIR", &host.runtime_dir)
        .env_remove("SWAYSOCK")
        .env_remove("WAYLAND_SOCKET")
        .env_remove("DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

#[derive(Debug, PartialEq, Eq)]
enum LivesOpenError {
    NoHostDisplay,
    Profile(io::ErrorKind),
    Browser(io::ErrorKind),
    BrowserExit(Option<i32>),
}

impl LivesOpenError {
    fn diagnostic(&self) -> (&'static str, String) {
        match self {
            Self::NoHostDisplay => (
                "barra.lives.display",
                "Display externo Wayland indisponível.".into(),
            ),
            Self::Profile(kind) => (
                "barra.lives.profile",
                format!("Falha ao preparar perfil isolado: {kind:?}."),
            ),
            Self::Browser(kind) => (
                "barra.lives.browser",
                format!("Falha ao iniciar navegador: {kind:?}."),
            ),
            Self::BrowserExit(code) => (
                "barra.lives.browser",
                format!("Navegador encerrou durante a abertura: código {code:?}."),
            ),
        }
    }
}

fn open_live_channels(
    dir: &Path,
    account: u8,
    host: Option<&HostDisplay>,
    url: &str,
) -> Result<Receiver<Result<(), LivesOpenError>>, LivesOpenError> {
    let host = host.ok_or(LivesOpenError::NoHostDisplay)?;
    if !host.is_available() {
        return Err(LivesOpenError::NoHostDisplay);
    }
    let root = dir.with_file_name("chrome-lives");
    crate::private_dir(&root).map_err(|error| LivesOpenError::Profile(error.kind()))?;
    let profile = lives_profile_path(dir, account);
    crate::private_dir(&profile).map_err(|error| LivesOpenError::Profile(error.kind()))?;
    let mut child = lives_command(&profile, url, host)
        .spawn()
        .map_err(|error| LivesOpenError::Browser(error.kind()))?;
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let result = if status.success() {
                        Ok(())
                    } else {
                        Err(LivesOpenError::BrowserExit(status.code()))
                    };
                    let _ = send.send(result);
                    return;
                }
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
                Ok(None) => {
                    let _ = send.send(Ok(()));
                    let _ = child.wait();
                    return;
                }
                Err(error) => {
                    let _ = send.send(Err(LivesOpenError::Browser(error.kind())));
                    let _ = child.wait();
                    return;
                }
            }
        }
    });
    Ok(receive)
}

fn show_live_error(dir: &Path, account: u8, toast: &chrome_pages::ErrorToast, error: LivesOpenError) {
    let (code, diagnostic) = error.diagnostic();
    crate::chrome_activity::emit(dir, Some(account), "erro", code, &diagnostic);
    toast.show(
        "Não foi possível abrir o canal.",
        "Confira o navegador e tente novamente.",
    );
}

fn toolbar_space([width, height]: [i32; 2]) -> i32 {
    if width <= 0 || height <= 0 {
        return 0;
    }
    (i64::from(height) * i64::from(TOOLBAR_SPACING) / i64::from(width)).min(i64::from(height) / 5)
        as i32
}

pub fn run(dir: &Path, mapped: Option<PathBuf>) -> Result<(), String> {
    gtk::glib::set_application_name("PokéHUB");
    let app = gtk::Application::new(
        Some("io.pokeafk.hub.toolbar"),
        gtk::gio::ApplicationFlags::NON_UNIQUE,
    );
    let dir = dir.to_path_buf();
    app.connect_window_added(|_, window| {
        // GTK has no CSS cursor property. Include controls added after the window opens.
        let motion = gtk::EventControllerMotion::new();
        motion.set_propagation_phase(gtk::PropagationPhase::Capture);
        motion.connect_motion(|motion, x, y| {
            let Some(root) = motion.widget() else { return };
            let mut hit = root.pick(x, y, gtk::PickFlags::DEFAULT);
            while let Some(widget) = hit {
                if widget.is::<gtk::Button>() || widget.is::<gtk::MenuButton>()
                    || widget.is::<gtk::CheckButton>() || widget.is::<gtk::Switch>()
                    || widget.is::<gtk::DropDown>()
                {
                    if widget.is_sensitive() && widget.cursor().is_none() {
                        widget.set_cursor_from_name(Some("pointer"));
                    }
                    break;
                }
                hit = widget.parent();
            }
        });
        window.add_controller(motion);
    });
    app.connect_activate(move |app| build(app, &dir, mapped.as_deref()));
    let exit_code = app.run_with_args::<&str>(&[]);
    if exit_code == gtk::glib::ExitCode::SUCCESS {
        Ok(())
    } else {
        Err(format!(
            "A interface GTK encerrou com código {}.",
            exit_code.get()
        ))
    }
}

fn toolbar_glyph(size: i32, draw: impl Fn(&cairo::Context) + 'static) -> gtk::DrawingArea {
    let icon = gtk::DrawingArea::builder()
        .content_width(size)
        .content_height(size)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    icon.set_draw_func(move |icon, cr, width, height| {
        let color = icon.color();
        cr.set_source_rgb(
            color.red().into(),
            color.green().into(),
            color.blue().into(),
        );
        cr.translate(
            f64::from(width - size) / 2.0,
            f64::from(height - size) / 2.0,
        );
        cr.set_line_width(1.25);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_join(cairo::LineJoin::Round);
        draw(cr);
        let _ = cr.stroke();
    });
    icon
}

fn toolbar_polygon(cr: &cairo::Context, points: &[(f64, f64)]) {
    if let Some((&(x, y), rest)) = points.split_first() {
        cr.move_to(x, y);
        for &(x, y) in rest {
            cr.line_to(x, y);
        }
        cr.close_path();
    }
}

struct ScheduleReadout {
    row: gtk::Box,
    time: gtk::Label,
    schedule: Cell<(bool, Option<u64>)>,
}

impl ScheduleReadout {
    fn new(is_sale: bool) -> Self {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        row.set_valign(gtk::Align::Center);
        row.set_visible(false);
        let icon = toolbar_glyph(33, move |cr| {
            let (face, edge, rail) = if is_sale {
                ([59, 42, 55], [173, 145, 189], [200, 163, 255])
            } else {
                ([48, 56, 43], [145, 163, 125], [186, 204, 151])
            };
            let color = |[r, g, b]: [u8; 3]| {
                cr.set_source_rgb(
                    f64::from(r) / 255.0,
                    f64::from(g) / 255.0,
                    f64::from(b) / 255.0,
                );
            };

            let _ = cr.save();
            color(face);
            toolbar_polygon(
                cr,
                &[
                    (0.0, 0.0),
                    (29.0, 0.0),
                    (33.0, 4.0),
                    (33.0, 29.0),
                    (29.0, 33.0),
                    (0.0, 33.0),
                ],
            );
            let _ = cr.fill();
            color(rail);
            for (y, height) in [(0.0, 12.0), (14.0, 5.0), (21.0, 12.0)] {
                cr.rectangle(0.0, y, 4.0, height);
            }
            let _ = cr.fill();
            color(edge);
            cr.set_line_width(1.0);
            cr.set_line_cap(cairo::LineCap::Butt);
            cr.set_line_join(cairo::LineJoin::Miter);
            cr.move_to(7.0, 0.5);
            for (x, y) in [
                (29.0, 0.5),
                (32.5, 4.0),
                (32.5, 29.0),
                (29.0, 32.5),
                (7.0, 32.5),
            ] {
                cr.line_to(x, y);
            }
            let _ = cr.stroke();
            let _ = cr.restore();

            cr.translate(5.5, 5.5);
            cr.scale(1.1, 1.1);
            if is_sale {
                toolbar_polygon(
                    cr,
                    &[
                        (2.0, 15.0),
                        (6.0, 15.0),
                        (6.0, 11.0),
                        (9.0, 11.0),
                        (9.0, 7.0),
                        (15.0, 7.0),
                        (15.0, 4.0),
                        (19.0, 9.0),
                        (15.0, 14.0),
                        (15.0, 11.0),
                        (12.0, 11.0),
                        (12.0, 15.0),
                        (9.0, 15.0),
                        (9.0, 18.0),
                        (2.0, 18.0),
                    ],
                );
                cr.rectangle(2.0, 3.0, 4.0, 5.0);
            } else {
                toolbar_polygon(
                    cr,
                    &[
                        (2.0, 3.0),
                        (9.0, 3.0),
                        (9.0, 6.0),
                        (12.0, 6.0),
                        (12.0, 10.0),
                        (15.0, 10.0),
                        (15.0, 8.0),
                        (19.0, 13.0),
                        (15.0, 18.0),
                        (15.0, 15.0),
                        (9.0, 15.0),
                        (9.0, 11.0),
                        (6.0, 11.0),
                        (6.0, 6.0),
                        (2.0, 6.0),
                    ],
                );
                cr.rectangle(2.0, 13.0, 4.0, 5.0);
            }
            let _ = cr.fill();
        });
        icon.add_css_class("hub-schedule-icon");
        if is_sale {
            icon.add_css_class("sale");
        }
        row.append(&icon);
        let readout = gtk::Box::new(gtk::Orientation::Vertical, 0);
        readout.set_valign(gtk::Align::Center);
        let title = gtk::Label::new(Some(if is_sale { "Venda" } else { "Compra" }));
        title.add_css_class("hub-schedule-label");
        title.set_xalign(0.0);
        readout.append(&title);
        let time = gtk::Label::new(None);
        time.add_css_class("hub-schedule-time");
        time.set_xalign(0.0);
        readout.append(&time);
        row.append(&readout);
        Self {
            row,
            time,
            schedule: Cell::new((false, None)),
        }
    }

    fn update(&self, enabled: bool, paused: bool, due: Option<u64>) {
        self.schedule.set((paused, due));
        self.row.set_visible(enabled);
    }

    fn tick(&self, now: u64) {
        if !self.row.is_visible() {
            return;
        }
        let (paused, due) = self.schedule.get();
        self.time.set_text(&schedule_time(paused, due, now));
        if paused || due.is_none_or(|due| due <= now) {
            self.time.add_css_class("waiting");
        } else {
            self.time.remove_css_class("waiting");
        }
    }
}

fn schedule_time(paused: bool, due: Option<u64>, now: u64) -> String {
    if paused {
        return "Pausada".into();
    }
    match due.map(|due| due.saturating_sub(now)) {
        None => "Sem horário".into(),
        Some(0) => "Agora".into(),
        Some(seconds) => format!(
            "{:02}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        ),
    }
}

struct Toolbar {
    dir: PathBuf,
    account: Rc<Cell<u8>>,
    agenda: gtk::Box,
    purchase: ScheduleReadout,
    sale: ScheduleReadout,
    error: chrome_pages::ErrorToast,
}

impl Toolbar {
    fn refresh_schedules(&self, status: &Status) {
        let (purchase, sale) = if status.connected {
            match load_control(&self.dir, self.account.get(), status) {
                Ok(control) => (control.enabled, control.runs_sales()),
                Err(_) => (status.purchase_next.is_some(), status.sale_next.is_some()),
            }
        } else {
            (false, false)
        };
        self.purchase
            .update(purchase, status.paused, status.purchase_next);
        self.sale.update(sale, status.paused, status.sale_next);
        self.agenda.set_visible(purchase || sale);
        self.tick_schedules();
    }

    fn tick_schedules(&self) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.purchase.tick(now);
        self.sale.tick(now);
    }
}

struct AccountLabels {
    widget: gtk::Box,
    avatar: gtk::Stack,
    portrait: gtk::Picture,
    avatar_data: RefCell<Option<String>>,
    name: gtk::Label,
    subtitle: gtk::Label,
    slot: Option<gtk::Label>,
}

impl AccountLabels {
    fn new(show_slot: bool) -> Self {
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let frame = gtk::Overlay::new();
        frame.add_css_class("profile-avatar-frame");
        frame.set_halign(gtk::Align::Start);
        frame.set_valign(gtk::Align::Center);
        let square = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        square.set_size_request(32, 32);
        frame.set_child(Some(&square));
        let avatar = gtk::Stack::new();
        avatar.add_css_class("profile-avatar");
        avatar.set_overflow(gtk::Overflow::Hidden);
        let fallback = gtk::Image::from_icon_name("avatar-default-symbolic");
        fallback.set_pixel_size(14);
        avatar.add_named(&fallback, Some("fallback"));
        let portrait = gtk::Picture::new();
        portrait.set_content_fit(gtk::ContentFit::Contain);
        avatar.add_named(&portrait, Some("portrait"));
        frame.add_overlay(&avatar);
        widget.append(&frame);
        let identity = gtk::Box::new(gtk::Orientation::Vertical, 0);
        identity.add_css_class("profile-identity");
        identity.set_valign(gtk::Align::Center);
        identity.set_hexpand(true);
        let name = gtk::Label::new(None);
        let subtitle = gtk::Label::new(None);
        subtitle.add_css_class("caption");
        subtitle.add_css_class("dim-label");
        subtitle.add_css_class("profile-subtitle");
        subtitle.set_max_width_chars(24);
        for label in [&name, &subtitle] {
            label.set_xalign(0.0);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            identity.append(label);
        }
        widget.append(&identity);

        let slot = show_slot.then(|| {
            let slot = gtk::Label::new(None);
            slot.add_css_class("profile-slot");
            widget.append(&slot);
            slot
        });
        Self {
            widget,
            avatar,
            portrait,
            avatar_data: RefCell::new(None),
            name,
            subtitle,
            slot,
        }
    }

    fn update(&self, account: u8, status: &Status) {
        let character = status.character.as_deref();
        let email = status.email.as_deref();
        let portrait = status.avatar.as_deref().filter(|_| character.is_some());
        if self.avatar_data.borrow().as_deref() != portrait {
            let texture = portrait
                .filter(|value| valid_avatar(value))
                .and_then(|value| {
                    let data = gtk::glib::base64_decode(value);
                    gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from(&data[..])).ok()
                });
            self.portrait.set_paintable(texture.as_ref());
            self.avatar.set_visible_child_name(if texture.is_some() {
                "portrait"
            } else {
                "fallback"
            });
            self.avatar_data.replace(portrait.map(str::to_owned));
        }
        let slot_name = format!("Conta {account}");
        let player_name = character.or(email);
        let fallback_name = if self.slot.is_some() { "" } else { &slot_name };
        let name = player_name.unwrap_or(fallback_name);
        let email = email.filter(|email| *email != name);
        let level = status.level.map(|level| format!("Nv. {level}"));
        let subtitle = level.as_deref().or(email).unwrap_or_default();
        let slot_text = if player_name.is_some() {
            account.to_string()
        } else {
            slot_name.clone()
        };
        if self
            .slot
            .as_ref()
            .is_none_or(|label| label.text() == slot_text)
            && self.name.text() == name
            && self.subtitle.text() == subtitle
        {
            return;
        }
        if let Some(label) = &self.slot {
            label.set_label(&slot_text);
            if player_name.is_some() {
                label.add_css_class("numbered");
            } else {
                label.remove_css_class("numbered");
            }
        }
        self.name.set_visible(!name.is_empty());
        self.name.set_label(name);
        if let Some(level) = status.level {
            self.subtitle.set_markup(&format!("<b>Nv.</b> {level}"));
        } else {
            self.subtitle.set_label(subtitle);
        }
        self.subtitle.set_visible(!subtitle.is_empty());
        let mut tooltip = slot_name;
        if let Some(name) = player_name {
            tooltip.push('\n');
            tooltip.push_str(name);
        }
        if let Some(level) = &level {
            tooltip.push('\n');
            tooltip.push_str(level);
        }
        if let Some(email) = email {
            tooltip.push('\n');
            tooltip.push_str(email);
        }
        self.widget.set_tooltip_text(Some(&tooltip));
    }
}

struct AccountPicker {
    list: gtk::ListBox,
    button: gtk::MenuButton,
    current: AccountLabels,
    options: Vec<AccountLabels>,
    open: Rc<Cell<bool>>,
}

impl AccountPicker {
    fn new(toolbar: &Rc<Toolbar>, select_account: Rc<dyn Fn(u8)>) -> Rc<Self> {
        let current = AccountLabels::new(true);
        let button = gtk::MenuButton::new();
        button.set_cursor_from_name(Some("pointer"));
        button.add_css_class("visor-select");
        button.set_valign(gtk::Align::Center);
        button.set_direction(gtk::ArrowType::Down);
        button.set_child(Some(&current.widget));
        button.update_property(&[gtk::accessible::Property::Label("Selecionar perfil")]);

        let list = gtk::ListBox::new();
        list.set_cursor_from_name(Some("pointer"));
        list.set_selection_mode(gtk::SelectionMode::Single);
        let menu_width = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
        menu_width.add_widget(&button);
        menu_width.add_widget(&list);
        let options: Vec<_> = (1..=4)
            .map(|_| {
                let option = AccountLabels::new(false);
                let marker = gtk::DrawingArea::new();
                marker.add_css_class("profile-selection");
                marker.set_content_width(7);
                marker.set_content_height(7);
                marker.set_valign(gtk::Align::Center);
                marker.set_margin_end(6);
                marker.set_can_target(false);
                marker.set_draw_func(|widget, context, _, _| {
                    let color = widget.color();
                    context.set_source_rgb(
                        color.red().into(),
                        color.green().into(),
                        color.blue().into(),
                    );
                    context.move_to(2.0, 0.0);
                    for (x, y) in [(7.0, 0.0), (7.0, 5.0), (5.0, 7.0), (0.0, 7.0), (0.0, 2.0)] {
                        context.line_to(x, y);
                    }
                    context.close_path();
                    let _ = context.fill();
                });
                option.widget.append(&marker);
                list.append(&option.widget);
                option
            })
            .collect();
        list.select_row(list.row_at_index(0).as_ref());

        let popover = gtk::Popover::new();
        popover.set_cursor_from_name(Some("pointer"));
        popover.set_position(gtk::PositionType::Bottom);
        popover.set_halign(gtk::Align::Start);
        popover.set_offset(0, 6);
        popover.set_has_arrow(false);
        let viewport = gtk::ScrolledWindow::new();
        viewport.set_policy(gtk::PolicyType::External, gtk::PolicyType::Never);
        viewport.set_child(Some(&list));
        button.set_create_popup_func({
            let viewport = viewport.clone();
            let list = list.clone();
            let toolbar = toolbar.clone();
            move |button| {
                viewport.set_min_content_width(button.width());
                list.select_row(
                    list.row_at_index(i32::from(toolbar.account.get() - 1))
                        .as_ref(),
                );
            }
        });
        let revealer = gtk::Revealer::new();
        revealer.set_transition_type(gtk::RevealerTransitionType::Crossfade);
        revealer.set_transition_duration(120);
        revealer.set_child(Some(&viewport));
        popover.set_child(Some(&revealer));
        popover.connect_map({
            let revealer = revealer.clone();
            move |_| revealer.set_reveal_child(true)
        });
        let picker_open = Rc::new(Cell::new(false));
        popover.connect_map({
            let picker_open = picker_open.clone();
            move |_| picker_open.set(true)
        });
        popover.connect_closed({
            let revealer = revealer.clone();
            let picker_open = picker_open.clone();
            move |_| {
                picker_open.set(false);
                revealer.set_reveal_child(false);
            }
        });
        let popup = popover.downgrade();
        revealer.connect_child_revealed_notify(move |revealer| {
            if !revealer.reveals_child()
                && let Some(popover) = popup.upgrade()
            {
                popover.popdown();
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed({
            let revealer = revealer.clone();
            move |_, key, _, _| {
                if key != gtk::gdk::Key::Escape {
                    return gtk::glib::Propagation::Proceed;
                }
                revealer.set_reveal_child(false);
                gtk::glib::Propagation::Stop
            }
        });
        popover.add_controller(keys);
        button.set_popover(Some(&popover));
        let picker = Rc::new(Self {
            list: list.clone(),
            button,
            current,
            options,
            open: picker_open,
        });
        picker.refresh(toolbar);
        let picker_ref = Rc::downgrade(&picker);
        let toolbar = toolbar.clone();
        let revealer = revealer.downgrade();
        list.connect_row_activated(move |_, row| {
            if let Some(revealer) = revealer.upgrade()
                && revealer.reveals_child()
                && let Some(picker) = picker_ref.upgrade()
            {
                select_account(row.index() as u8 + 1);
                picker.refresh(&toolbar);
                revealer.set_reveal_child(false);
            }
        });
        picker
    }

    fn is_open(&self) -> bool {
        self.open.get()
    }

    fn refresh(&self, toolbar: &Toolbar) {
        for (index, option) in self.options.iter().enumerate() {
            let account = index as u8 + 1;
            let status = load_status(&toolbar.dir, account);
            option.update(account, &status);
            if account == toolbar.account.get() {
                self.current.update(account, &status);
                toolbar.refresh_schedules(&status);
            }
        }
    }
}

fn brand_pixbuf(
    bytes: &gtk::glib::Bytes,
    (width, height): (i32, i32),
) -> Result<gtk::gdk_pixbuf::Pixbuf, gtk::glib::Error> {
    let input = gtk::gio::MemoryInputStream::from_bytes(bytes);
    gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        &input,
        width,
        height,
        false,
        gtk::gio::Cancellable::NONE,
    )
}

fn brand_image(svg: &'static [u8]) -> gtk::Widget {
    let bytes = gtk::glib::Bytes::from_static(svg);
    let pixbuf = match brand_pixbuf(&bytes, (-1, -1)) {
        Ok(pixbuf) => pixbuf,
        Err(error) => {
            eprintln!("Marca do PokéHUB: {error}");
            return gtk::Label::new(Some("PokéHUB")).upcast();
        }
    };
    let (width, height) = (pixbuf.width(), pixbuf.height());
    let image = gtk::DrawingArea::builder()
        .content_width(width)
        .content_height(height)
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Center)
        .accessible_role(gtk::AccessibleRole::Img)
        .build();
    image.update_property(&[gtk::accessible::Property::Label("PokéHUB")]);

    let raster = RefCell::new(((width, height), pixbuf));
    image.set_draw_func(move |widget, context, _, _| {
        let scale = widget
            .native()
            .and_then(|native| native.surface())
            .map_or_else(
                || f64::from(widget.scale_factor()),
                |surface| {
                    // GTK 4.10 exposes the integer factor. GTK 4.12 also exposes the exact scale.
                    if surface.find_property("scale").is_some() {
                        surface.property::<f64>("scale")
                    } else {
                        f64::from(surface.scale_factor())
                    }
                },
            );
        let pixels = (
            (f64::from(width) * scale).ceil() as i32,
            (f64::from(height) * scale).ceil() as i32,
        );
        let (size, pixbuf) = &mut *raster.borrow_mut();
        if *size != pixels {
            match brand_pixbuf(&bytes, pixels) {
                Ok(rendered) => *pixbuf = rendered,
                Err(error) => eprintln!("Escala da marca do PokéHUB: {error}"),
            }
            *size = pixels;
        }
        context.scale(
            f64::from(width) / f64::from(pixbuf.width()),
            f64::from(height) / f64::from(pixbuf.height()),
        );
        context.set_source_pixbuf(pixbuf, 0.0, 0.0);
        if let Err(error) = context.paint() {
            eprintln!("Desenho da marca do PokéHUB: {error}");
        }
    });
    image.connect_realize(|image| {
        if let Some(surface) = image.native().and_then(|native| native.surface()) {
            let property = if surface.find_property("scale").is_some() {
                "scale"
            } else {
                "scale-factor"
            };
            let image = image.downgrade();
            surface.connect_notify_local(Some(property), move |_, _| {
                if let Some(image) = image.upgrade() {
                    image.queue_draw();
                }
            });
        }
    });
    image.upcast()
}

fn fit_toolbar(
    layout: &gtk::Box,
    bar: &gtk::CenterBox,
    row: &gtk::Box,
    brand: &gtk::Stack,
    agenda: &gtk::Box,
    feedback: &gtk::Box,
    monitor: &gtk::gdk::Monitor,
) {
    let viewport = monitor.geometry();
    let stacked = viewport.width() <= 1180;
    let narrow = viewport.width() <= 690;
    for (class, active) in [
        ("hub-chrome-stacked", stacked),
        ("hub-chrome-narrow", narrow),
    ] {
        if active {
            layout.add_css_class(class);
        } else {
            layout.remove_css_class(class);
        }
    }
    if stacked && bar.center_widget().is_some() {
        bar.set_center_widget(None::<&gtk::Widget>);
        layout.insert_child_after(row, Some(bar));
    } else if !stacked && row.parent().as_ref() == Some(layout.upcast_ref()) {
        layout.remove(row);
        bar.set_center_widget(Some(row));
    }
    if narrow && agenda.parent().as_ref() == Some(feedback.upcast_ref()) {
        feedback.remove(agenda);
        layout.append(agenda);
    } else if !narrow && agenda.parent().as_ref() == Some(layout.upcast_ref()) {
        layout.remove(agenda);
        feedback.insert_child_after(agenda, Some(brand));
    }
    row.set_height_request(if stacked { 35 } else { -1 });
    feedback.set_margin_end(if stacked { 0 } else { 14 });
    bar.set_height_request(if narrow {
        49
    } else if stacked {
        60
    } else {
        44 + toolbar_space([viewport.width(), viewport.height()])
    });
    brand.set_visible_child_name("assinatura");
    if bar.measure(gtk::Orientation::Horizontal, -1).0 + 16 > viewport.width() {
        brand.set_visible_child_name("orbita");
    }
}

fn grid_texture() -> Result<cairo::SurfacePattern, cairo::Error> {
    let tile = cairo::ImageSurface::create(cairo::Format::Rgb24, 64, 64)?;
    let ctx = cairo::Context::new(&tile)?;
    ctx.set_source_rgb(34.0 / 255.0, 36.0 / 255.0, 40.0 / 255.0);
    ctx.paint()?;
    ctx.set_line_width(1.0);
    ctx.set_source_rgba(0.73, 0.84, 0.37, 0.27);
    for (x, y) in [(2.5, 18.5), (18.5, 49.5), (34.5, 3.5), (50.5, 33.5)] {
        ctx.rectangle(x, y, 4.0, 4.0);
    }
    ctx.stroke()?;
    ctx.set_source_rgba(0.73, 0.84, 0.37, 0.4);
    for (x, y) in [(4.5, 36.5), (20.5, 7.5), (36.5, 52.5), (52.5, 21.5)] {
        ctx.move_to(x - 2.0, y - 2.0);
        ctx.line_to(x + 2.0, y + 2.0);
        ctx.move_to(x - 2.0, y + 2.0);
        ctx.line_to(x + 2.0, y - 2.0);
    }
    ctx.stroke()?;
    ctx.set_source_rgba(0.73, 0.84, 0.37, 0.22);
    for (x, y) in [(7.0, 8.0), (21.0, 32.0), (35.0, 26.0), (53.0, 56.0)] {
        ctx.rectangle(x, y, 1.0, 1.0);
        ctx.rectangle(x + 3.0, y + 3.0, 1.0, 1.0);
    }
    ctx.fill()?;
    let pattern = cairo::SurfacePattern::create(&tile);
    pattern.set_extend(cairo::Extend::Repeat);
    Ok(pattern)
}

fn show_grid_background(app: &gtk::Application) -> Option<(gtk::Box, gtk::Overlay, Option<gtk::Fixed>)> {
    let pattern = match grid_texture() {
        Ok(pattern) => pattern,
        Err(error) => {
            eprintln!("Textura da grade do Hub: {error}");
            return None;
        }
    };
    let canvas = gtk::DrawingArea::new();
    canvas.set_can_target(false);
    canvas.set_draw_func(move |_, ctx, _, _| {
        if let Err(error) = ctx.set_source(&pattern).and_then(|()| ctx.paint()) {
            eprintln!("Fundo da grade do Hub: {error}");
        }
    });

    let window = gtk::ApplicationWindow::new(app);
    window.set_decorated(false);
    #[cfg(feature = "lives-media")]
    let stage = {
        let overlay = gtk::Overlay::new();
        let stage = gtk::Box::new(gtk::Orientation::Vertical, 0);
        stage.set_size_request(480, 270);
        stage.set_halign(gtk::Align::Start);
        stage.set_valign(gtk::Align::Start);
        stage.set_can_target(false);
        overlay.set_child(Some(&stage));
        let channel_stage = if cfg!(feature = "dev-logs") {
            let stage = gtk::Fixed::new();
            stage.set_can_target(false);
            overlay.add_overlay(&stage);
            overlay.set_measure_overlay(&stage, false);
            Some(stage)
        } else {
            None
        };
        let auto_stage = gtk::Overlay::new();
        auto_stage.set_hexpand(true);
        auto_stage.set_vexpand(true);
        auto_stage.set_can_target(false);
        auto_stage.set_can_focus(false);
        auto_stage.set_child(Some(&gtk::Box::new(gtk::Orientation::Vertical, 0)));
        overlay.add_overlay(&auto_stage);
        overlay.set_measure_overlay(&auto_stage, false);
        canvas.set_hexpand(true);
        canvas.set_vexpand(true);
        overlay.add_overlay(&canvas);
        window.set_child(Some(&overlay));
        (stage, auto_stage, channel_stage)
    };
    #[cfg(not(feature = "lives-media"))]
    window.set_child(Some(&canvas));
    window.init_layer_shell();
    window.set_namespace(Some("pokeafk-hub-grid"));
    window.set_layer(Layer::Background);
    window.set_keyboard_mode(KeyboardMode::None);
    window.set_exclusive_zone(-1);
    for edge in [Edge::Top, Edge::Right, Edge::Bottom, Edge::Left] {
        window.set_anchor(edge, true);
    }
    window.present();
    #[cfg(feature = "lives-media")]
    { Some(stage) }
    #[cfg(not(feature = "lives-media"))]
    { None }
}

fn page_surface(
    app: &gtk::Application,
    name: &str,
    left: bool,
    layer: Layer,
) -> gtk::ApplicationWindow {
    let window = gtk::ApplicationWindow::new(app);
    window.set_decorated(false);
    window.init_layer_shell();
    window.set_namespace(Some(name));
    window.set_layer(layer);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Bottom, true);
    window.set_anchor(Edge::Left, left);
    window.set_anchor(Edge::Right, true);
    window.set_keyboard_mode(KeyboardMode::OnDemand);
    window.set_exclusive_zone(0);
    window
}

#[cfg(feature = "lives-media")]
fn lives_login_surface(app: &gtk::Application, page: &gtk::ApplicationWindow) -> gtk::ApplicationWindow {
    let window = gtk::ApplicationWindow::new(app);
    window.set_decorated(false);
    window.set_default_size(1, -1);
    window.init_layer_shell();
    window.set_namespace(Some("pokeafk-hub-lives-login"));
    window.set_layer(Layer::Overlay);
    for edge in [Edge::Top, Edge::Bottom, Edge::Right] {
        window.set_anchor(edge, true);
    }
    window.set_keyboard_mode(KeyboardMode::OnDemand);
    window.set_exclusive_zone(0);
    let login = window.downgrade();
    page.connect_realize(move |page| {
        let Some(surface) = page.surface() else { return };
        let login = login.clone();
        let watched = Rc::new(RefCell::new(Vec::<gtk::gdk::Monitor>::new()));
        surface.connect_enter_monitor(move |surface, monitor| {
            let login = login.clone();
            let surface = surface.downgrade();
            let resize = move |monitor: &gtk::gdk::Monitor| {
                if let (Some(login), Some(surface)) = (login.upgrade(), surface.upgrade()) {
                    if surface.display().monitor_at_surface(&surface).as_ref() != Some(monitor) { return; }
                    let width = (monitor.geometry().width() - 32).clamp(1, 540);
                    if login.default_size().0 != width { login.set_default_size(width, -1); }
                }
            };
            if !watched.borrow().contains(monitor) {
                watched.borrow_mut().push(monitor.clone());
                monitor.connect_geometry_notify(resize.clone());
            }
            resize(monitor);
        });
    });
    window
}

struct PageInput {
    windows: Vec<gtk::ApplicationWindow>,
    pointer: File,
    overlay: File,
    #[cfg(feature = "dev-logs")]
    pages: gtk::Stack,
    #[cfg(feature = "dev-logs")]
    last_overlay: Cell<Option<u8>>,
    held: Cell<bool>,
    pending_frames: Cell<Option<(u8, Instant)>>,
    suspended: Cell<u8>,
}

#[cfg(feature = "dev-logs")]
struct DevLog {
    window: gtk::ApplicationWindow,
    button: gtk::ToggleButton,
    panel: Rc<ActivityPanel>,
    revision: Rc<Cell<Option<(u64, SystemTime)>>>,
}

#[cfg(feature = "dev-logs")]
impl DevLog {
    fn new(app: &gtk::Application, dir: &Path) -> Self {
        let window = page_surface(app, "pokeafk-hub-log", false, Layer::Overlay);
        window.add_css_class("hub-log-panel");
        let close = gtk::Button::from_icon_name("window-close-symbolic");
        close.add_css_class("hub-log-button");
        close.set_tooltip_text(Some("Fechar log"));
        let panel = ActivityPanel::new(&close, dir);
        window.set_child(Some(&panel.root));

        let button = gtk::ToggleButton::new();
        button.add_css_class("hub-dev-tool");
        button.set_cursor_from_name(Some("pointer"));
        button.set_tooltip_text(Some("Abrir log de atividade"));
        button.update_property(&[gtk::accessible::Property::Label("Abrir log de atividade")]);
        button.set_valign(gtk::Align::Center);
        button.set_child(Some(&toolbar_glyph(16, |cr| {
            cr.rectangle(2.0, 3.0, 12.0, 10.0);
            cr.move_to(5.0, 6.0);
            cr.line_to(7.0, 8.0);
            cr.line_to(5.0, 10.0);
            cr.move_to(9.0, 10.0);
            cr.line_to(11.0, 10.0);
        })));

        let log = Self {
            window,
            button,
            panel,
            revision: Rc::new(Cell::new(None)),
        };
        let activity_dir = dir.to_path_buf();
        let refresh_panel = log.panel.clone();
        let revision = log.revision.clone();
        let show_window = log.window.clone();
        log.button.connect_toggled(move |button| {
            if button.is_active() {
                let latest = crate::chrome_activity::log_revision(&activity_dir);
                refresh_panel.refresh(&activity_dir);
                refresh_panel.refresh_capture(&activity_dir);
                revision.set(latest);
            }
            show_window.set_visible(button.is_active());
        });
        let dismiss_log = log.button.clone();
        close.connect_clicked(move |_| dismiss_log.set_active(false));
        log
    }

    fn connect_escape(
        &self,
        window: &gtk::ApplicationWindow,
        page_window: &gtk::ApplicationWindow,
    ) {
        for surface in [window, page_window, &self.window] {
            let keys = gtk::EventControllerKey::new();
            let dismiss_log = self.button.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape && dismiss_log.is_active() {
                    dismiss_log.set_active(false);
                    gtk::glib::Propagation::Stop
                } else {
                    gtk::glib::Propagation::Proceed
                }
            });
            surface.add_controller(keys);
        }
    }

    fn refresh_if_changed(&self, dir: &Path) {
        if !self.button.is_active() {
            return;
        }
        self.panel.refresh_capture(dir);
        let latest = crate::chrome_activity::log_revision(dir);
        if latest != self.revision.get() {
            self.panel.refresh(dir);
            self.revision.set(latest);
        }
    }
}

impl PageInput {
    fn watch(
        dir: &Path,
        windows: Vec<gtk::ApplicationWindow>,
        #[cfg(feature = "dev-logs")] pages: &gtk::Stack,
    ) -> std::io::Result<()> {
        let pointer = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(dir.join("ponteiro.lock"))?;
        let gate = Rc::new(Self {
            windows,
            pointer,
            overlay: crate::chrome_dashboard::overlay_access(dir)?,
            #[cfg(feature = "dev-logs")]
            pages: pages.clone(),
            #[cfg(feature = "dev-logs")]
            last_overlay: Cell::new(None),
            held: Cell::new(false),
            pending_frames: Cell::new(None),
            suspended: Cell::new(0),
        });
        for (index, window) in gate.windows.iter().enumerate() {
            let input = Rc::downgrade(&gate);
            window.connect_map(move |window| {
                if let Some(gate) = input.upgrade()
                    && let Some(surface) = window.surface()
                {
                    let empty = cairo::Region::create();
                    let region =
                        (!gate.held.get() || gate.pending_frames.get().is_some()).then_some(&empty);
                    surface.set_input_region(region);
                    surface.queue_render();
                }
            });
            let gate = Rc::downgrade(&gate);
            window.connect_realize(move |window| {
                let Some(gate) = gate.upgrade() else { return };
                let Some(surface) = window.surface() else {
                    return;
                };
                if !gate.held.get() || gate.pending_frames.get().is_some() {
                    surface.set_input_region(Some(&cairo::Region::create()));
                }
                let gate = Rc::downgrade(&gate);
                surface.frame_clock().connect_after_paint(move |_| {
                    if let Some(gate) = gate.upgrade() {
                        gate.pending_frames.set(
                            gate.pending_frames
                                .get()
                                .map(|(pending, started)| (pending & !(1 << index), started)),
                        );
                    }
                });
            });
        }
        gtk::glib::timeout_add_local(Duration::from_millis(30), move || {
            if !gate.windows[0]
                .application()
                .is_some_and(|app| !app.windows().is_empty())
            {
                return gtk::glib::ControlFlow::Break;
            }
            gate.update();
            gtk::glib::ControlFlow::Continue
        });
        Ok(())
    }

    #[cfg(feature = "dev-logs")]
    fn record_overlay(&self, mapped: u8) {
        let page = self.pages.visible_child_name().filter(|_| mapped & 1 != 0);
        let code = crate::chrome_dashboard::overlay_surface_code(page.as_deref(), mapped & 2 != 0);
        if self.last_overlay.get() != Some(code) {
            if let Err(error) = crate::chrome_dashboard::update_overlay_surface(&self.overlay, code)
            {
                // A diagnostic write must not stop the pointer handoff.
                eprintln!("Registro das telas do Hub: {error}");
            }
            self.last_overlay.set(Some(code));
        }
    }

    fn update(&self) {
        let mapped = self
            .windows
            .iter()
            .enumerate()
            .fold(0, |mask, (index, window)| {
                if window.is_mapped() {
                    mask | (1 << index)
                } else {
                    mask
                }
            });
        #[cfg(feature = "dev-logs")]
        if self.held.get() {
            self.record_overlay(mapped);
        }
        let pending = self.pending_frames.get();
        if self.held.get() && (pending.is_some() || mapped == 0) {
            let (mut remaining, started) = pending.unwrap_or((0, Instant::now()));
            remaining &= mapped;
            if remaining != 0 && started.elapsed() >= Duration::from_millis(300) {
                // A hidden output can stop Wayland frame callbacks while the page is mapped.
                for (index, window) in self.windows.iter().enumerate() {
                    if remaining & (1 << index) != 0 {
                        window.unmap();
                    }
                }
                self.suspended.set(self.suspended.get() | remaining);
                remaining = 0;
            }
            self.pending_frames.set(Some((remaining, started)));
            if remaining == 0 {
                gtk::prelude::WidgetExt::display(&self.windows[0]).sync();
                match self.overlay.unlock() {
                    Ok(()) => {
                        self.held.set(false);
                        self.pending_frames.set(None);
                    }
                    Err(error) => eprintln!("Entrada das páginas do Hub: {error}"),
                }
            }
            return;
        }
        if mapped == 0 && self.suspended.get() == 0 {
            return;
        }

        let pointer_busy = match self.pointer.try_lock_shared() {
            Ok(()) => {
                if let Err(error) = self.pointer.unlock() {
                    eprintln!("Ponteiro do Hub: {error}");
                    return;
                }
                false
            }
            Err(std::fs::TryLockError::WouldBlock) => true,
            Err(std::fs::TryLockError::Error(error)) => {
                eprintln!("Ponteiro do Hub: {error}");
                return;
            }
        };
        if pointer_busy && self.held.get() {
            // Keep the painted page. Only yield pointer input during a validated game click.
            self.pending_frames.set(Some((mapped, Instant::now())));
            let empty = cairo::Region::create();
            for window in &self.windows {
                if window.is_mapped()
                    && let Some(surface) = window.surface()
                {
                    surface.set_input_region(Some(&empty));
                    surface.queue_render();
                }
            }
            // The shared lock is released after all mapped surface commits have been painted.
        } else if !pointer_busy && !self.held.get() {
            match self.overlay.try_lock_shared() {
                Ok(()) => {
                    self.held.set(true);
                    #[cfg(feature = "dev-logs")]
                    {
                        self.last_overlay.set(None);
                        self.record_overlay(mapped);
                    }
                    let suspended = self.suspended.replace(0);
                    for (index, window) in self.windows.iter().enumerate() {
                        if suspended & (1 << index) != 0 && window.is_visible() {
                            window.map();
                        }
                        if let Some(surface) = window.surface() {
                            surface.set_input_region(None);
                            surface.queue_render();
                        }
                    }
                }
                Err(std::fs::TryLockError::WouldBlock) => {}
                Err(std::fs::TryLockError::Error(error)) => {
                    eprintln!("Entrada das páginas do Hub: {error}")
                }
            }
        }
    }
}

impl DownloadProgress {
    fn percent(&self) -> Option<u8> {
        self.total_bytes.filter(|&total| total > 0).map(|total| {
            (u128::from(self.received_bytes.min(total)) * 100 / u128::from(total)) as u8
        })
    }
}

fn read_update_json<T: DeserializeOwned>(path: &Path, limit: usize) -> Option<T> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > limit {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

fn release_text(text: &str, limit: usize) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = clean.chars().filter(|c| !c.is_control());
    let mut text: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        text.push('…');
    }
    text
}

fn read_update_offer(dir: &Path) -> Option<String> {
    let mut id = String::new();
    File::open(dir.join(chrome_update::OFFER))
        .ok()?
        .take(65)
        .read_to_string(&mut id)
        .ok()?;
    chrome_update::valid_id(&id).then_some(id)
}

fn read_release_notes(dir: &Path, id: &str) -> Option<ReleaseNotes> {
    if !chrome_update::valid_id(id) {
        return None;
    }
    let mut notes: ReleaseNotes =
        read_update_json(&dir.join(chrome_update::notes_filename(id)), MAX_NOTES)?;
    notes.version = release_text(&notes.version, 24);
    notes.title = release_text(&notes.title, 58);
    notes.items.truncate(4);
    notes.items.retain_mut(|item| {
        item.title = release_text(&item.title, 48);
        item.summary = release_text(&item.summary, 130);
        !item.title.is_empty() && !item.summary.is_empty()
    });
    (!notes.version.is_empty() && !notes.title.is_empty() && !notes.items.is_empty())
        .then_some(notes)
}

fn set_release_notes(panel: &gtk::Box, notes: Option<ReleaseNotes>) {
    while let Some(child) = panel.first_child() {
        panel.remove(&child);
    }
    let Some(notes) = notes else { return };
    let label = |text: &str, style| {
        let label = gtk::Label::builder()
            .label(text)
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .max_width_chars(38)
            .build();
        label.add_css_class(style);
        label
    };
    panel.append(&label(
        &format!("{} · {}", notes.title, notes.version),
        "hub-update-notes-title",
    ));
    for item in notes.items {
        let row = gtk::Box::new(gtk::Orientation::Vertical, 2);
        row.add_css_class("hub-update-notes-item");
        row.append(&label(&item.title, "hub-update-notes-item-title"));
        row.append(&label(&item.summary, "hub-update-notes-summary"));
        panel.append(&row);
    }
}

fn update_notice(anchor: &gtk::ScrolledWindow, dir: &Path, error: &chrome_pages::ErrorToast) {
    let banner = gtk::Popover::new();
    banner.add_css_class("hub-update-banner");
    banner.set_position(gtk::PositionType::Bottom);
    banner.set_offset(0, 1);
    banner.set_has_arrow(false);
    banner.set_autohide(false);
    banner.set_parent(anchor);
    let weak_banner = banner.downgrade();
    anchor.connect_destroy(move |_| {
        if let Some(banner) = weak_banner.upgrade() {
            banner.unparent();
        }
    });

    let content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    content.add_css_class("hub-update");
    banner.set_child(Some(&content));

    let icon = toolbar_glyph(18, |cr| {
        cr.scale(0.9, 0.9);
        toolbar_polygon(
            cr,
            &[
                (2.0, 12.0),
                (5.0, 12.0),
                (5.0, 16.0),
                (15.0, 16.0),
                (15.0, 12.0),
                (18.0, 12.0),
                (18.0, 19.0),
                (2.0, 19.0),
            ],
        );
        toolbar_polygon(
            cr,
            &[
                (8.5, 1.0),
                (11.5, 1.0),
                (11.5, 6.0),
                (15.5, 6.0),
                (10.0, 12.0),
                (4.5, 6.0),
                (8.5, 6.0),
            ],
        );
        let _ = cr.fill();
    });
    icon.add_css_class("hub-update-icon");
    let message = gtk::Label::new(Some("Atualização pronta"));
    message.set_max_width_chars(26);
    message.set_xalign(0.0);
    message.set_hexpand(true);
    message.set_wrap(true);
    message.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    let button = gtk::Button::with_label("Atualizar e reiniciar");
    button.set_cursor_from_name(Some("pointer"));
    let progress = gtk::ProgressBar::new();
    progress.add_css_class("hub-update-progress");
    progress.set_width_request(140);
    progress.set_valign(gtk::Align::Center);
    progress.set_pulse_step(0.13);
    progress.set_visible(false);
    content.append(&icon);
    content.append(&message);
    content.append(&progress);
    content.append(&button);

    let notes = gtk::Box::new(gtk::Orientation::Vertical, 6);
    notes.set_width_request(280);
    let popover = gtk::Popover::new();
    popover.add_css_class("hub-update-notes");
    popover.set_position(gtk::PositionType::Bottom);
    popover.set_has_arrow(false);
    popover.set_autohide(false);
    popover.set_focusable(false);
    popover.set_child(Some(&notes));
    popover.set_parent(&button);
    popover.connect_map(|popover| {
        if let Some(surface) = popover.surface() {
            surface.set_input_region(Some(&cairo::Region::create()));
        }
    });
    let weak_popover = popover.downgrade();
    button.connect_destroy(move |_| {
        if let Some(popover) = weak_popover.upgrade() {
            popover.unparent();
        }
    });

    let hover = gtk::EventControllerMotion::new();
    button.add_controller(hover.clone());
    let sync_notes = Rc::new({
        let button = button.downgrade();
        let hover = hover.downgrade();
        let notes = notes.downgrade();
        let popover = popover.downgrade();
        move || {
            if let (Some(button), Some(hover), Some(notes), Some(popover)) = (
                button.upgrade(),
                hover.upgrade(),
                notes.upgrade(),
                popover.upgrade(),
            ) {
                let show = notes.first_child().is_some()
                    && button.is_mapped()
                    && button.is_sensitive()
                    && (button.has_focus() || hover.contains_pointer());
                if show && !popover.is_visible() {
                    popover.popup();
                } else if !show && popover.is_visible() {
                    popover.popdown();
                }
            }
        }
    });
    hover.connect_contains_pointer_notify({
        let sync_notes = sync_notes.clone();
        move |_| sync_notes()
    });
    button.connect_has_focus_notify({
        let sync_notes = sync_notes.clone();
        move |_| sync_notes()
    });
    button.connect_sensitive_notify({
        let sync_notes = sync_notes.clone();
        move |_| sync_notes()
    });

    let id = Rc::new(RefCell::new(None::<String>));
    let request_dir = dir.to_path_buf();
    let selected = id.clone();
    let feedback = error.clone();
    let waiting = message.clone();
    button.connect_clicked(move |button| {
        if let Some(id) = selected.borrow().as_deref() {
            match chrome_update::request(&request_dir, id) {
                Ok(()) => {
                    button.set_sensitive(false);
                    waiting.set_text("Aguardando operações em andamento…");
                }
                Err(_) => {
                    feedback.show(crate::chrome_activity::shown_error(
                        &request_dir,
                        None,
                        "atualizador.solicitacao",
                        "Falha ao solicitar a atualização.",
                    ), "");
                }
            }
        }
    });

    let dir = dir.to_path_buf();
    let notice = banner.downgrade();
    let content = content.downgrade();
    let feedback = error.clone();
    let mut last_error = None;
    gtk::glib::timeout_add_local(Duration::from_millis(250), move || {
        let (Some(notice), Some(content)) = (notice.upgrade(), content.upgrade()) else {
            return gtk::glib::ControlFlow::Break;
        };
        let offer = read_update_offer(&dir);
        let download = if offer.is_none() {
            read_update_json::<DownloadProgress>(&dir.join(DOWNLOAD), 512)
        } else {
            None
        };
        if *id.borrow() != offer {
            set_release_notes(
                &notes,
                offer.as_deref().and_then(|id| read_release_notes(&dir, id)),
            );
            id.replace(offer.clone());
        }
        let requested = dir.join(chrome_update::REQUEST).exists();
        let restarting = dir.join(chrome_update::RESTARTING).exists();
        let error = std::fs::read_to_string(dir.join(chrome_update::ERROR)).ok();
        if error != last_error {
            if error.is_some() {
                feedback.show("Não foi possível atualizar o Hub.", "Tente novamente.");
            }
            last_error = error;
        }
        if offer.is_none() && download.is_none() {
            if notice.is_visible() {
                notice.popdown();
            }
            return gtk::glib::ControlFlow::Continue;
        }
        message.set_text(if offer.is_some() && restarting {
            "Reiniciando o Hub…"
        } else if offer.is_some() && requested {
            "Aguardando operações em andamento…"
        } else if download.is_some() {
            "Baixando atualização"
        } else {
            "Atualização pronta"
        });
        button.set_visible(offer.is_some());
        button.set_sensitive(!requested && !restarting);
        let downloading = download.is_some();
        progress.set_visible(downloading);
        if let Some(download) = download {
            let percent = download.percent();
            progress.set_show_text(percent.is_some());
            if let Some(percent) = percent {
                progress.set_text(Some(&format!("{percent}%")));
                progress.set_fraction(f64::from(percent) / 100.0);
            } else {
                progress.pulse();
            }
        }
        if let Some(anchor) = notice.parent() {
            content.set_width_request(anchor.width());
        }
        if !notice.is_visible() {
            notice.popup();
        }
        sync_notes();
        gtk::glib::ControlFlow::Continue
    });
}

fn offline_error(toolbar: &Toolbar) {
    let message = crate::chrome_activity::shown_error(
        &toolbar.dir,
        None,
        "barra.offline",
        "Não foi possível atualizar a opção de caça offline",
    );
    toolbar.error.show(message, "");
}

fn offline_settings(toolbar: &Rc<Toolbar>) -> gtk::Box {
    let options = gtk::Box::new(gtk::Orientation::Vertical, 8);
    options.append(&chrome_pages::note("Deixar offline ao sair da aba Jogo"));
    let accounts = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    for account in 1..=4 {
        let check = gtk::CheckButton::with_label(&format!("Conta {account}"));
        check.set_active(crate::chrome_restock::offline_enabled(&toolbar.dir, account));
        let toolbar = toolbar.clone();
        check.connect_toggled(move |button| {
            let enabled = button.is_active();
            if enabled != crate::chrome_restock::offline_enabled(&toolbar.dir, account)
                && crate::chrome_restock::set_offline_enabled(&toolbar.dir, account, enabled).is_err()
            {
                button.set_active(!enabled);
                offline_error(&toolbar);
            }
        });
        accounts.append(&check);
    }
    options.append(&accounts);
    options.append(&chrome_pages::note(
        "O Hub reconecta a conta para compras e vendas agendadas. Para jogar, clique em Voltar ao jogo.",
    ));
    options
}

fn telemetry_settings(dir: &Path, error: &chrome_pages::ErrorToast) -> gtk::Box {
    let options = gtk::Box::new(gtk::Orientation::Vertical, 8);
    options.append(&chrome_pages::note("Relatos de erros"));

    let state = dir.parent().unwrap_or(dir).to_path_buf();
    let consent = crate::chrome_telemetry::consent_status(&state);
    let current = Rc::new(Cell::new(consent));
    let check = gtk::CheckButton::with_label("Enviar erros técnicos do Hub");
    check.set_active(consent.unwrap_or(false));
    check.set_sensitive(consent.is_some());
    check.set_cursor_from_name(Some("pointer"));
    check.set_tooltip_text(Some("A escolha vale para esta instalação e todas as contas."));
    options.append(&check);

    let feedback = chrome_pages::note(match consent {
        None => "Indisponível nesta edição. Nenhum erro será enviado.",
        Some(true) => "Envio ligado nesta instalação.",
        Some(false) => "Envio desligado nesta instalação.",
    });
    options.append(&feedback);
    options.append(&chrome_pages::note(
        "O envio vem ligado por padrão. O relato inclui código do erro, componente, etapa, versão e plataforma. Não inclui texto livre nem dados da conta ou do jogo. O Hub tenta reenviar falhas de entrega. Ao desligar, você apaga os envios pendentes neste computador. Para excluir relatos já recebidos na fila privada, fale com a equipe do PokéHUB.",
    ));

    let state_for_toggle = state;
    let current_for_toggle = current.clone();
    let error = error.clone();
    let dir = dir.to_path_buf();
    check.connect_toggled(move |button| {
        let Some(previous) = current_for_toggle.get() else {
            return;
        };
        let enabled = button.is_active();
        if enabled == previous {
            return;
        }
        match crate::chrome_telemetry::set_consent(&state_for_toggle, enabled) {
            Ok(()) => {
                current_for_toggle.set(Some(enabled));
                feedback.set_text(if enabled {
                    "Envio ligado nesta instalação."
                } else {
                    "Envio desligado nesta instalação."
                });
            }
            Err(_) => {
                let actual = crate::chrome_telemetry::consent_status(&state_for_toggle);
                current_for_toggle.set(actual);
                button.set_active(actual.unwrap_or(false));
                feedback.set_text(if actual == Some(false) && !enabled {
                    "Envio desligado. Não foi possível limpar a fila local."
                } else {
                    "Não foi possível salvar a preferência de envio."
                });
                let message = crate::chrome_activity::shown_error(
                    &dir,
                    None,
                    "telemetria.consentimento",
                    "Não foi possível salvar a preferência de envio",
                );
                error.show(message, "");
            }
        }
    });
    options
}

#[cfg(test)]
mod telemetry_settings_tests {
    use super::*;

    #[test]
    #[ignore = "requires the isolated GTK display"]
    fn consent_is_optional_install_scoped_and_reversible() {
        gtk::init().unwrap();
        let nonce = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let state = std::env::temp_dir().join(format!(
            "pokehub-telemetry-ui-{}-{nonce}",
            std::process::id()
        ));
        crate::private_dir(&state).unwrap();
        let error = chrome_pages::ErrorToast::new();
        let first = telemetry_settings(&state.join("profile-1"), &error);
        let first_check = first.first_child().unwrap().next_sibling().unwrap()
            .downcast::<gtk::CheckButton>().unwrap();
        let feedback = first_check.next_sibling().unwrap().downcast::<gtk::Label>().unwrap();
        let window = gtk::Window::builder().default_width(800).default_height(390).build();
        let css = gtk::CssProvider::new();
        css.load_from_data(TOOLBAR_CSS);
        gtk::style_context_add_provider_for_display(
            &gtk::prelude::WidgetExt::display(&window), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let frame = chrome_pages::frame("Ajustes");
        frame.add_css_class("hub-page");
        frame.append(&first);
        window.set_child(Some(&frame));
        window.present();
        let deadline = Instant::now() + Duration::from_millis(300);
        while Instant::now() < deadline {
            gtk::glib::MainContext::default().iteration(false);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(first_check.is_mapped());
        assert_eq!(first_check.cursor().unwrap().name().as_deref(), Some("pointer"));
        if let Some(path) = std::env::var_os("FIXTURE_TELEMETRY_PNG") {
            assert!(std::process::Command::new("grim").arg(path).status().unwrap().success());
        }
        let initial = crate::chrome_telemetry::consent_status(&state);
        assert_eq!(first_check.is_sensitive(), initial.is_some());
        assert_eq!(first_check.is_active(), initial.unwrap_or(false));

        if initial.is_some() {
            assert_eq!(initial, Some(true));
            first_check.set_active(false);
            assert_eq!(crate::chrome_telemetry::consent_status(&state), Some(false));
            assert!(feedback.text().contains("Envio desligado"));
            first_check.set_active(true);
            assert_eq!(crate::chrome_telemetry::consent_status(&state), Some(true));
            assert!(feedback.text().contains("Envio ligado"));

            let second = telemetry_settings(&state.join("profile-2"), &error);
            let second_check = second.first_child().unwrap().next_sibling().unwrap().downcast::<gtk::CheckButton>().unwrap();
            assert!(second_check.is_active(), "consent is shared by the installation");
            second_check.set_active(false);
            assert_eq!(crate::chrome_telemetry::consent_status(&state), Some(false));
            assert!(second_check.next_sibling().unwrap().downcast::<gtk::Label>().unwrap().text().contains("Envio desligado"));
            let reopened = telemetry_settings(&state.join("profile-1"), &error);
            assert!(!reopened.first_child().unwrap().next_sibling().unwrap().downcast::<gtk::CheckButton>().unwrap().is_active());
        } else {
            assert!(
                feedback.text().contains("Indisponível"),
                "an edition without an endpoint must explain why the toggle is disabled"
            );
        }

        window.close();
        std::fs::remove_dir_all(state).unwrap();
    }
}

fn build(app: &gtk::Application, dir: &Path, mapped: Option<&Path>) {
    let agenda = gtk::Box::new(gtk::Orientation::Horizontal, 17);
    agenda.set_valign(gtk::Align::Center);
    agenda.set_margin_top(5);
    agenda.set_margin_bottom(5);
    let purchase = ScheduleReadout::new(false);
    let sale = ScheduleReadout::new(true);
    agenda.append(&purchase.row);
    agenda.append(&sale.row);

    let error = chrome_pages::ErrorToast::new();
    let notices = gtk::ApplicationWindow::new(app);
    notices.set_decorated(false);
    notices.init_layer_shell();
    notices.set_namespace(Some("pokeafk-hub-notice"));
    notices.set_layer(Layer::Overlay);
    notices.set_anchor(Edge::Bottom, true);
    notices.set_anchor(Edge::Left, true);
    notices.set_keyboard_mode(KeyboardMode::OnDemand);
    notices.set_child(Some(&error.root));
    let notice_window = notices.downgrade();
    error.root.connect_visible_notify(move |toast| {
        if let Some(window) = notice_window.upgrade() {
            window.set_visible(toast.is_visible());
        }
    });

    let toolbar = Rc::new(Toolbar {
        dir: dir.to_path_buf(),
        account: Rc::new(Cell::new(1)),
        agenda: agenda.clone(),
        purchase,
        sale,
        error: error.clone(),
    });

    let page_window = page_surface(app, "pokeafk-hub-page", true, Layer::Top);
    page_window.add_css_class("hub-page");
    let pages = gtk::Stack::new();
    page_window.set_child(Some(&pages));
    #[cfg(feature = "dev-logs")]
    let log = DevLog::new(app, dir);
    let alerts = chrome_pages::frame("Alertas");
    alerts.append(&chrome_pages::note(
        "Avisos e eventos do jogo aparecerão aqui.",
    ));
    pages.add_named(&alerts, Some("alertas"));

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.add_css_class("hub-nav");
    row.set_halign(gtk::Align::Center);
    row.set_valign(gtk::Align::Fill);
    let nav = [
        ("resumo", "RESUMO"),
        ("jogo", "JOGO"),
        ("lives", "LIVES"),
        ("alertas", "ALERTAS"),
        ("ajustes", "AJUSTES"),
    ]
    .map(|(route, label)| {
        let button = gtk::Button::with_label(label);
        button.add_css_class("nav-tab");
        button.set_cursor_from_name(Some("pointer"));
        row.append(&button);
        (route, button)
    });
    #[cfg(feature = "lives-media")]
    let playback_owner: Rc<RefCell<std::rc::Weak<chrome_lives::LivesPage>>> = Rc::new(RefCell::new(std::rc::Weak::new()));
    let show_page: Rc<dyn Fn(&'static str)> = {
        let toolbar = toolbar.clone();
        let in_game = Cell::new(false);
        let page_window = page_window.clone();
        let pages = pages.clone();
        let nav = nav.clone();
        #[cfg(feature = "lives-media")]
        let playback_owner = playback_owner.clone();
        Rc::new(move |route| {
            let game = route == "jogo";
            if in_game.replace(game) != game
                && crate::chrome_restock::offline_page(&toolbar.dir, !game).is_err()
            {
                offline_error(&toolbar);
            }
            #[cfg(feature = "lives-media")]
            if route != "lives"
                && pages.visible_child_name().as_deref() == Some("lives") && page_window.is_visible() {
                if let Some(page) = playback_owner.borrow().upgrade() { page.park_selected_video(); }
            }
            for (name, button) in &nav {
                if *name == route {
                    button.add_css_class("current-page");
                } else {
                    button.remove_css_class("current-page");
                }
            }
            if route == "jogo" {
                page_window.set_visible(false);
            } else {
                pages.set_hhomogeneous(route != "lives");
                pages.set_visible_child_name(route);
                page_window.set_visible(true);
            }
            #[cfg(feature = "lives-media")]
            if route == "lives" {
                if let Some(page) = playback_owner.borrow().upgrade() { page.restore_selected_video(); }
            }
        })
    };
    for (route, button) in &nav {
        let show_page = show_page.clone();
        let route = *route;
        button.connect_clicked(move |_| show_page(route));
    }

    let host_display = HostDisplay::from_env();
    let open_official = {
        let toolbar = toolbar.clone();
        let pages = pages.downgrade();
        let page_window = page_window.downgrade();
        Rc::new(move |account, url: String, feedback: &chrome_pages::ErrorToast| {
            match open_live_channels(&toolbar.dir, account, host_display.as_ref(), &url) {
                Ok(receive) => {
                    let toolbar = toolbar.clone();
                    let feedback = feedback.clone();
                    let pages = pages.clone();
                    let page_window = page_window.clone();
                    gtk::glib::timeout_add_local(Duration::from_millis(50), move || {
                        if toolbar.account.get() != account
                            || !page_window.upgrade().is_some_and(|window| window.is_visible())
                            || !pages.upgrade().is_some_and(|pages| pages.visible_child_name().as_deref() == Some("lives"))
                        {
                            return gtk::glib::ControlFlow::Break;
                        };
                        match receive.try_recv() {
                            Ok(Ok(())) => gtk::glib::ControlFlow::Break,
                            Ok(Err(error)) => {
                                show_live_error(&toolbar.dir, account, &feedback, error);
                                gtk::glib::ControlFlow::Break
                            }
                            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                            Err(TryRecvError::Disconnected) => {
                                show_live_error(&toolbar.dir, account, &feedback,
                                    LivesOpenError::Browser(io::ErrorKind::BrokenPipe));
                                gtk::glib::ControlFlow::Break
                            }
                        }
                    });
                }
                Err(error) => show_live_error(&toolbar.dir, account, feedback, error),
            }
        })
    };
    let lives = chrome_lives::build(toolbar.account.clone(), open_official, Some(dir));
    #[cfg(feature = "lives-media")]
    playback_owner.replace(Rc::downgrade(&lives));
    #[cfg(feature = "lives-media")]
    let login_window = {
        let login_window = lives_login_surface(app, &page_window);
        lives.enable_media(dir);
        lives.set_login_surface(login_window.upcast_ref());
        login_window
    };
    pages.add_named(&lives.root, Some("lives"));
    let lives_account_changed = Rc::new(Cell::new(false));
    let select_account: Rc<dyn Fn(u8)> = {
        let lives = lives.clone();
        let changed = lives_account_changed.clone();
        Rc::new(move |account| {
            if lives.select_account(account) {
                changed.set(true);
            }
        })
    };
    let profiles = AccountPicker::new(&toolbar, select_account.clone());
    #[cfg(all(test, feature = "lives-media"))]
    if std::env::var_os("FIXTURE_TOOLBAR_LIVES").is_some() {
        fixture_background_lives::capture(&toolbar, &page_window, &pages, &nav, &lives, &profiles);
    }
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    let twitch = nav.iter().find(|(key,_)| *key == "lives")
        .filter(|_| chrome_lives::idleterino::enabled())
        .map(|(_,button)| {
            lives.attach_twitch_feed(&alerts, button);
            chrome_pages::skeleton::first_layout(&alerts);
            (&lives.twitch_overview, button)
        });
    #[cfg(not(all(feature = "lives-media", feature = "dev-logs")))]
    let twitch = None;
    let summary = crate::chrome_summary::build_with_picker(
        dir,
        toolbar.account.clone(),
        {
            let toolbar = toolbar.clone();
            let profiles = profiles.clone();
            let select_account = select_account.clone();
            Rc::new(move |account| {
                select_account(account);
                profiles.refresh(&toolbar);
            })
        },
        {
            let show_page = show_page.clone();
            Rc::new(move || show_page("jogo"))
        },
        twitch,
        Some(&profiles.list),
    );
    pages.add_named(&summary, Some("resumo"));
    let settings = chrome_pages::frame("Ajustes");
    settings.append(&offline_settings(&toolbar));
    settings.append(&telemetry_settings(&toolbar.dir, &toolbar.error));
    let settings_extensions = gtk::Button::with_label("Extensões da conta selecionada");
    settings_extensions.add_css_class("hub-log-button");
    settings_extensions.set_halign(gtk::Align::Start);
    settings.append(&settings_extensions);
    pages.add_named(&settings, Some("ajustes"));
    let connect_extension_settings = |button: &gtk::Button| {
        let toolbar = toolbar.clone();
        let show_page = show_page.clone();
        button.connect_clicked(move |_| {
            match crate::chrome_restock::open_extension_settings(
                &toolbar.dir,
                toolbar.account.get(),
            ) {
                Ok(()) => {
                    toolbar.error.hide();
                    show_page("jogo");
                }
                Err(_) => {
                    let message = crate::chrome_activity::shown_error(
                        &toolbar.dir,
                        Some(toolbar.account.get()),
                        "barra.extensoes",
                        "Falha ao abrir extensões",
                    );
                    toolbar.error.show(message, "");
                }
            }
        });
    };
    connect_extension_settings(&settings_extensions);
    let brand = gtk::Stack::builder().hhomogeneous(false).build();
    brand.add_named(
        &brand_image(include_bytes!("../runtime/brand/assinatura.svg")),
        Some("assinatura"),
    );
    brand.add_named(
        &brand_image(include_bytes!("../runtime/brand/orbita.svg")),
        Some("orbita"),
    );
    brand.set_margin_end(6);
    let feedback = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    feedback.set_valign(gtk::Align::Center);
    feedback.append(&brand);
    feedback.append(&agenda);
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    controls.set_valign(gtk::Align::Center);
    #[cfg(feature = "dev-logs")]
    {
        let extensions = gtk::Button::new();
        extensions.set_valign(gtk::Align::Center);
        extensions.set_child(Some(&toolbar_glyph(16, |cr| {
            cr.move_to(6.0, 3.0);
            cr.line_to(3.0, 3.0);
            cr.line_to(3.0, 6.4);
            cr.curve_to(5.0, 5.6, 6.2, 8.4, 3.0, 9.0);
            cr.line_to(3.0, 13.0);
            cr.line_to(7.0, 13.0);
            cr.curve_to(6.0, 10.6, 9.7, 9.8, 10.2, 13.0);
            cr.line_to(13.0, 13.0);
            cr.line_to(13.0, 9.5);
            cr.curve_to(15.4, 9.8, 15.4, 6.5, 13.0, 6.6);
            cr.line_to(13.0, 3.0);
            cr.line_to(9.0, 3.0);
            cr.curve_to(9.7, 0.6, 6.5, 0.6, 6.0, 3.0);
            cr.close_path();
        })));
        extensions.add_css_class("hub-dev-tool");
        extensions.set_cursor_from_name(Some("pointer"));
        extensions.set_tooltip_text(Some("Abrir extensões do Chrome"));
        extensions.update_property(&[gtk::accessible::Property::Label(
            "Abrir extensões do Chrome",
        )]);
        connect_extension_settings(&extensions);
        controls.append(&log.button);
        controls.append(&extensions);
    }
    controls.append(&profiles.button);
    let bar = gtk::CenterBox::new();
    bar.set_start_widget(Some(&feedback));
    bar.set_center_widget(Some(&row));
    bar.set_end_widget(Some(&controls));

    let window = gtk::ApplicationWindow::new(app);
    window.set_title(Some("PokéHUB"));
    window.set_decorated(false);
    window.set_resizable(false);
    window.add_css_class("hub-toolbar");
    let layout = gtk::Box::new(gtk::Orientation::Vertical, 0);
    layout.set_margin_start(8);
    layout.set_margin_end(8);
    layout.append(&bar);
    let navigation = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::External)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .child(&layout)
        .build();
    window.set_child(Some(&navigation));
    window.init_layer_shell();
    window.set_namespace(Some("pokeafk-hub-toolbar"));
    window.set_layer(Layer::Top);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Left, true);
    window.set_anchor(Edge::Right, true);
    window.set_keyboard_mode(KeyboardMode::OnDemand);
    window.auto_exclusive_zone_enable();

    #[cfg(feature = "dev-logs")]
    log.connect_escape(&window, &page_window);

    if let Some(path) = mapped.map(Path::to_owned) {
        window.connect_map(move |_| {
            if let Err(error) = std::fs::write(&path, []) {
                eprintln!("Não foi possível confirmar a abertura da barra: {error}");
            }
        });
    }
    let display = gtk::prelude::WidgetExt::display(&window);
    let css = gtk::CssProvider::new();
    css.connect_parsing_error(|_, _, error| eprintln!("Estilo da barra do Hub: {error}"));
    css.load_from_data(&format!("{TOOLBAR_CSS}\n{}\n{}", chrome_lives::STYLE, chrome_pages::TOAST_STYLE));
    gtk::style_context_add_provider_for_display(
        &display,
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    if let Some(monitor) = display
        .monitors()
        .item(0)
        .and_then(|item| item.downcast::<gtk::gdk::Monitor>().ok())
    {
        navigation.set_width_request(monitor.geometry().width());
        lives.prepare_width(monitor.geometry().width());
        fit_toolbar(&layout, &bar, &row, &brand, &agenda, &feedback, &monitor);
        #[cfg(feature = "dev-logs")]
        log.window
            .set_default_size((monitor.geometry().width() / 2).max(1), -1);
        #[cfg(feature = "dev-logs")]
        let weak_log = log.window.downgrade();
        let layout = layout.downgrade();
        let bar = bar.downgrade();
        let row = row.downgrade();
        let brand = brand.downgrade();
        let agenda = agenda.downgrade();
        let feedback = feedback.downgrade();
        let navigation = navigation.downgrade();
        monitor.connect_geometry_notify(move |monitor| {
            if let Some(navigation) = navigation.upgrade() {
                navigation.set_width_request(monitor.geometry().width());
            }
            if let (Some(layout), Some(bar), Some(row), Some(brand), Some(agenda), Some(feedback)) = (
                layout.upgrade(),
                bar.upgrade(),
                row.upgrade(),
                brand.upgrade(),
                agenda.upgrade(),
                feedback.upgrade(),
            ) {
                fit_toolbar(&layout, &bar, &row, &brand, &agenda, &feedback, monitor);
            }
            #[cfg(feature = "dev-logs")]
            if let Some(log) = weak_log.upgrade() {
                log.set_default_size((monitor.geometry().width() / 2).max(1), -1);
            }
        });
    }

    let background_stage = show_grid_background(app);
    #[cfg(feature = "lives-media")]
    let auto_stage_available = background_stage.is_some();
    #[cfg(feature = "lives-media")]
    if let Some((stage, auto_stage, channel_stage)) = background_stage {
        lives.set_video_parking(stage);
        #[cfg(feature = "dev-logs")]
        if let Some(stage) = channel_stage { lives.set_channel_pilot_parking(stage); }
        #[cfg(not(feature = "dev-logs"))]
        let _ = channel_stage;
        lives.set_auto_video_parking(auto_stage);
    }
    #[cfg(not(feature = "lives-media"))]
    let _ = background_stage;
    window.present();
    let input_windows = vec![
        page_window.clone(),
        #[cfg(feature = "dev-logs")]
        log.window.clone(),
        #[cfg(feature = "lives-media")]
        login_window,
    ];
    match PageInput::watch(
        dir,
        input_windows,
        #[cfg(feature = "dev-logs")]
        &pages,
    ) {
        Ok(()) => {
            update_notice(&navigation, dir, &error);
            show_page("resumo");
        }
        Err(error) => {
            show_page("jogo");
            for (route, button) in &nav {
                if *route != "jogo" {
                    button.set_sensitive(false);
                }
            }
            #[cfg(feature = "dev-logs")]
            log.button.set_sensitive(false);
            let message = crate::chrome_activity::shown_error(
                &toolbar.dir,
                None,
                "barra.paginas",
                "Falha ao preparar as páginas",
            );
            eprintln!("{message}: {error}");
            toolbar.error.show(message, "");
        }
    }
    #[cfg(feature = "dev-logs")]
    let activity_dir = dir.to_path_buf();
    #[cfg(feature = "dev-logs")]
    let log_window = log.window.downgrade();
    let schedule_toolbar = Rc::downgrade(&toolbar);
    gtk::glib::timeout_add_seconds_local(1, move || {
        let Some(toolbar) = schedule_toolbar.upgrade() else {
            return gtk::glib::ControlFlow::Break;
        };
        toolbar.tick_schedules();
        gtk::glib::ControlFlow::Continue
    });
    let catalog_toolbar = toolbar.clone();
    let page_window_tick = page_window.downgrade();
    let pages_tick = pages.clone();
    let profiles_tick = profiles.clone();
    let catalog_dir = dir.to_path_buf();
    let mut catalogs: [LiveCatalogAccount; 4] = std::array::from_fn(|_| Default::default());
    let mut was_selected = false;
    let mut next_background_slot = 0;
    let mut catalog_error_shown = false;
    let mut last_catalog_notice = None;
    #[cfg(feature = "lives-media")]
    let player = || AutoRuntimePlayer {
        lives: Rc::downgrade(&lives), dir: catalog_dir.clone(), stage_available: auto_stage_available,
        retry_after: Default::default(),
        #[cfg(test)] fail_close: Rc::new(Cell::new(false)),
    };
    #[cfg(feature = "lives-media")]
    let auto = Rc::new(RefCell::new(crate::chrome_lives_auto::Auto::new(player())));
    #[cfg(feature = "lives-media")]
    let twitch_auto = Rc::new(RefCell::new(crate::chrome_lives_auto::Auto::<_, TwitchOwner>::new(player())));
    #[cfg(feature = "lives-media")]
    {
        let (game, twitch_players) = (auto.clone(), twitch_auto.clone());
        let dir = catalog_dir.clone();
        let weak = Rc::downgrade(&lives);
        lives.set_auto_manual_admission(move |account, twitch, url| {
            use crate::chrome_lives_auto::{Channel, Platform};
            let channel = Channel {
                platform: if twitch { Platform::Twitch } else { Platform::Kick },
                url: url.to_owned(),
            };
            if twitch {
                let owner = weak.upgrade().and_then(|page| page.twitch_owner(account));
                twitch_players.borrow_mut().prepare_manual(account, owner.as_ref(), &channel)
            } else {
                let status = load_lives_status(&dir, account);
                let scope = LiveListScope::current(account, &status).map(|scope| scope.playback());
                game.borrow_mut().prepare_manual(account, scope.as_ref(), &channel)
            }.map_err(|error| format!("{error:?}"))
        });
        let weak = Rc::downgrade(&lives);
        gtk::glib::timeout_add_seconds_local(1, move || {
            let Some(page) = weak.upgrade() else { return gtk::glib::ControlFlow::Break };
            for slot in 1..=4 {
                if page.twitch_auto_enabled(slot) || page.viewing_twitch_slot(slot) {
                    page.update_twitch_directory(slot);
                }
            }
            gtk::glib::ControlFlow::Continue
        });
    }
    #[cfg(all(test, feature = "lives-media"))]
    {
        TEST_STOP_AUTO_TICK.with(|stop| stop.set(false));
        TEST_AUTO_TICK_STOPPED.with(|stopped| stopped.set(false));
    }
    #[cfg(all(feature="dev-logs",feature="lives-media"))]
    let mut twitch_power=chrome_lives::TwitchPower::new(app);
    gtk::glib::timeout_add_seconds_local(2, move || {
        #[cfg(all(test, feature = "lives-media"))]
        if TEST_STOP_AUTO_TICK.with(Cell::get) {
            TEST_AUTO_TICK_STOPPED.with(|stopped| stopped.set(true));
            return gtk::glib::ControlFlow::Break;
        }
        #[cfg(test)]
        if std::env::var_os("FIXTURE_TOOLBAR_LIVES").is_some() && std::env::var_os("FIXTURE_ALLOW_CATALOG_TICK").is_none() { return gtk::glib::ControlFlow::Continue; }
        profiles_tick.refresh(&catalog_toolbar);
        #[cfg(feature = "dev-logs")]
        log.refresh_if_changed(&activity_dir);

        let account = catalog_toolbar.account.get();
        let focused = usize::from(account - 1);
        let statuses: [_; 4] = std::array::from_fn(|index| load_lives_status(&catalog_dir, index as u8 + 1));
        let account_changed = lives_account_changed.replace(false);
        #[cfg(feature = "dev-logs")]
        let log_visible = log_window.upgrade().is_some_and(|window| window.is_visible());
        #[cfg(not(feature = "dev-logs"))]
        let log_visible = false;
        let lives_selected = page_window_tick.upgrade().is_some_and(|window| window.is_visible())
            && pages_tick.visible_child_name().as_deref() == Some("lives")
            && !profiles_tick.is_open() && !log_visible;
        #[cfg(all(feature="dev-logs",feature="lives-media"))]
        if crate::chrome_lives::idleterino::enabled() { twitch_power.tick(&lives); }
        #[cfg(feature = "lives-media")]
        lives.tick_auto_twitch(&catalog_dir, &statuses, auto_stage_available && auto_surface_supported());
        let show_cached = account_changed || (lives_selected && !was_selected);
        was_selected = lives_selected;

        let (scope_changed, selected_scope, tick_invalidated, event, mut no_history) = {
            let mut scope_changed = std::array::from_fn::<_, 4, _>(|index| {
                let slot = index as u8 + 1;
                let changed = catalogs[index].sync_scope(&catalog_dir, LiveListScope::current(slot, &statuses[index]));
                #[cfg(feature = "lives-media")]
                { catalogs[index].twitch_background = Some(lives.twitch_auto_enabled(slot)); }
                changed
            });
            if (show_cached || scope_changed[focused]) && lives_selected {
                catalogs[focused].prepare_reentry();
            }
            let (queue_changed, event) = tick_catalog_queue(&catalog_dir, &mut catalogs, &statuses, focused, &mut next_background_slot);
            for index in 0..catalogs.len() { scope_changed[index] |= queue_changed[index]; }
            let tick_invalidated = queue_changed[focused];
            let selected_scope = catalogs[focused].scope.clone();
            let no_history = catalogs[focused].last_known.iter().all(Option::is_none);
            (scope_changed, selected_scope, tick_invalidated, event, no_history)
        };

        #[cfg(feature = "lives-media")]
        {
            let now = UNIX_EPOCH.elapsed().unwrap_or_default().as_millis().min(u64::MAX as u128) as u64;
            for (index, catalog) in catalogs.iter_mut().enumerate() {
                use crate::chrome_lives_auto::{Channel, Platform};
                let slot = index as u8 + 1;
                if std::mem::take(&mut catalog.new_twitch_feed)
                    && let Some((scope, result)) = catalog.scope.as_ref().zip(catalog.cached())
                    && result.matches_live_scope(slot, &statuses[index])
                    && catalog.fresh_until[0].is_some_and(|until| until > Instant::now())
                    && crate::chrome_restock::with_live_document(&catalog_dir, &scope.playback(), || ()).is_some()
                {
                    lives.remember_twitch_partners(slot, &result.twitch, catalog.fresh_until[0].unwrap());
                }
                let owner = lives.auto_twitch_confirmation(&catalog_dir, slot).and_then(|_| lives.twitch_owner(slot));
                let online: Vec<_> = owner.as_ref().into_iter().flat_map(|_| lives.twitch_candidates(slot))
                    .map(|url| Channel { platform: Platform::Twitch, url }).collect();
                let manual = lives.auto_manual_url(slot).filter(|url| url.starts_with("https://www.twitch.tv/"))
                    .map(|url| Channel { platform: Platform::Twitch, url });
                if twitch_auto.borrow_mut().reconcile_twitch(slot, owner.as_ref(), &online, manual.as_ref()).is_err() {
                    eprintln!("Não foi possível reconciliar os vídeos da Twitch.");
                }
                let snapshot = auto_snapshot(&catalog_dir, slot, catalog, &lives, now);
                if auto.borrow_mut().reconcile(slot, snapshot.as_ref(), now).is_err() {
                    eprintln!("Não foi possível reconciliar players Auto.");
                }
            }
        }
        for (index, changed) in scope_changed.iter().enumerate() {
            if *changed { lives.forget_game_selection(index as u8 + 1); }
        }
        if tick_invalidated || (scope_changed[focused] && !account_changed) { lives.reset_game_catalog(account); }
        if show_cached || scope_changed[focused] {
            catalog_error_shown = false;
            last_catalog_notice = None;
        }
        // The Twitch overview also needs the current account before the first visit to Lives.
        if cfg!(feature = "lives-media") || lives_selected {
            lives.set_auto_scope(account, selected_scope.as_ref().map(|scope| (scope.character.as_str(), scope.session.as_str())));
        }
        if lives_selected {
            let mut scope_missing = selected_scope.is_none();
            if catalogs[focused].should_publish_catalog(show_cached, event.as_ref(), Instant::now()) {
                let (invalidated, presentation) = catalogs[focused].prepare_presentation(&catalog_dir);
                if invalidated {
                    lives.forget_game_selection(account);
                    lives.reset_game_catalog(account);
                    scope_missing = true;
                    no_history = true;
                    catalog_error_shown = false;
                    last_catalog_notice = None;
                }
                if let Some(presentation) = presentation { presentation.publish(&lives); }
            }
            #[cfg(feature = "lives-media")]
            if lives.twitch_owner(account).is_some() {
                let online = lives.twitch_candidates(account);
                lives.sync_twitch_catalog(&online);
                if !online.is_empty() { scope_missing = false; no_history = false; }
            }
            #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
            if scope_missing {
                lives.show_game_wait(statuses[focused].connected);
            }
            lives.catalog_pending(!scope_missing && no_history && catalogs[focused].work.is_some());
            let mut notice = |message| {
                if last_catalog_notice.replace(message) != Some(message) && !lives.error.root.is_visible() {
                    lives.error.inform(message);
                }
            };
            match event {
                Some(LiveCatalogEvent::Updated) => {
                    catalog_error_shown = false;
                }
                Some(LiveCatalogEvent::Requested) => {}
                Some(LiveCatalogEvent::Waiting) if no_history => notice("Aguardando o Jogo ficar livre."),
                Some(LiveCatalogEvent::Waiting) => {}
                Some(LiveCatalogEvent::Failed(message)) => {
                    if no_history && !catalog_error_shown {
                        lives.error.show(message, "Vamos tentar de novo.");
                        catalog_error_shown = true;
                    }
                }
                None if scope_missing => notice(if statuses[focused].connected {
                    "Aguardando confirmação do Jogo para carregar as lives."
                } else {
                    "A conta selecionada está desconectada."
                }),
                None => {}
            }
        }
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        if let Some(scope) = selected_scope.as_ref()
            && let Some(result) = catalogs[focused].cached()
            && result.matches_live_scope(account, &statuses[focused])
            && catalogs[focused].fresh_until[0].is_some_and(|until| until > Instant::now()) {
            lives.refresh_twitch_points(&scope.playback(), &result.twitch, Instant::now());
        } else {
            lives.refresh_slot_points(account, &lives.twitch_candidates(account), Instant::now());
        }
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        if crate::chrome_lives::idleterino::enabled() {
            for (i, catalog) in catalogs.iter().enumerate() {
                let current = catalog.scope.as_ref().zip(catalog.cached())
                    .filter(|(_, list)| list.matches_live_scope(i as u8 + 1, &statuses[i])
                        && catalog.fresh_until[0].is_some_and(|until| until > Instant::now()));
                lives.twitch_partners(i as u8 + 1, current.map(|(s, list)| (s.playback(), list.twitch.as_slice())));
            }
            lives.sync_twitch_list();
            lives.tick_twitch_trials();
            lives.update_twitch_rewards();
            lives.refresh_twitch_shop();
            lives.refresh_twitch_overview();
            if lives_selected { lives.refresh_dashboard(); }
        }
        gtk::glib::ControlFlow::Continue
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chrome_restock::live_playback_preference;
    use std::fs;

    fn fixture_pending_selection_during_tick(change_scope: bool, no_work: bool) -> io::Result<()> {
        gtk::init().unwrap();
        let dir = env_fixture("pending-selection-tick")?;
        let mut status = Status::default();
        status.connected = true;
        status.character = Some("Fixture".into());
        status.session = Some(format!("{}:1", std::process::id()));
        status.document_href = Some("https://pokeafk.io/".into());
        status.document_token = Some("doc-old".into());
        let status_path = dir.join("conta-1-status.json");
        fs::write(&status_path, serde_json::to_vec(&status)?)?;
        let host = fs::File::create(dir.join("conta-1.lock"))?;
        host.try_lock()?;
        let session = status.session.as_deref().unwrap();
        let now = UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
        let incoming = LiveDiscoveryResult { id:"fixture".into(), account:1, session:session.into(), expires:u64::MAX,
            document_href:"https://pokeafk.io/".into(), document_token:"doc-old".into(),
            status:LiveDiscoveryStatus::Complete, restored:true,
            twitch:vec!["https://www.twitch.tv/fixturealpha".into()], kick:vec![], viewers:std::collections::BTreeMap::new(),
            platform_captured_at:crate::chrome_restock::LiveCatalogTimes { twitch:Some(now), kick:Some(now), ..Default::default() } };
        let mut catalog = LiveCatalogAccount::default();
        catalog.sync_scope(&dir, LiveListScope::current(1, &status));
        assert!(catalog.merge(incoming));
        let account = Rc::new(Cell::new(1));
        let page = chrome_lives::build(account, Rc::new(|_, _, _| {}), Some(&dir));
        page.set_auto_scope(1, Some(("Fixture", session)));
        catalog.presentation().unwrap().publish(&page);
        fn channel(widget: &gtk::Widget, selected: bool) -> Option<gtk::Button> {
            if widget.has_css_class("lives-channel") && (!selected || widget.has_css_class("selected")) {
                return widget.clone().downcast::<gtk::Button>().ok();
            }
            let mut child = widget.first_child();
            while let Some(node) = child { if let Some(found) = channel(&node, selected) { return Some(found); } child = node.next_sibling(); }
            None
        }
        channel(page.root.upcast_ref(), false).unwrap().emit_clicked();
        assert!(channel(page.root.upcast_ref(), true).is_some(), "fixture must start with a selected channel");
        page.select_account(2);
        page.select_account(1);
        page.set_auto_scope(1, Some(("Fixture", session)));
        assert!(channel(page.root.upcast_ref(), true).is_none(), "selection must be pending");
        if change_scope {
            if !no_work {
            assert!(matches!(catalog.tick_for_selection(&dir, &status, true, true), Some(LiveCatalogEvent::Requested)));
            let ticket = &catalog.work.as_ref().unwrap().ticket;
            let response = serde_json::json!({"id":ticket.id, "account":1, "session":session, "expires":serde_json::to_value(ticket)?["expires"],
                "document_href":"https://pokeafk.io/", "document_token":"doc-old", "status":"complete", "restored":true,
                "twitch":["https://www.twitch.tv/fixturealpha"], "kick":[], "viewers":{}, "platform_captured_at":{"twitch":now,"kick":now}});
            fs::remove_file(dir.join("conta-1-buscar-lives.json"))?;
            fs::write(dir.join("conta-1-buscar-lives-resultado.json"), serde_json::to_vec(&response)?)?;
            }
            let mut changed = status.clone();
            changed.document_token = Some("doc-new".into());
            let payload = serde_json::to_vec(&changed)?;
            TEST_BEFORE_FOCUSED_TICK.with(|hook| hook.replace(Some(Box::new(move |_| fs::write(status_path, payload).unwrap()))));
        } else {
            TEST_BEFORE_FOCUSED_TICK.with(|hook| hook.replace(Some(Box::new(|catalog| {
                catalog.fresh_until[0] = Some(Instant::now() - Duration::from_millis(1));
            }))));
        }
        let (_event, presentation) = catalog.focused_tick_presentation(&dir, &status, !no_work, true);
        if change_scope { assert!(catalog.scope.is_none() && catalog.cached().is_none(), "changed scope must invalidate authority"); }
        if let Some(presentation) = presentation { presentation.publish(&page); }
        assert!(channel(page.root.upcast_ref(), true).is_none(), "history or obsolete scope must never restore pending selection");
        eprintln!("PENDING_SELECTION mode={} restored=false", if change_scope { "scope" } else { "expiry" });
        drop(host);
        fs::remove_dir_all(dir)
    }

    #[test]
    #[ignore = "requires private GTK compositor; synthetic catalog only"]
    fn fixture_pending_selection_not_restored_after_expiry_tick() -> io::Result<()> {
        fixture_pending_selection_during_tick(false, false)
    }

    #[test]
    #[ignore = "requires private GTK compositor; synthetic catalog only"]
    fn fixture_pending_selection_not_restored_after_scope_change_tick() -> io::Result<()> {
        fixture_pending_selection_during_tick(true, false)
    }

    #[test]
    #[ignore = "requires private GTK compositor; synthetic catalog only"]
    fn fixture_pending_selection_not_restored_when_scope_changes_without_work() -> io::Result<()> {
        fixture_pending_selection_during_tick(true, true)
    }

    fn queue_fixture_status(dir: &Path, slot: u8, character: &str) -> io::Result<Status> {
        let mut s = Status::default();
        s.connected = true; s.character = Some(character.into()); s.session = Some(format!("{}:{slot}",std::process::id()));
        s.document_href = Some("https://pokeafk.io/".into()); s.document_token = Some(format!("doc-{slot}"));
        fs::write(dir.join(format!("conta-{slot}-status.json")), serde_json::to_vec(&s)?)?;
        Ok(s)
    }

    fn queue_fixture_cached(dir: &Path, status: &Status) -> LiveCatalogAccount {
        let now = UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
        let mut catalog = LiveCatalogAccount::default();
        catalog.sync_scope(dir, LiveListScope::current(1, status));
        assert!(catalog.merge(LiveDiscoveryResult { id:"fixture".into(), account:1, session:status.session.clone().unwrap(), expires:u64::MAX,
            document_href:"https://pokeafk.io/".into(), document_token:"doc-1".into(),
            status:LiveDiscoveryStatus::Complete, restored:true,
            twitch:vec!["https://www.twitch.tv/fixturealpha".into()], kick:vec![], viewers:Default::default(),
            platform_captured_at:crate::chrome_restock::LiveCatalogTimes { twitch:Some(now), kick:Some(now), ..Default::default() } }));
        catalog
    }

    #[test]
    fn background_auto_resumes_discovery_on_first_free_tick_after_backoff() -> io::Result<()> {
        let dir = env_fixture("background-auto-busy")?;
        let mut status = queue_fixture_status(&dir, 1, "Alpha")?;
        crate::chrome_restock::save_live_playback_preference(&dir, 1, "Alpha", status.session.as_deref().unwrap(), true)?;
        let mut catalog = queue_fixture_cached(&dir, &status);
        let deadlines = catalog.fresh_until;
        let request = dir.join("conta-1-buscar-lives.json");
        catalog.failures = 3;
        catalog.retry();
        assert!(catalog.tick_for_selection(&dir, &status, true, false).is_none());
        assert!(!request.exists(), "a real failure still delays the next request");

        catalog.next_scan = Some(Instant::now());
        status.busy = true;
        fs::write(dir.join("conta-1-status.json"), serde_json::to_vec(&status)?)?;
        assert!(matches!(catalog.tick_for_selection(&dir, &status, true, false), Some(LiveCatalogEvent::Waiting)));
        assert!(!request.exists());
        status.busy = false;
        fs::write(dir.join("conta-1-status.json"), serde_json::to_vec(&status)?)?;
        assert!(matches!(catalog.tick_for_selection(&dir, &status, true, false), Some(LiveCatalogEvent::Requested)),
            "a busy game must not restart an elapsed failure delay");
        assert!(request.exists());
        assert_eq!(catalog.fresh_until, deadlines);
        assert_eq!(catalog.cached().unwrap().twitch, ["https://www.twitch.tv/fixturealpha"]);
        fs::remove_dir_all(dir)
    }

    #[test]
    fn queue_must_not_deliver_snapshot_expired_during_other_slot() -> io::Result<()> {
        let dir=env_fixture("queue-expiry")?;
        let a=queue_fixture_status(&dir,1,"Alpha")?;
        let b=queue_fixture_status(&dir,2,"Beta")?;
        let host=fs::File::create(dir.join("conta-1.lock"))?; host.try_lock()?;
        crate::chrome_restock::save_live_playback_preference(&dir,2,"Beta",b.session.as_deref().unwrap(),true)?;
        let mut catalogs: [LiveCatalogAccount; 4] = std::array::from_fn(|_| Default::default());
        catalogs[0]=queue_fixture_cached(&dir,&a);
        catalogs[0].next_scan=Some(Instant::now()+Duration::from_secs(30));
        catalogs[1].sync_scope(&dir, LiveListScope::current(2,&b));
        let statuses=[a,b,Status::default(),Status::default()];
        tick_catalog_queue(&dir,&mut catalogs,&statuses,0,&mut 0);
        assert!(catalogs[1].work.is_some(), "other slot must actually run");
        catalogs[0].fresh_until[0]=Some(Instant::now()-Duration::from_millis(1));
        let (_,presentation)=catalogs[0].prepare_presentation(&dir);
        let presentation=presentation.expect("presentation after expiry");
        assert!(presentation.result.twitch.is_empty(), "expired snapshot must not authorize pending selection");
        catalogs[1].cancel(&dir);
        drop(host);
        fs::remove_dir_all(dir)
    }

    #[test]
    fn queue_must_not_deliver_snapshot_after_other_slot_changes_scope() -> io::Result<()> {
        let dir=env_fixture("queue-scope")?;
        let a=queue_fixture_status(&dir,1,"Alpha")?;
        let b=queue_fixture_status(&dir,2,"Beta")?;
        let host=fs::File::create(dir.join("conta-1.lock"))?; host.try_lock()?;
        crate::chrome_restock::save_live_playback_preference(&dir,2,"Beta",b.session.as_deref().unwrap(),true)?;
        let mut catalogs: [LiveCatalogAccount; 4] = std::array::from_fn(|_| Default::default());
        catalogs[0]=queue_fixture_cached(&dir,&a);
        catalogs[0].next_scan=Some(Instant::now()+Duration::from_secs(30));
        catalogs[1].sync_scope(&dir, LiveListScope::current(2,&b));
        let statuses=[a.clone(),b,Status::default(),Status::default()];
        tick_catalog_queue(&dir,&mut catalogs,&statuses,0,&mut 0);
        assert!(catalogs[1].work.is_some(), "other slot must actually run");
        let mut changed=a.clone(); changed.document_token=Some("new-doc".into());
        fs::write(dir.join("conta-1-status.json"),serde_json::to_vec(&changed)?)?;
        let (invalidated,presentation)=catalogs[0].prepare_presentation(&dir);
        assert!(invalidated && presentation.is_none(), "old scope snapshot must not be delivered");
        catalogs[1].cancel(&dir);
        drop(host);
        fs::remove_dir_all(dir)
    }

    #[test]
    fn queue_drops_presentation_when_native_host_has_exited() -> io::Result<()> {
        let dir=env_fixture("queue-host-exit")?;
        let a=queue_fixture_status(&dir,1,"Alpha")?;
        let host=fs::File::create(dir.join("conta-1.lock"))?; host.try_lock()?;
        let mut catalog=queue_fixture_cached(&dir,&a);
        drop(host);
        let (invalidated,presentation)=catalog.prepare_presentation(&dir);
        assert!(invalidated && presentation.is_none() && catalog.scope.is_none());
        fs::remove_dir_all(dir)
    }

    #[test]
    fn queue_emission_spends_quota_even_if_cancel_is_contended() -> io::Result<()> {
        let dir=env_fixture("queue-emission")?;
        let a=queue_fixture_status(&dir,1,"Alpha")?;
        let b=queue_fixture_status(&dir,2,"Beta")?;
        let host=fs::File::create(dir.join("conta-1.lock"))?; host.try_lock()?;
        crate::chrome_restock::save_live_playback_preference(&dir,2,"Beta",b.session.as_deref().unwrap(),true)?;
        let mut catalogs: [LiveCatalogAccount; 4] = std::array::from_fn(|_| Default::default());
        catalogs[0].sync_scope(&dir,LiveListScope::current(1,&a));
        catalogs[1].sync_scope(&dir,LiveListScope::current(2,&b));
        let held=Rc::new(RefCell::new(None));
        let h=held.clone(); let status_path=dir.join("conta-1-status.json"); let lock_path=dir.join("conta-1-buscar-lives.lock");
        let mut changed=a.clone(); changed.document_token=Some("new-doc".into());
        let payload=serde_json::to_vec(&changed)?;
        let scope_dir=dir.clone();
        TEST_AFTER_FOCUSED_TICK.with(|hook| hook.replace(Some(Box::new(move |catalog| {
            let file=fs::OpenOptions::new().write(true).open(lock_path).unwrap(); file.try_lock().unwrap();
            h.replace(Some(file)); fs::write(status_path,payload).unwrap();
            catalog.sync_scope(&scope_dir,None);
        }))));
        let statuses=[a,b,Status::default(),Status::default()];
        let (_,event)=tick_catalog_queue(&dir,&mut catalogs,&statuses,0,&mut 0);
        assert!(catalogs[0].pending_cancel.is_some(), "cancellation must actually be contended");
        assert!(matches!(event, Some(LiveCatalogEvent::Requested)), "emission stays observable");
        assert!(!dir.join("conta-2-buscar-lives.json").exists(), "first emitted request must spend this cycle's quota");
        drop(held.borrow_mut().take());
        catalogs[0].finish_cancel(&dir);
        drop(host);
        fs::remove_dir_all(dir)
    }

    fn fixture_late_expiry_after_other_slot(requested: bool, check_manual: bool) -> io::Result<()> {
        gtk::init().unwrap();
        let dir = env_fixture("late-expiry-open-lives")?;
        let a = queue_fixture_status(&dir, 1, "Alpha")?;
        let b = queue_fixture_status(&dir, 2, "Beta")?;
        let host = fs::File::create(dir.join("conta-1.lock"))?;
        host.try_lock()?;
        crate::chrome_restock::save_live_playback_preference(&dir, 2, "Beta", b.session.as_deref().unwrap(), true)?;
        let mut catalogs: [LiveCatalogAccount; 4] = std::array::from_fn(|_| Default::default());
        catalogs[0] = queue_fixture_cached(&dir, &a);
        if !requested { catalogs[0].next_scan = Some(Instant::now() + Duration::from_secs(30)); }
        catalogs[1].sync_scope(&dir, LiveListScope::current(2, &b));
        let account = Rc::new(Cell::new(1));
        let page = chrome_lives::build(account, Rc::new(|_, _, _| {}), Some(&dir));
        page.set_auto_scope(1, Some(("Alpha", a.session.as_deref().unwrap())));
        catalogs[0].presentation().unwrap().publish(&page);
        fn row(widget: &gtk::Widget) -> Option<gtk::Button> {
            if widget.has_css_class("lives-channel") { return widget.clone().downcast::<gtk::Button>().ok(); }
            let mut child = widget.first_child();
            while let Some(node) = child { if let Some(found) = row(&node) { return Some(found); } child = node.next_sibling(); }
            None
        }
        let initial_row = row(page.root.upcast_ref()).expect("GTK list must already be present");
        initial_row.emit_clicked();
        assert!(initial_row.has_css_class("selected"), "synthetic selection must exist before expiry");
        if !requested {
            page.select_account(2);
            page.select_account(1);
            catalogs[0].presentation().unwrap().publish(&page);
            page.set_auto_scope(1, Some(("Alpha", a.session.as_deref().unwrap())));
            assert!(!row(page.root.upcast_ref()).unwrap().has_css_class("selected"), "choice must remain pending before late expiry");
        }
        TEST_AFTER_FOCUSED_TICK.with(|hook| hook.replace(Some(Box::new(|catalog| {
            catalog.fresh_until[0] = Some(Instant::now() - Duration::from_millis(1));
        }))));
        let statuses = [a, b, Status::default(), Status::default()];
        let (_, event) = tick_catalog_queue(&dir, &mut catalogs, &statuses, 0, &mut 0);
        if requested {
            assert!(matches!(event, Some(LiveCatalogEvent::Requested)));
            assert!(catalogs[1].work.is_none(), "quota prevents second request");
        } else {
            assert!(event.is_none());
            assert!(catalogs[1].work.is_some(), "other slot actually ran");
        }
        let now = Instant::now();
        assert!(catalogs[0].should_publish_catalog(false, event.as_ref(), now), "late expiry must trigger publication with Lives already open");
        let (invalidated, presentation) = catalogs[0].prepare_presentation(&dir);
        assert!(!invalidated);
        let presentation = presentation.expect("late expiry presentation");
        assert!(presentation.result.twitch.is_empty(), "expired data cannot authorize restoration");
        assert!(presentation.stale[0].is_some(), "history must remain visible");
        presentation.publish(&page);
        let stale = row(page.root.upcast_ref()).expect("historical row remains visible");
        assert_eq!(stale.has_css_class("selected"), requested, "expiry preserves an active selection but must not restore one");
        if check_manual {
            stale.emit_clicked();
            assert!(stale.has_css_class("selected"), "explicit manual selection remains available");
        }
        catalogs[0].cancel(&dir); catalogs[1].cancel(&dir);
        drop(host);
        fs::remove_dir_all(dir)
    }

    #[test]
    #[ignore = "requires private GTK compositor; synthetic catalog only"]
    fn fixture_late_expiry_with_no_event_publishes_history() -> io::Result<()> {
        fixture_late_expiry_after_other_slot(false, false)
    }

    #[test]
    #[ignore = "requires private GTK compositor; synthetic catalog only"]
    fn fixture_late_expiry_with_requested_event_publishes_history() -> io::Result<()> {
        fixture_late_expiry_after_other_slot(true, false)
    }

    #[test]
    #[ignore = "requires private GTK compositor; synthetic catalog only"]
    fn fixture_historical_row_remains_manually_selectable() -> io::Result<()> {
        fixture_late_expiry_after_other_slot(false, true)
    }

    #[test]
    fn feed_survives_the_game_refresh_but_neither_source_can_renew_an_old_capture() {
        let now = UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
        let incoming: LiveDiscoveryResult = serde_json::from_value(serde_json::json!({
            "id":"feedv1-test", "account":1, "session":"1:1", "expires":now / 1000 + 45,
            "document_href":"https://pokeafk.io/", "document_token":"doc",
            "status":"complete", "restored":true,
            "twitch":["https://www.twitch.tv/alpha"], "kick":["https://kick.com/beta"],
            "platform_captured_at":{"twitch":now-121_000, "kick":now-100_000, "feed":now-121_000}
        })).unwrap();
        let mut catalog = LiveCatalogAccount::default();
        assert!(catalog.merge(incoming.clone()));
        let [Some(twitch), Some(kick)] = catalog.fresh_until else { panic!("both platforms must be fresh") };
        assert_eq!(twitch.duration_since(kick), Duration::from_secs(39));
        assert!(!catalog.merge(incoming.clone()));
        assert_eq!(catalog.fresh_until, [Some(twitch), Some(kick)]);
        assert!(catalog.expire_at(kick));
        let result = catalog.cached_at(kick).unwrap();
        assert_eq!(result.twitch.len(), 1);
        assert!(result.kick.is_empty());
        assert!(catalog.expire_at(twitch));
        assert!(catalog.cached_at(twitch).unwrap().twitch.is_empty());
        assert!(!catalog.merge(incoming.clone()));
        let mut legacy = incoming;
        legacy.platform_captured_at.feed = None;
        let mut old = LiveCatalogAccount::default();
        assert!(old.merge(legacy));
        assert_eq!(old.fresh_until[0], None, "legacy panel proof expired after 120 seconds");
    }

    #[test]
    fn presentation_expires_only_one_platform_before_snapshot() {
        let now = UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
        let mut catalog = LiveCatalogAccount::default();
        let incoming = LiveDiscoveryResult {
            id: "fixture".into(), account: 1, session: "1:1".into(), expires: u64::MAX,
            document_href: "https://pokeafk.io/".into(), document_token: "doc".into(),
            status: LiveDiscoveryStatus::Complete, restored: true,
            twitch: vec!["https://www.twitch.tv/fixturealpha".into()],
            kick: vec!["https://kick.com/fixturebeta".into()],
            viewers: std::collections::BTreeMap::new(),
            platform_captured_at: crate::chrome_restock::LiveCatalogTimes { twitch: Some(now), kick: Some(now), ..Default::default() },
        };
        assert!(catalog.merge(incoming));
        let boundary = Instant::now();
        catalog.fresh_until[0] = Some(boundary);
        catalog.fresh_until[1] = Some(boundary + Duration::from_nanos(1));
        assert!(catalog.should_publish_catalog(false, None, boundary));
        assert_eq!(catalog.fresh_until[0], Some(boundary), "decision must not consume expiry before publication");
        assert!(catalog.presentation_at(boundary).is_none());
        assert!(catalog.expire_at(boundary));
        let view = catalog.presentation_at(boundary).unwrap();
        assert!(view.result.twitch.is_empty(), "expired Twitch cannot authorize restoration");
        assert_eq!(view.result.kick, ["https://kick.com/fixturebeta"]);
        assert_eq!(view.stale[0].as_deref(), Some(["https://www.twitch.tv/fixturealpha".to_string()].as_slice()));
        assert!(view.stale[1].is_none(), "fresh Kick must remain current");
        assert!(view.result.status != LiveDiscoveryStatus::Complete);
    }

    #[test]
    #[ignore = "requires private GTK compositor; synthetic accounts only"]
    fn fixture_account_picker_real_row_activation() {
        gtk::init().unwrap();
        let dir=std::env::temp_dir().join(format!("fixture-picker-{}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let current=Rc::new(Cell::new(1));
        let toolbar=Rc::new(Toolbar { dir, account:current.clone(), agenda:gtk::Box::new(gtk::Orientation::Horizontal,0),
            purchase:ScheduleReadout::new(false), sale:ScheduleReadout::new(true), error:chrome_pages::ErrorToast::new() });
        let lives=chrome_lives::build(current.clone(),Rc::new(|_,_,_|{}),None);
        let events=Rc::new(RefCell::new(Vec::new()));
        let callback={let lives=lives.clone(); let events=events.clone(); Rc::new(move |slot| {
            let before=events.borrow().len(); let changed=lives.select_account(slot); events.borrow_mut().push((slot,changed,before));
        })};
        let picker=AccountPicker::new(&toolbar,callback);
        let window=gtk::Window::builder().default_width(400).default_height(250).child(&picker.button).build();window.present();
        let wait=|ms| {let l=gtk::glib::MainLoop::new(None,false);let q=l.clone();gtk::glib::timeout_add_local_once(Duration::from_millis(ms),move||q.quit());l.run();};
        wait(200);
        let popover=picker.button.popover().unwrap();
        let revealer=popover.child().unwrap().downcast::<gtk::Revealer>().unwrap();
        let scroll=revealer.child().unwrap().downcast::<gtk::ScrolledWindow>().unwrap();
        let viewport=scroll.child().unwrap().downcast::<gtk::Viewport>().unwrap();
        let list=viewport.child().unwrap().downcast::<gtk::ListBox>().unwrap();
        for (slot,expected) in [(2,true),(2,false),(1,true)] {
            popover.popup();wait(250);assert!(revealer.reveals_child());
            let row=list.row_at_index(i32::from(slot)-1).unwrap();
            list.emit_by_name::<()>("row-activated",&[&row]);wait(200);
            assert_eq!(current.get(),slot);
            assert_eq!(events.borrow().last().map(|(s,c,_)|(*s,*c)),Some((slot,expected)));
        }
        eprintln!("PICKER_REAL_ACTIVATE events={:?} final_current={}",events.borrow(),current.get());
        window.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a private Wayland compositor with layer shell"]
    fn lives_login_uses_the_existing_pointer_barrier() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-layer-login-{}", std::process::id()));
        crate::private_dir(&dir).unwrap();
        let app = gtk::Application::new(None::<&str>, gtk::gio::ApplicationFlags::NON_UNIQUE);
        app.register(gtk::gio::Cancellable::NONE).unwrap();
        let game = gtk::ApplicationWindow::new(&app);
        game.set_decorated(false);
        let game_clicks = Rc::new(Cell::new(0));
        let page_clicks = Rc::new(Cell::new(0));
        let login_clicks = Rc::new(Cell::new(0));
        let page_window = page_surface(&app, "fixture-lives", true, Layer::Top);
        let log_window = page_surface(&app, "fixture-log", false, Layer::Overlay);
        let login_window = lives_login_surface(&app, &page_window);
        let provider = gtk::CssProvider::new();
        provider.load_from_data(".login-fixture { background-color: #a81218; } .page-fixture { background-color: #003d77; } .fixture-edge { background-color: #e7cb40; }");
        gtk::style_context_add_provider_for_display(
            &gtk::prelude::WidgetExt::display(&login_window), &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        login_window.add_css_class("login-fixture");
        page_window.add_css_class("page-fixture");
        let fixture_edge = |edge: Edge, height: i32| {
            let window = gtk::ApplicationWindow::new(&app);
            window.init_layer_shell();
            window.set_layer(Layer::Top);
            window.set_anchor(edge, true);
            window.set_anchor(Edge::Left, true);
            window.set_anchor(Edge::Right, true);
            window.set_exclusive_zone(height);
            let area = gtk::DrawingArea::new();
            area.set_height_request(height);
            window.set_child(Some(&area));
            window.add_css_class("fixture-edge");
            window.present();
            window
        };
        let top = fixture_edge(Edge::Top, 64);
        let bottom = fixture_edge(Edge::Bottom, 32);
        for (window, count) in [(&game, &game_clicks), (&page_window, &page_clicks), (&login_window, &login_clicks)] {
            let click = gtk::GestureClick::new();
            click.set_propagation_phase(gtk::PropagationPhase::Capture);
            let count = count.clone();
            click.connect_pressed(move |_, _, _, _| count.set(count.get() + 1));
            window.add_controller(click);
        }
        let entry = gtk::Entry::new();
        entry.set_width_request(200);
        entry.set_halign(gtk::Align::Center);
        entry.set_valign(gtk::Align::Center);
        login_window.set_child(Some(&entry));
        let pages = gtk::Stack::new();
        pages.add_named(&gtk::Label::new(Some("Lives")), Some("lives"));
        page_window.set_child(Some(&pages));
        let mut surfaces = vec![page_window.clone()];
        #[cfg(feature = "dev-logs")]
        surfaces.push(log_window.clone());
        if std::env::var_os("POKEHUB_TEST_LOGIN_UNREGISTERED").is_none() {
            surfaces.push(login_window.clone());
        }
        PageInput::watch(
            &dir,
            surfaces,
            #[cfg(feature = "dev-logs")]
            &pages,
        ).unwrap();
        let pointer = OpenOptions::new().write(true).open(dir.join("ponteiro.lock")).unwrap();
        let access = crate::chrome_dashboard::overlay_access(&dir).unwrap();
        let until = |stage: &str, predicate: &dyn Fn() -> bool| {
            let end = Instant::now() + Duration::from_secs(3);
            while !predicate() && Instant::now() < end {
                while gtk::glib::MainContext::default().pending() {
                    gtk::glib::MainContext::default().iteration(false);
                }
                thread::sleep(Duration::from_millis(5));
            }
            assert!(predicate(), "{stage}: game={}, login={}, page={}x{}, drawer={}x{} default={:?}", game_clicks.get(), login_clicks.get(), page_window.width(), page_window.height(), login_window.width(), login_window.height(), login_window.default_size());
        };
        let access_yielded = || match access.try_lock() {
            Ok(()) => { access.unlock().unwrap(); true }
            Err(std::fs::TryLockError::WouldBlock) => false,
            Err(std::fs::TryLockError::Error(error)) => panic!("overlay lock: {error}"),
        };
        game.present();
        page_window.present();
        login_window.present();
        until("map and acquire", &|| game.is_mapped() && page_window.is_mapped() && login_window.is_mapped() && !access_yielded());
        let width: i32 = std::env::var("POKEHUB_TEST_OUTPUT_WIDTH").unwrap().parse().unwrap();
        until("drawer geometry", &|| page_window.width() == width && page_window.height() == 804);
        until("drawer width settled", &|| login_window.width() == 540.min(width - 32));
        assert_eq!(login_window.width(), 540.min(width - 32), "drawer width must follow the output");
        assert_eq!(login_window.height(), 804, "drawer height must stay between reserved bars");

        let click_fixture = |target: &str| {
            let path = std::env::var_os("POKEHUB_TEST_LOGIN_POINTER").unwrap();
            let driver = RefCell::new(Command::new(path).arg(target).spawn().unwrap());
            let result = Cell::new(None);
            until("pointer driver completed", &|| {
                if result.get().is_none() {
                    result.set(driver.borrow_mut().try_wait().unwrap());
                }
                result.get().is_some()
            });
            assert!(result.get().unwrap().success());
        };
        let pointer_fixture = std::env::var_os("POKEHUB_TEST_LOGIN_POINTER").is_some();
        let mut keyboard = pointer_fixture.then(|| Command::new("/usr/bin/wtype").args(["-s", "12000"]).spawn().unwrap());
        if pointer_fixture {
            until("fixture keyboard ready", &|| game.is_active() || page_window.is_active() || login_window.is_active());
            let painted = Rc::new(Cell::new(false));
            let frame_clock = login_window.surface().unwrap().frame_clock();
            let id = frame_clock.connect_after_paint({
                let painted = painted.clone();
                move |_| painted.set(true)
            });
            login_window.surface().unwrap().queue_render();
            until("layers painted before mouse test", &|| painted.get());
            frame_clock.disconnect(id);
            let display = gtk::prelude::WidgetExt::display(&login_window);
            display.sync();
            let image = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap()).join("before-click.png");
            assert!(Command::new("/usr/bin/grim").arg(image).status().unwrap().success());
            eprintln!("fixture sizes: login={}x{} page={}x{} game={}x{}",
                login_window.width(), login_window.height(), page_window.width(), page_window.height(),
                game.width(), game.height());
            click_fixture("page");
            until("click outside drawer", &|| page_clicks.get() == 1);
            assert_eq!(login_clicks.get(), 0, "outside click must not hit the drawer");
            until("page focused outside drawer", &|| page_window.is_active());
            assert!(Command::new("/usr/bin/wtype").arg("fora").status().unwrap().success());
            let quiet = gtk::glib::MainLoop::new(None, false);
            let stop = quiet.clone();
            gtk::glib::timeout_add_local_once(Duration::from_millis(100), move || stop.quit());
            quiet.run();
            assert!(entry.text().is_empty(), "keyboard input outside drawer must not reach login");
            click_fixture("drawer");
            until("click on login", &|| login_clicks.get() == 1);
            eprintln!("focus after drawer click: active={} focus={:?} entry_focus={} page_active={} game_active={}", login_window.is_active(), gtk::prelude::GtkWindowExt::focus(&login_window).map(|w| w.type_().name().to_string()), entry.has_focus(), page_window.is_active(), game.is_active());
            until("login entry focused", &|| login_window.is_active() && gtk::prelude::GtkWindowExt::focus(&login_window).is_some_and(|focus|
                focus == entry.clone().upcast::<gtk::Widget>() || focus.is_ancestor(&entry)));
            assert!(Command::new("/usr/bin/wtype").arg("teste").status().unwrap().success());
            until("login entry receives keyboard", &|| entry.text() == "teste");
            eprintln!("outside click reached page; drawer received keyboard text after focus");
            assert_eq!(game_clicks.get(), 0);
        }

        pointer.lock().unwrap();
        assert!(!access_yielded(), "click must wait for the painted input-region changes");
        until("input barrier yielded", &access_yielded);
        if pointer_fixture {
            access.lock().unwrap();
            click_fixture("drawer");
            until("click on game", &|| game_clicks.get() == 1);
            assert_eq!(login_clicks.get(), 1, "a game click must not reach the login");
            eprintln!("pointer delivered to game only after the overlay lock was released");
            access.unlock().unwrap();
        }
        pointer.unlock().unwrap();
        until("input restored", &|| login_window.is_mapped() && !access_yielded());

        if std::env::var_os("POKEHUB_TEST_DRAWER_RESIZE").is_some() {
            let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap());
            let socket = fs::read_dir(&runtime).unwrap().map(|entry| entry.unwrap().path())
                .find(|path| path.file_name().unwrap().to_string_lossy().starts_with("sway-ipc.")).unwrap();
            for next in [400, width] {
                let status = Command::new(std::env::var_os("POKEHUB_TEST_SWAYMSG").unwrap())
                    .arg("-s").arg(&socket).args(["output", "HEADLESS-1", "resolution", &format!("{next}x900")])
                    .status().unwrap();
                assert!(status.success());
                until("drawer follows output resize", &|| page_window.width() == next && login_window.width() == 540.min(next - 32));
                assert_eq!(login_window.height(), 804);
                let image = runtime.join(format!("resize-{next}.png"));
                assert!(Command::new("/usr/bin/grim").arg(image).status().unwrap().success());
                eprintln!("live resize: page={} drawer={}x{}", page_window.width(), login_window.width(), login_window.height());
            }
        }

        login_window.set_visible(false);
        assert!(!login_window.is_mapped());
        assert!(!login_window.is_active(), "closed drawer cannot retain focus");
        page_window.set_visible(false);
        until("login closed", &access_yielded);
        until("focus returns to game", &|| game.is_active());
        eprintln!("closed drawer released focus to game");
        if let Some(keyboard) = keyboard.as_mut() { let _ = keyboard.kill(); let _ = keyboard.wait(); }
        for window in [login_window, page_window, log_window, game, top, bottom] {
            window.close();
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn schedule_counts_down_in_hours_minutes_and_seconds() {
        let now = 100;
        for (seconds, display) in [
            (1, "00:00:01"),
            (59, "00:00:59"),
            (60, "00:01:00"),
            (1021, "00:17:01"),
            (3599, "00:59:59"),
            (3600, "01:00:00"),
            (5400, "01:30:00"),
            (168 * 3600, "168:00:00"),
        ] {
            assert_eq!(schedule_time(false, Some(now + seconds), now), display);
        }
        assert_eq!(schedule_time(false, Some(now), now), "Agora");
        assert_eq!(schedule_time(false, Some(now - 1), now), "Agora");
        assert_eq!(schedule_time(false, None, now), "Sem horário");
        assert_eq!(schedule_time(true, Some(600), now), "Pausada");
    }

    #[test]
    fn download_reports_only_real_percentages() {
        let progress = |received_bytes, total_bytes| DownloadProgress {
            received_bytes,
            total_bytes,
        };
        assert_eq!(progress(123, Some(1000)).percent(), Some(12));
        assert_eq!(progress(124, Some(100)).percent(), Some(100));
        assert_eq!(progress(u64::MAX - 1, Some(u64::MAX)).percent(), Some(99));
        assert_eq!(progress(4, None).percent(), None);
        assert_eq!(progress(0, Some(0)).percent(), None);
    }

    #[test]
    fn lives_discards_connected_status_after_native_host_stops() -> io::Result<()> {
        let dir = env_fixture("live-host-stopped")?;
        let file = dir.join("conta-1-status.json");
        let mut status = Status::default();
        status.connected = true;
        status.character = Some("Atlas".into());
        status.session = Some(format!("{}:1", std::process::id()));
        status.document_href = Some("https://pokeafk.io/".into());
        status.document_token = Some("doc-1".into());
        fs::write(&file, serde_json::to_vec(&status)?)?;
        let owner = fs::File::create(dir.join("conta-1.lock"))?;
        owner.try_lock()?;

        let mut catalog = LiveCatalogAccount::default();
        assert!(catalog.sync_scope(&dir, LiveListScope::current(1, &load_lives_status(&dir, 1))));
        assert!(matches!(
            catalog.tick(&dir, &status, true),
            Some(LiveCatalogEvent::Requested)
        ));
        drop(owner);
        assert!(load_status(&dir, 1).connected, "the status file outlives its writer");
        let current = LiveListScope::current(1, &load_lives_status(&dir, 1));
        assert!(catalog.sync_scope(&dir, current));
        assert!(catalog.scope.is_none());
        assert!(catalog.work.is_none());
        assert!(!dir.join("conta-1-buscar-lives.json").exists());
        fs::remove_dir_all(dir)
    }

    #[test]
    fn live_list_is_bound_to_account_session_and_document() {
        let mut status = Status::default();
        status.connected = true;
        status.character = Some("Trainer".into());
        status.session = Some("100:1".into());
        status.document_href = Some("https://pokeafk.io/".into());
        status.document_token = Some("document-1".into());
        let scope = LiveListScope::current(1, &status).unwrap();
        assert_eq!(scope, LiveListScope::current(1, &status).unwrap());
        assert_ne!(scope, LiveListScope::current(2, &status).unwrap());
        let mut changed_session = status.clone();
        changed_session.session = Some("100:2".into());
        assert_ne!(scope, LiveListScope::current(1, &changed_session).unwrap());
        let mut changed_character = status.clone();
        changed_character.character = Some("Other".into());
        assert_ne!(scope, LiveListScope::current(1, &changed_character).unwrap());
        let mut changed_document = status.clone();
        changed_document.document_token = Some("document-2".into());
        assert_ne!(scope, LiveListScope::current(1, &changed_document).unwrap());
        let mut missing_document = status.clone();
        missing_document.document_token = None;
        assert!(LiveListScope::current(1, &missing_document).is_none());
        let mut disconnected = status;
        disconnected.connected = false;
        assert!(LiveListScope::current(1, &disconnected).is_none());
    }

    #[test]
    #[ignore = "requires private GTK display"]
    fn fixture_expiry_is_presented_separately_from_current_channels() -> io::Result<()> {
        gtk::init().unwrap();
        let dir = env_fixture("catalog-presentation")?;
        let mut status = Status::default();
        status.connected = true;
        status.character = Some("fixture".into());
        status.session = Some("100:1".into());
        status.document_href = Some("https://pokeafk.io/".into());
        status.document_token = Some("doc-1".into());
        fs::write(dir.join("conta-1-status.json"), serde_json::to_vec(&status)?)?;
        let mut catalog = LiveCatalogAccount::default();
        catalog.sync_scope(&dir, LiveListScope::current(1, &status));
        let now = UNIX_EPOCH.elapsed().unwrap().as_millis() as u64 - 5_000;
        let item = LiveDiscoveryResult { id:"fixture-1".into(), account:1, session:"100:1".into(), expires:u64::MAX,
            document_href:"https://pokeafk.io/".into(), document_token:"doc-1".into(),
            status:LiveDiscoveryStatus::Complete, restored:true,
            twitch:vec!["https://www.twitch.tv/alpha".into()], kick:vec!["https://kick.com/beta".into()],
            viewers:std::collections::BTreeMap::from([("https://www.twitch.tv/alpha".to_string(), 300), ("https://kick.com/beta".to_string(), 13)]),
            platform_captured_at:crate::chrome_restock::LiveCatalogTimes { twitch:Some(now), kick:Some(now), ..Default::default() } };
        let page = chrome_lives::build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
        window.present();
        let publish = |catalog: &LiveCatalogAccount| {
            let result = catalog.cached().unwrap();
            page.update_catalog_with_history(&result.twitch, &result.kick, &catalog.display_viewers,
                result.status == LiveDiscoveryStatus::Complete,
                catalog.stale_platform(0).map(|(_, urls)| urls), catalog.stale_platform(1).map(|(_, urls)| urls));
        };
        let text_count = |text: &str| {
            fn count(widget: &gtk::Widget, text: &str) -> usize {
                let mut result = usize::from(widget.clone().downcast::<gtk::Label>().is_ok_and(|label| label.text() == text));
                let mut child = widget.first_child();
                while let Some(node) = child { result += count(&node, text); child = node.next_sibling(); }
                result
            }
            count(page.root.upcast_ref(), text)
        };
        assert!(catalog.merge(item.clone()));
        publish(&catalog);
        assert_eq!(text_count("Lista desatualizada"), 0);
        catalog.fresh_until[0] = Some(Instant::now() - Duration::from_secs(1));
        assert!(matches!(catalog.tick(&dir, &status, false), Some(LiveCatalogEvent::Updated)));
        publish(&catalog);
        assert_eq!(text_count("Lista desatualizada"), 0);
        assert_eq!(text_count("alpha"), 1, "last-known Twitch is displayed");
        assert!(catalog.cached().unwrap().twitch.is_empty());
        assert_eq!(catalog.cached().unwrap().kick, ["https://kick.com/beta"]);
        assert_eq!(catalog.display_viewers.get("https://www.twitch.tv/alpha"), Some(&300));
        assert!(!catalog.cached().unwrap().viewers.contains_key("https://www.twitch.tv/alpha"), "retained metrics are presentation only");
        catalog.next_scan = None;
        assert!(matches!(catalog.tick(&dir, &status, true), Some(LiveCatalogEvent::Requested)));
        let ticket = catalog.work.as_ref().unwrap().ticket.clone();
        let response = serde_json::json!({"id":ticket.id, "account":1, "session":"100:1",
            "expires":serde_json::to_value(&ticket)?["expires"], "document_href":"https://pokeafk.io/", "document_token":"doc-1",
            "status":"unknown", "restored":true, "twitch":[], "kick":[], "viewers":{},
            "platform_captured_at":{"twitch":now + 1}});
        fs::remove_file(dir.join("conta-1-buscar-lives.json"))?;
        fs::write(dir.join("conta-1-buscar-lives-resultado.json"), serde_json::to_vec(&response)?)?;
        assert!(matches!(catalog.tick(&dir, &status, true), Some(LiveCatalogEvent::Updated)));
        publish(&catalog);
        assert_eq!(text_count("Lista desatualizada"), 0, "confirmed empty replaces stale presentation");
        assert_eq!(text_count("alpha"), 0);
        assert!(!catalog.display_viewers.contains_key("https://www.twitch.tv/alpha"));
        assert_eq!(catalog.display_viewers.get("https://kick.com/beta"), Some(&13));
        assert!(catalog.sync_scope(&dir, None));
        page.reset(1);
        assert_eq!(text_count("Lista desatualizada"), 0);
        eprintln!("CATALOG_UI expiry_silent=ok current_kick=preserved bridge_empty=cleared scope=cleared");
        window.close();
        fs::remove_dir_all(dir)
    }

    #[test]
    fn fixture_stale_platform_is_separate_from_current_catalog() -> io::Result<()> {
        let dir = env_fixture("catalog-display-green")?;
        let mut status = Status::default();
        status.connected = true;
        status.character = Some("fixture".into());
        status.session = Some("100:1".into());
        status.document_href = Some("https://pokeafk.io/".into());
        status.document_token = Some("doc-1".into());
        let mut catalog = LiveCatalogAccount::default();
        catalog.sync_scope(&dir, LiveListScope::current(1, &status));
        let now = UNIX_EPOCH.elapsed().unwrap().as_millis() as u64 - 5_000;
        let item = LiveDiscoveryResult { id:"fixture-1".into(), account:1, session:"100:1".into(), expires:u64::MAX,
            document_href:"https://pokeafk.io/".into(), document_token:"doc-1".into(),
            status:LiveDiscoveryStatus::Complete, restored:true,
            twitch:vec!["https://www.twitch.tv/alpha".into()], kick:vec!["https://kick.com/beta".into()],
            viewers:std::collections::BTreeMap::from([("https://www.twitch.tv/alpha".into(), 7)]),
            platform_captured_at:crate::chrome_restock::LiveCatalogTimes { twitch:Some(now), kick:Some(now), ..Default::default() } };
        assert!(catalog.merge(item.clone()));
        #[cfg(feature = "lives-media")]
        {
            assert!(std::mem::take(&mut catalog.new_twitch_feed));
            assert!(!catalog.merge(item.clone()));
            assert!(!catalog.new_twitch_feed, "replaying a feed cannot extend the online observation");
        }
        catalog.fresh_until[0] = Some(Instant::now() - Duration::from_secs(1));
        assert!(matches!(catalog.tick(&dir, &status, false), Some(LiveCatalogEvent::Updated)));
        let current = catalog.cached().unwrap();
        assert_ne!(current.status, LiveDiscoveryStatus::Complete);
        assert!(current.twitch.is_empty(), "expired rows must not remain current");
        assert!(!current.viewers.contains_key("https://www.twitch.tv/alpha"));
        assert_eq!(current.kick, ["https://kick.com/beta"]);
        assert_eq!(catalog.stale_platform(0), Some((now, ["https://www.twitch.tv/alpha".to_string()].as_slice())));
        assert!(catalog.stale_platform(1).is_none(), "fresh Kick must not be presented as stale");
        assert!(!catalog.merge(item.clone()), "same observation must not refresh timestamps");
        assert_eq!(catalog.stale_platform(0).unwrap().0, now);
        catalog.retry();
        assert_eq!(catalog.stale_platform(0).unwrap().0, now, "a failure must not erase or refresh the last observation");
        catalog.failures = 0;
        catalog.next_scan = Some(Instant::now() + Duration::from_secs(30));
        catalog.prepare_reentry();
        assert!(catalog.next_scan.is_none(), "a stale presentation must not prevent eligible refresh");
        let mut empty = item;
        empty.status = LiveDiscoveryStatus::Unknown;
        empty.twitch.clear(); empty.kick.clear(); empty.viewers.clear();
        empty.platform_captured_at.twitch = Some(now + 1);
        empty.platform_captured_at.kick = None;
        assert!(catalog.merge(empty.clone()));
        assert!(catalog.stale_platform(0).is_none(), "new verified empty list replaces stale Twitch");
        assert!(catalog.cached().unwrap().twitch.is_empty());
        assert_eq!(catalog.cached().unwrap().kick, ["https://kick.com/beta"]);
        catalog.fresh_until = [Some(Instant::now() - Duration::from_secs(1)); 2];
        assert!(matches!(catalog.tick(&dir, &status, false), Some(LiveCatalogEvent::Updated)));
        assert_eq!(catalog.stale_platform(0), Some((now + 1, [].as_slice())));
        assert_eq!(catalog.stale_platform(1), Some((now, ["https://kick.com/beta".to_string()].as_slice())));
        assert_ne!(catalog.cached().unwrap().status, LiveDiscoveryStatus::Complete);
        let mut recovered = empty;
        recovered.status = LiveDiscoveryStatus::Complete;
        recovered.kick = vec!["https://kick.com/beta".into()];
        recovered.platform_captured_at.twitch = Some(now + 2);
        recovered.platform_captured_at.kick = Some(now + 2);
        assert!(catalog.merge(recovered), "a new response must recover without reentry");
        assert_eq!(catalog.cached().unwrap().status, LiveDiscoveryStatus::Complete);
        assert!(catalog.stale_platform(0).is_none() && catalog.stale_platform(1).is_none());
        eprintln!("CATALOG_BOTH_EXPIRE recovered_without_reentry=true");
        assert!(catalog.sync_scope(&dir, None));
        assert!(catalog.cached().is_none() && catalog.stale_platform(0).is_none() && catalog.stale_platform(1).is_none());
        eprintln!("CATALOG_HISTORY twitch=expired kick=fresh repeated=no_renew empty=replaced scope=cleared");
        fs::remove_dir_all(dir)
    }

    #[test]
    fn fixture_timeout_keeps_ambiguous_result() -> io::Result<()> {
        for case in ["document", "expiry"] {
            let dir = env_fixture("catalog-timeout-ambiguous")?;
            let mut status = Status::default(); status.connected = true; status.character = Some("fixture".into());
            status.session = Some("100:1".into()); status.document_href = Some("https://pokeafk.io/".into()); status.document_token = Some("doc-1".into());
            fs::write(dir.join("conta-1-status.json"), serde_json::to_vec(&status)?)?;
            let mut catalog = LiveCatalogAccount::default(); catalog.sync_scope(&dir, LiveListScope::current(1, &status));
            assert!(matches!(catalog.tick(&dir, &status, true), Some(LiveCatalogEvent::Requested)));
            let ticket = catalog.work.as_ref().unwrap().ticket.clone();
            let expires = serde_json::to_value(&ticket)?["expires"].as_u64().unwrap() + u64::from(case == "expiry");
            let result = serde_json::json!({"id":ticket.id,"account":1,"session":"100:1","expires":expires,
                "document_href":"https://pokeafk.io/","document_token":if case == "document" {"doc-2"} else {"doc-1"},
                "status":"complete","restored":true,"twitch":[],"kick":[],"viewers":{},"platform_captured_at":{}});
            let path=dir.join("conta-1-buscar-lives-resultado.json"); fs::write(&path,serde_json::to_vec(&result)?)?;
            let before=fs::read(&path)?; catalog.work.as_mut().unwrap().started=Instant::now()-Duration::from_secs(41);
            assert!(matches!(catalog.tick(&dir,&status, true),Some(LiveCatalogEvent::Failed(_))));
            assert_eq!(fs::read(&path)?,before); assert!(catalog.pending_cancel.is_some());
            assert!(!dir.join("conta-1-buscar-lives-cancelamento.json").exists());
            fs::remove_dir_all(dir)?;
        }
        Ok(())
    }

    #[test]
    fn fixture_scope_change_retries_cancel_after_contention() -> io::Result<()> {
        let dir = env_fixture("catalog-scope-contention")?;
        let mut status = Status::default(); status.connected = true; status.character = Some("fixture".into());
        status.session = Some("100:1".into()); status.document_href = Some("https://pokeafk.io/".into()); status.document_token = Some("doc-1".into());
        fs::write(dir.join("conta-1-status.json"), serde_json::to_vec(&status)?)?;
        let mut catalog = LiveCatalogAccount::default(); catalog.sync_scope(&dir, LiveListScope::current(1, &status));
        assert!(matches!(catalog.tick(&dir, &status, true), Some(LiveCatalogEvent::Requested)));
        let original = catalog.work.as_ref().unwrap().ticket.id.clone();
        let lock = fs::File::options().write(true).open(dir.join("conta-1-buscar-lives.lock"))?; lock.lock()?;
        let mut next = status.clone(); next.document_token = Some("doc-2".into());
        assert!(catalog.sync_scope(&dir, LiveListScope::current(1, &next)));
        fs::write(dir.join("conta-1-status.json"), serde_json::to_vec(&next)?)?;
        assert!(matches!(catalog.tick(&dir, &next, true), Some(LiveCatalogEvent::Waiting)));
        drop(lock);
        catalog.next_cancel_retry = Some(Instant::now());
        assert!(matches!(catalog.tick(&dir, &next, true), Some(LiveCatalogEvent::Requested)));
        assert_ne!(catalog.work.as_ref().unwrap().ticket.id, original);
        let cancelled: String = serde_json::from_slice(&fs::read(dir.join("conta-1-buscar-lives-cancelamento.json"))?)?;
        assert_eq!(cancelled, original);
        fs::remove_dir_all(dir)
    }

    #[test]
    fn fixture_pending_cancel_does_not_starve_other_account() -> io::Result<()> {
        let dir=env_fixture("catalog-cancel-fairness")?;
        let mut a=Status::default(); a.connected=true; a.character=Some("fixture-a".into()); a.session=Some("100:1".into()); a.document_href=Some("https://pokeafk.io/".into()); a.document_token=Some("doc-a".into());
        let mut b=a.clone(); b.character=Some("fixture-b".into()); b.session=Some("100:2".into()); b.document_token=Some("doc-b".into());
        fs::write(dir.join("conta-1-status.json"),serde_json::to_vec(&a)?)?; fs::write(dir.join("conta-2-status.json"),serde_json::to_vec(&b)?)?;
        let mut catalogs=[LiveCatalogAccount::default(),LiveCatalogAccount::default()];
        catalogs[0].sync_scope(&dir,LiveListScope::current(1,&a)); catalogs[1].sync_scope(&dir,LiveListScope::current(2,&b));
        assert!(matches!(catalogs[0].tick(&dir,&a, true),Some(LiveCatalogEvent::Requested)));
        let mailbox=fs::File::options().write(true).open(dir.join("conta-1-buscar-lives.lock"))?; mailbox.lock()?;
        catalogs[0].cancel(&dir); assert!(catalogs[0].pending_cancel.is_some()); assert!(live_catalog_can_request(&catalogs));
        assert!(matches!(catalogs[1].tick(&dir,&b, true),Some(LiveCatalogEvent::Requested)));
        assert!(catalogs[0].pending_cancel.is_some()); drop(mailbox); catalogs[0].next_cancel_retry = Some(Instant::now()); assert!(catalogs[0].finish_cancel(&dir));
        fs::remove_dir_all(dir)
    }

    #[test]
    fn fixture_failed_consume_does_not_starve_another_account() -> io::Result<()> {
        let dir = env_fixture("catalog-fairness")?;
        let mut a = Status::default(); a.connected = true; a.character = Some("fixture-a".into()); a.session = Some("100:1".into());
        a.document_href = Some("https://pokeafk.io/".into()); a.document_token = Some("doc-a".into());
        let mut b = a.clone(); b.character = Some("fixture-b".into()); b.session = Some("100:2".into()); b.document_token = Some("doc-b".into());
        fs::write(dir.join("conta-1-status.json"), serde_json::to_vec(&a)?)?;
        fs::write(dir.join("conta-2-status.json"), serde_json::to_vec(&b)?)?;
        let mut catalogs = [LiveCatalogAccount::default(), LiveCatalogAccount::default()];
        catalogs[0].sync_scope(&dir, LiveListScope::current(1, &a));
        catalogs[1].sync_scope(&dir, LiveListScope::current(2, &b));
        assert!(matches!(catalogs[0].tick(&dir, &a, true), Some(LiveCatalogEvent::Requested)));
        let ticket = catalogs[0].work.as_ref().unwrap().ticket.clone();
        let result = serde_json::json!({"id":ticket.id,"account":1,"session":"100:1","expires":serde_json::to_value(&ticket)?["expires"],
            "document_href":"https://pokeafk.io/","document_token":"doc-a","status":"complete","restored":true,
            "twitch":[],"kick":[],"viewers":{},"platform_captured_at":{}});
        fs::remove_file(dir.join("conta-1-buscar-lives.json"))?;
        let path=dir.join("conta-1-buscar-lives-resultado.json"); fs::write(&path,serde_json::to_vec(&result)?)?;
        let terminal=dir.join("conta-1-buscar-lives-concluido.json"); let broken=terminal.with_extension(format!("{}.new",std::process::id())); fs::create_dir(&broken)?;
        catalogs[0].work.as_mut().unwrap().started=Instant::now()-Duration::from_secs(41);
        assert!(matches!(catalogs[0].tick(&dir,&a, true),Some(LiveCatalogEvent::Waiting)));
        assert!(path.exists());
        catalogs[0].deferred_poll = Some(Instant::now());
        assert!(matches!(catalogs[0].tick(&dir,&a, true),Some(LiveCatalogEvent::Waiting)));
        assert!(path.exists());
        assert!(live_catalog_can_request(&catalogs), "a stalled account must not monopolize the global queue");
        let seat=fs::File::options().write(true).create(true).truncate(false).open(dir.join("seat-job.lock"))?; seat.lock()?;
        assert!(matches!(catalogs[1].tick(&dir,&b, true),Some(LiveCatalogEvent::Waiting)));
        assert!(catalogs[1].work.is_none()); drop(seat);
        assert!(matches!(catalogs[1].tick(&dir,&b, true),Some(LiveCatalogEvent::Requested)));
        assert!(path.exists() && catalogs[0].work.is_some());
        fs::remove_dir(&broken)?;
        catalogs[0].deferred_poll = Some(Instant::now());
        catalogs[0].tick(&dir,&a, false);
        assert!(!path.exists() && catalogs[0].work.is_none(), "A must consume its original result after recovery");
        assert!(catalogs[1].work.is_some(), "recovering A must not replace B");
        fs::remove_dir_all(dir)
    }

    #[test]
    fn fixture_tick_retains_result_on_failed_consume() -> io::Result<()> {
        let dir = env_fixture("catalog-consume-error")?;
        let mut status = Status::default();
        status.connected = true; status.character = Some("fixture".into()); status.session = Some("100:1".into());
        status.document_href = Some("https://pokeafk.io/".into()); status.document_token = Some("doc-1".into());
        fs::write(dir.join("conta-1-status.json"), serde_json::to_vec(&status)?)?;
        let mut catalog = LiveCatalogAccount::default(); catalog.sync_scope(&dir, LiveListScope::current(1, &status));
        assert!(matches!(catalog.tick(&dir, &status, true), Some(LiveCatalogEvent::Requested)));
        let ticket = catalog.work.as_ref().unwrap().ticket.clone();
        let now = UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
        let result = serde_json::json!({"id":ticket.id, "account":1, "session":"100:1", "expires":serde_json::to_value(&ticket)?["expires"],
            "document_href":"https://pokeafk.io/", "document_token":"doc-1", "status":"complete", "restored":true,
            "twitch":["https://www.twitch.tv/alpha"], "kick":[], "viewers":{}, "platform_captured_at":{"twitch":now}});
        fs::remove_file(dir.join("conta-1-buscar-lives.json"))?;
        let result_path = dir.join("conta-1-buscar-lives-resultado.json");
        fs::write(&result_path, serde_json::to_vec(&result)?)?;
        let terminal = dir.join("conta-1-buscar-lives-concluido.json");
        let broken = terminal.with_extension(format!("{}.new", std::process::id())); fs::create_dir(&broken)?;
        catalog.tick(&dir, &status, true);
        assert!(catalog.work.is_some(), "failed consumption must retain the in-flight ticket");
        assert!(result_path.exists(), "failed consumption must not delete the result");
        assert!(!dir.join("conta-1-buscar-lives-cancelamento.json").exists());
        fs::remove_dir(&broken)?;
        catalog.deferred_poll = Some(Instant::now());
        assert!(matches!(catalog.tick(&dir, &status, true), Some(LiveCatalogEvent::Updated)));
        assert!(!result_path.exists());
        fs::remove_dir_all(dir)
    }

    #[test]
    fn fixture_timeout_retries_when_selected_scope_is_healthy() -> io::Result<()> {
        let dir = env_fixture("catalog-retry-control")?;
        let mut status = Status::default();
        status.connected = true;
        status.character = Some("fixture".into());
        status.session = Some("100:1".into());
        status.document_href = Some("https://pokeafk.io/".into());
        status.document_token = Some("doc-1".into());
        fs::write(dir.join("conta-1-status.json"), serde_json::to_vec(&status)?)?;
        let mut catalog = LiveCatalogAccount::default();
        catalog.sync_scope(&dir, LiveListScope::current(1, &status));
        assert!(matches!(catalog.tick(&dir, &status, true), Some(LiveCatalogEvent::Requested)));
        let due = Some(Instant::now() + Duration::from_secs(30));
        catalog.next_scan = due;
        catalog.prepare_reentry();
        assert!(catalog.work.is_some() && catalog.next_scan == due, "reentry must not duplicate an in-flight request");
        catalog.work.as_mut().unwrap().started = Instant::now() - Duration::from_secs(41);
        assert!(matches!(catalog.tick(&dir, &status, true), Some(LiveCatalogEvent::Failed(_))));
        assert!(catalog.work.is_none());
        assert!(catalog.next_scan.is_some_and(|next| next > Instant::now()));
        let backoff = catalog.next_scan;
        catalog.prepare_reentry();
        assert_eq!(catalog.next_scan, backoff, "reentry must respect failure backoff");
        catalog.next_scan = Some(Instant::now() - Duration::from_millis(1));
        assert!(matches!(catalog.tick(&dir, &status, true), Some(LiveCatalogEvent::Requested)), "selected healthy account must request again after backoff");
        eprintln!("RETRY timeout=failed delay=scheduled selected_healthy=requested_again");
        let ticket = catalog.work.as_ref().unwrap().ticket.clone();
        let failure = serde_json::json!({"id":ticket.id, "account":1, "session":"100:1",
            "expires":serde_json::to_value(&ticket)?["expires"], "document_href":"", "document_token":"",
            "status":"failed", "restored":false, "twitch":[], "kick":[], "viewers":{}, "platform_captured_at":{} });
        fs::remove_file(dir.join("conta-1-buscar-lives.json"))?;
        fs::write(dir.join("conta-1-buscar-lives-resultado.json"), serde_json::to_vec(&failure)?)?;
        assert!(matches!(catalog.tick(&dir, &status, true), Some(LiveCatalogEvent::Failed("Não foi possível ler os canais."))));
        assert!(catalog.next_scan.is_some_and(|next| next > Instant::now()));
        catalog.next_scan = Some(Instant::now() - Duration::from_millis(1));
        assert!(matches!(catalog.tick(&dir, &status, true), Some(LiveCatalogEvent::Requested)));
        let retry = catalog.work.as_ref().unwrap().ticket.clone();
        assert_ne!(ticket.id, retry.id);
        let now = UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
        let complete = serde_json::json!({"id":retry.id, "account":1, "session":"100:1",
            "expires":serde_json::to_value(&retry)?["expires"], "document_href":"https://pokeafk.io/", "document_token":"doc-1",
            "status":"complete", "restored":true, "twitch":["https://www.twitch.tv/alpha"], "kick":["https://kick.com/beta"],
            "viewers":{}, "platform_captured_at":{"twitch":now,"kick":now}});
        fs::remove_file(dir.join("conta-1-buscar-lives.json"))?;
        fs::write(dir.join("conta-1-buscar-lives-resultado.json"), serde_json::to_vec(&complete)?)?;
        assert!(matches!(catalog.tick(&dir, &status, true), Some(LiveCatalogEvent::Updated)));
        let result = catalog.cached().unwrap();
        assert_eq!(result.status, LiveDiscoveryStatus::Complete);
        assert_eq!(result.twitch, ["https://www.twitch.tv/alpha"]);
        assert_eq!(result.kick, ["https://kick.com/beta"]);
        let scheduled_refresh = catalog.next_scan;
        catalog.prepare_reentry();
        assert_eq!(catalog.next_scan, scheduled_refresh, "a complete fresh cache keeps its normal refresh schedule");
        eprintln!("RETRY failed_response=failed delay=scheduled fresh_response=accepted complete_reentry=no_duplicate");
        catalog.next_scan = None;
        assert!(matches!(catalog.tick(&dir, &status, true), Some(LiveCatalogEvent::Requested)));
        let old_ticket = catalog.work.as_ref().unwrap().ticket.clone();
        let mut next_status = status.clone();
        next_status.document_token = Some("doc-2".into());
        assert!(catalog.sync_scope(&dir, LiveListScope::current(1, &next_status)));
        assert!(catalog.cached().is_none() && catalog.stale_platform(0).is_none());
        fs::write(dir.join("conta-1-status.json"), serde_json::to_vec(&next_status)?)?;
        assert!(matches!(catalog.tick(&dir, &next_status, true), Some(LiveCatalogEvent::Requested)));
        let current_ticket = catalog.work.as_ref().unwrap().ticket.clone();
        assert_ne!(old_ticket.id, current_ticket.id);
        let late = serde_json::json!({"id":old_ticket.id, "account":1, "session":"100:1",
            "expires":serde_json::to_value(&old_ticket)?["expires"], "document_href":"https://pokeafk.io/", "document_token":"doc-1",
            "status":"complete", "restored":true, "twitch":["https://www.twitch.tv/stale"], "kick":[],
            "viewers":{}, "platform_captured_at":{"twitch":now,"kick":now}});
        fs::write(dir.join("conta-1-buscar-lives-resultado.json"), serde_json::to_vec(&late)?)?;
        assert!(catalog.tick(&dir, &next_status, true).is_none());
        assert!(catalog.work.is_some() && catalog.cached().is_none() && catalog.stale_platform(0).is_none(),
            "a late result from the previous document must not populate either cache");
        eprintln!("RETRY document_changed=cleared late_response=rejected");
        catalog.work.as_mut().unwrap().started = Instant::now() - Duration::from_secs(41);
        assert!(matches!(catalog.tick(&dir, &next_status, true), Some(LiveCatalogEvent::Failed(_))));
        assert!(dir.join("conta-1-buscar-lives-resultado.json").exists());
        let stale = fs::read(dir.join("conta-1-buscar-lives-resultado.json"))?;
        catalog.next_scan = Some(Instant::now() - Duration::from_millis(1));
        assert!(matches!(catalog.tick(&dir, &next_status, true), Some(LiveCatalogEvent::Requested)));
        assert!(!dir.join("conta-1-buscar-lives-resultado.json").exists(), "proven old result is consumed before retry");
        assert!(!stale.is_empty());
        let retry = catalog.work.as_ref().unwrap().ticket.clone();
        let current = serde_json::json!({"id":retry.id, "account":1, "session":"100:1",
            "expires":serde_json::to_value(&retry)?["expires"], "document_href":"https://pokeafk.io/", "document_token":"doc-2",
            "status":"complete", "restored":true, "twitch":["https://www.twitch.tv/current"], "kick":[],
            "viewers":{}, "platform_captured_at":{"twitch":now,"kick":now}});
        fs::remove_file(dir.join("conta-1-buscar-lives.json"))?;
        fs::write(dir.join("conta-1-buscar-lives-resultado.json"), serde_json::to_vec(&current)?)?;
        assert!(matches!(catalog.tick(&dir, &next_status, true), Some(LiveCatalogEvent::Updated)));
        assert_eq!(catalog.cached().unwrap().twitch, ["https://www.twitch.tv/current"]);
        eprintln!("RETRY late_result=consumed retry=requested current_scope=accepted");
        assert!(catalog.sync_scope(&dir, None));
        assert!(catalog.cached().is_none(), "disconnection discards cached result");
        fs::remove_dir_all(dir)
    }

    #[test]
    fn partial_catalog_replaces_verified_platform_without_renewing_unknown() -> io::Result<()> {
        let dir = env_fixture("live-catalog-partial-freshness")?;
        let mut status = Status::default();
        status.connected = true;
        status.character = Some("Atlas".into());
        status.session = Some("100:1".into());
        status.document_href = Some("https://pokeafk.io/".into());
        status.document_token = Some("document-1".into());
        fs::write(dir.join("conta-1-status.json"), serde_json::to_vec(&status)?)?;
        let mut catalog = LiveCatalogAccount::default();
        catalog.sync_scope(&dir, LiveListScope::current(1, &status));
        let now = UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
        let deliver = |catalog: &mut LiveCatalogAccount, twitch: Vec<&str>, kick: Vec<&str>, state: &str, times: serde_json::Value| -> io::Result<()> {
            catalog.next_scan = None;
            assert!(matches!(catalog.tick(&dir, &status, true), Some(LiveCatalogEvent::Requested)));
            let ticket = &catalog.work.as_ref().unwrap().ticket;
            let result = serde_json::json!({ "id":ticket.id, "account":1, "session":"100:1", "expires":serde_json::to_value(ticket)?["expires"],
                "document_href":"https://pokeafk.io/", "document_token":"document-1", "status":state, "restored":true,
                "twitch":twitch, "kick":kick, "viewers":{}, "platform_captured_at":times });
            fs::remove_file(dir.join("conta-1-buscar-lives.json"))?;
            fs::write(dir.join("conta-1-buscar-lives-resultado.json"), serde_json::to_vec(&result)?)?;
            assert!(matches!(catalog.tick(&dir, &status, true), Some(LiveCatalogEvent::Updated)));
            Ok(())
        };
        deliver(&mut catalog, vec!["https://www.twitch.tv/alpha", "https://www.twitch.tv/beta"], vec!["https://kick.com/gamma"], "complete", serde_json::json!({"twitch":now-10, "kick":now-10}))?;
        deliver(&mut catalog, vec!["https://www.twitch.tv/alpha"], vec![], "unknown", serde_json::json!({"twitch":now-1}))?;
        assert_eq!(catalog.cached().unwrap().twitch, ["https://www.twitch.tv/alpha"], "a newer verified Twitch list can remove beta");
        assert_eq!(catalog.cached().unwrap().kick, ["https://kick.com/gamma"], "an unknown Kick result preserves its prior observation");
        let old = catalog.cached().unwrap().clone();
        let deadlines = catalog.fresh_until;
        assert!(!catalog.merge(old.clone()), "repeated observations must not renew either platform");
        assert_eq!(catalog.fresh_until, deadlines);
        deliver(&mut catalog, vec![], vec![], "unknown", serde_json::json!({"twitch":now}))?;
        assert!(catalog.cached().unwrap().twitch.is_empty(), "verified empty Twitch must remove stale channels");
        assert_eq!(catalog.cached().unwrap().kick, ["https://kick.com/gamma"]);
        catalog.fresh_until[1] = Some(Instant::now() - Duration::from_millis(1));
        assert!(matches!(catalog.tick(&dir, &status, false), Some(LiveCatalogEvent::Updated)), "expiry must publish without another result");
        assert!(catalog.cached().unwrap().twitch.is_empty());
        assert!(catalog.cached().unwrap().kick.is_empty());
        assert!(!catalog.merge(old), "expired data cannot be revived by repeating the old feed");
        assert!(catalog.cached().unwrap().kick.is_empty());
        assert_eq!(catalog.scope, LiveListScope::current(1, &status), "expiry must not reset account scope");
        fs::remove_dir_all(dir)
    }

    #[test]
    fn catalog_follows_its_own_account_and_document_independently_of_auto() -> io::Result<()> {
        let dir = env_fixture("live-catalog-accounts")?;
        let write_status = |slot, trainer, session, document| -> io::Result<Status> {
            let mut status = Status::default();
            status.connected = true;
            status.character = Some(trainer);
            status.session = Some(session);
            status.document_href = Some("https://pokeafk.io/".into());
            status.document_token = Some(document);
            fs::write(dir.join(format!("conta-{slot}-status.json")), serde_json::to_vec(&status)?)?;
            Ok(status)
        };
        let atlas = write_status(1, "Atlas".into(), "100:1".into(), "document-1".into())?;
        let boreal = write_status(2, "Boreal".into(), "200:1".into(), "document-2".into())?;
        let first = dir.join("conta-1-buscar-lives.json");
        let second = dir.join("conta-2-buscar-lives.json");
        let mut one = LiveCatalogAccount::default();
        let mut two = LiveCatalogAccount::default();
        one.sync_scope(&dir, LiveListScope::current(1, &atlas));
        two.sync_scope(&dir, LiveListScope::current(2, &boreal));

        assert!(!live_playback_preference(&dir, 1, "Atlas"));
        assert!(matches!(one.tick(&dir, &atlas, true), Some(LiveCatalogEvent::Requested)));
        assert!(first.is_file());
        assert!(two.tick(&dir, &boreal, live_catalog_can_request(std::slice::from_ref(&one))).is_none());
        assert!(!second.exists());

        let ticket = one.work.as_ref().unwrap().ticket.clone();
        let complete = serde_json::json!({
            "id": ticket.id, "account": 1, "session": "100:1",
            "expires": serde_json::to_value(&ticket)?["expires"],
            "document_href": "https://pokeafk.io/", "document_token": "document-1",
            "status": "complete", "restored": true, "twitch": ["https://www.twitch.tv/atlas"],
            "kick": [], "viewers": {}, "platform_captured_at": {"twitch": UNIX_EPOCH.elapsed().unwrap().as_millis() as u64, "kick": UNIX_EPOCH.elapsed().unwrap().as_millis() as u64}
        });
        fs::remove_file(&first)?;
        fs::write(dir.join("conta-1-buscar-lives-resultado.json"), serde_json::to_vec(&complete)?)?;
        assert!(matches!(one.tick(&dir, &atlas, true), Some(LiveCatalogEvent::Updated)));
        assert_eq!(one.cached.as_ref().unwrap().1.twitch, ["https://www.twitch.tv/atlas"]);
        assert!(two.cached.is_none());
        one.next_scan = None;
        assert!(matches!(one.tick(&dir, &atlas, true), Some(LiveCatalogEvent::Requested)));
        let mut unknown = complete;
        unknown["id"] = serde_json::json!(one.work.as_ref().unwrap().ticket.id);
        unknown["expires"] = serde_json::to_value(&one.work.as_ref().unwrap().ticket)?["expires"].clone();
        unknown["status"] = serde_json::json!("unknown");
        unknown["twitch"] = serde_json::json!([]);
        unknown["platform_captured_at"] = serde_json::json!({});
        fs::remove_file(&first)?;
        fs::write(dir.join("conta-1-buscar-lives-resultado.json"), serde_json::to_vec(&unknown)?)?;
        let collected_at = one.cached.as_ref().unwrap().0;
        assert!(one.tick(&dir, &atlas, true).is_none());
        assert_eq!(one.cached.as_ref().unwrap().0, collected_at);
        assert_eq!(one.cached().unwrap().twitch, ["https://www.twitch.tv/atlas"]);
        assert!(matches!(two.tick(&dir, &boreal, true), Some(LiveCatalogEvent::Requested)));
        assert!(second.is_file());

        let reloaded = write_status(1, "Atlas".into(), "100:1".into(), "new-document".into())?;
        assert!(one.sync_scope(&dir, LiveListScope::current(1, &reloaded)));
        assert!(one.cached.is_none());
        assert!(matches!(one.tick(&dir, &reloaded, true), Some(LiveCatalogEvent::Requested)));
        assert!(first.is_file());
        let current = one.work.as_ref().unwrap().ticket.id.clone();
        crate::chrome_restock::save_live_playback_preference(&dir, 1, "Atlas", "100:1", true)?;
        assert!(one.tick(&dir, &reloaded, true).is_none());
        crate::chrome_restock::save_live_playback_preference(&dir, 1, "Atlas", "100:1", false)?;
        assert!(one.tick(&dir, &reloaded, true).is_none());
        assert_eq!(one.work.as_ref().unwrap().ticket.id, current);
        assert!(first.is_file());
        assert!(second.is_file());

        assert!(two.sync_scope(&dir, None));
        assert!(!second.exists());
        fs::remove_dir_all(dir)
    }

    #[test]
    fn catalog_rejects_changed_scope_before_request_without_backoff() -> io::Result<()> {
        let dir = env_fixture("live-catalog-admission-race")?;
        let path = dir.join("conta-2-status.json");
        let mut b = Status::default();
        b.connected = true;
        b.character = Some("Boreal".into());
        b.session = Some("200:1".into());
        b.document_href = Some("https://pokeafk.io/".into());
        b.document_token = Some("doc-b".into());
        fs::write(&path, serde_json::to_vec(&b)?)?;
        crate::chrome_restock::save_live_playback_preference(&dir, 2, "Boreal", "200:1", true)?;
        let mut catalog = LiveCatalogAccount::default();
        catalog.sync_scope(&dir, LiveListScope::current(2, &b));
        let mut other = b.clone();
        other.character = Some("Outro".into());
        other.session = Some("200:2".into());
        other.document_token = Some("doc-other".into());
        fs::write(&path, serde_json::to_vec(&other)?)?;
        let result = catalog.tick_for_selection(&dir, &b, true, false);
        assert!(!matches!(result, Some(LiveCatalogEvent::Requested)), "stale Boreal scope must not request Outro");
        assert!(!dir.join("conta-2-buscar-lives.json").exists());
        assert_eq!(catalog.failures, 0);
        assert!(catalog.next_scan.is_none());
        assert!(catalog.sync_scope(&dir, LiveListScope::current(2, &other)));
        assert!(catalog.tick_for_selection(&dir, &other, true, false).is_none());
        assert!(!dir.join("conta-2-buscar-lives.json").exists());
        assert!(matches!(catalog.tick_for_selection(&dir, &other, true, true), Some(LiveCatalogEvent::Requested)));
        catalog.cancel(&dir);
        crate::chrome_restock::save_live_playback_preference(&dir, 2, "Outro", "200:2", true)?;
        assert!(matches!(catalog.tick_for_selection(&dir, &other, true, false), Some(LiveCatalogEvent::Requested)));
        catalog.cancel(&dir);
        fs::remove_dir_all(dir)
    }

    #[test]
    fn catalog_checks_each_scope_field_at_admission() -> io::Result<()> {
        let dir = env_fixture("live-catalog-scope-fields")?;
        let path = dir.join("conta-2-status.json");
        let mut b = Status::default();
        b.connected = true;
        b.character = Some("Boreal".into());
        b.session = Some("200:1".into());
        b.document_href = Some("https://pokeafk.io/".into());
        b.document_token = Some("doc-b".into());
        fs::write(&path, serde_json::to_vec(&b)?)?;
        crate::chrome_restock::save_live_playback_preference(&dir, 2, "Boreal", "200:1", true)?;
        for field in ["character", "session", "href", "token"] {
            let mut catalog = LiveCatalogAccount::default();
            catalog.sync_scope(&dir, LiveListScope::current(2, &b));
            let mut changed = b.clone();
            match field {
                "character" => changed.character = Some("Outro".into()),
                "session" => changed.session = Some("200:2".into()),
                "href" => changed.document_href = Some("https://pokeafk.io/other".into()),
                "token" => changed.document_token = Some("doc-other".into()),
                _ => unreachable!(),
            }
            fs::write(&path, serde_json::to_vec(&changed)?)?;
            assert!(matches!(catalog.tick_for_selection(&dir, &b, true, false), Some(LiveCatalogEvent::Waiting)), "{field}");
            assert!(!dir.join("conta-2-buscar-lives.json").exists(), "{field}");
            assert!(catalog.next_scan.is_none() && catalog.failures == 0, "{field}");
        }
        fs::remove_dir_all(dir)
    }

    #[test]
    fn catalog_admits_focused_or_background_auto_and_finishes_pending() -> io::Result<()> {
        let dir = env_fixture("live-catalog-selection-gate")?;
        let write_status = |slot, character: &str, session: &str, document: &str| -> io::Result<Status> {
            let mut status = Status::default();
            status.connected = true;
            status.character = Some(character.into());
            status.session = Some(session.into());
            status.document_href = Some("https://pokeafk.io/".into());
            status.document_token = Some(document.into());
            fs::write(dir.join(format!("conta-{slot}-status.json")), serde_json::to_vec(&status)?)?;
            Ok(status)
        };
        let a = write_status(1, "Atlas", "100:1", "document-1")?;
        let b = write_status(2, "Boreal", "200:1", "document-2")?;
        let mut catalogs: [LiveCatalogAccount; 2] = std::array::from_fn(|_| Default::default());
        for (index, status) in [&a, &b].into_iter().enumerate() {
            catalogs[index].sync_scope(&dir, LiveListScope::current(index as u8 + 1, status));
        }
        let request_a = dir.join("conta-1-buscar-lives.json");
        let request_b = dir.join("conta-2-buscar-lives.json");
        assert!(!live_playback_preference(&dir, 1, "Atlas"));
        assert!(!live_playback_preference(&dir, 2, "Boreal"));
        assert!(matches!(catalogs[0].tick_for_selection(&dir, &a, true, true), Some(LiveCatalogEvent::Requested)));
        let available = live_catalog_can_request(&catalogs);
        assert!(catalogs[1].tick_for_selection(&dir, &b, available, false).is_none());
        assert!(!request_b.exists());
        let finish = |slot: u8, catalog: &LiveCatalogAccount, session: &str, document: &str| -> io::Result<()> {
            let ticket = &catalog.work.as_ref().unwrap().ticket;
            let response = serde_json::json!({
                "id": ticket.id, "account": slot, "session": session,
                "expires": serde_json::to_value(ticket)?["expires"],
                "document_href": "https://pokeafk.io/", "document_token": document,
                "status": "complete", "restored": true,
                "twitch": ["https://www.twitch.tv/example"], "kick": [], "viewers": {},
                "platform_captured_at": {"twitch": UNIX_EPOCH.elapsed().unwrap().as_millis() as u64, "kick": UNIX_EPOCH.elapsed().unwrap().as_millis() as u64}
            });
            fs::remove_file(dir.join(format!("conta-{slot}-buscar-lives.json")))?;
            fs::write(dir.join(format!("conta-{slot}-buscar-lives-resultado.json")), serde_json::to_vec(&response)?)
        };
        finish(1, &catalogs[0], "100:1", "document-1")?;
        assert!(matches!(catalogs[0].tick_for_selection(&dir, &a, true, true), Some(LiveCatalogEvent::Updated)));
        let available = live_catalog_can_request(&catalogs);
        assert!(catalogs[1].tick_for_selection(&dir, &b, available, false).is_none());
        assert!(!request_b.exists());
        fs::write(dir.join("conta-2-lives-playback.json"), br#"{"account":2,"character":"Outro","enabled":true}"#)?;
        assert!(catalogs[1].tick_for_selection(&dir, &b, true, false).is_none());
        assert!(!request_b.exists(), "another character's preference cannot admit the request");
        crate::chrome_restock::save_live_playback_preference(&dir, 2, "Boreal", "200:1", true)?;
        assert!(!live_playback_preference(&dir, 2, "Outro"));
        assert!(matches!(catalogs[1].tick_for_selection(&dir, &b, true, false), Some(LiveCatalogEvent::Requested)));
        assert!(request_b.exists());
        crate::chrome_restock::save_live_playback_preference(&dir, 2, "Boreal", "200:1", false)?;
        finish(2, &catalogs[1], "200:1", "document-2")?;
        assert!(matches!(catalogs[1].tick_for_selection(&dir, &b, false, false), Some(LiveCatalogEvent::Updated)));
        assert_eq!(catalogs[1].cached().unwrap().twitch, ["https://www.twitch.tv/example"]);
        catalogs[1].next_scan = None;
        assert!(catalogs[1].tick_for_selection(&dir, &b, true, false).is_none());
        assert!(!request_b.exists());
        assert!(matches!(catalogs[1].tick_for_selection(&dir, &b, true, true), Some(LiveCatalogEvent::Requested)));
        assert!(request_b.exists());
        assert!(catalogs[1].tick_for_selection(&dir, &b, false, false).is_none());
        assert!(catalogs[1].work.is_some(), "changing focus must not discard pending work");
        finish(2, &catalogs[1], "200:1", "document-2")?;
        assert!(matches!(catalogs[1].tick_for_selection(&dir, &b, false, false), None | Some(LiveCatalogEvent::Updated)));
        assert!(catalogs[1].work.is_none(), "the response must be consumed after losing focus");
        assert!(!dir.join("conta-2-buscar-lives-resultado.json").exists());
        catalogs[1].next_scan = None;
        assert!(catalogs[1].tick_for_selection(&dir, &b, true, false).is_none());
        assert!(!request_a.exists() && !request_b.exists());
        fs::remove_dir_all(dir)
    }

    #[cfg(feature = "lives-media")]
    #[test]
    fn auto_surface_is_closed_without_fixture() {
        assert!(!auto_surface_supported());
    }

    #[test]
    fn auto_driver_uses_real_catalog_and_persisted_account_preference() -> Result<(), Box<dyn std::error::Error>> {
        use crate::chrome_lives_auto::{Auto, Channel, Platform, Player, Scope, SessionConfirmation, Snapshot, StartError};
        #[derive(Default)]
        struct Fake { starts: Vec<(u8, String)>, closes: Vec<(u8, String)> }
        impl Player for Fake {
            type Handle = (u8, String);
            type Error = io::Error;
            fn start(&mut self, scope: &Scope, channel: &Channel) -> Result<Self::Handle, StartError<Self::Error>> {
                let handle = (scope.account, channel.url.clone());
                self.starts.push(handle.clone());
                Ok(handle)
            }
            fn close(&mut self, handle: &mut Self::Handle) -> io::Result<()> {
                self.closes.push(handle.clone());
                Ok(())
            }
        }
        // Platform eligibility remains a fixture; discovery supplies the bounded confirmation.
        fn snapshot(dir: &Path, account: u8, catalog: &LiveCatalogAccount, now: u64) -> Option<Snapshot> {
            let status = load_status(dir, account);
            let current = LiveListScope::current(account, &status)?;
            if catalog.scope.as_ref() != Some(&current) { return None; }
            let (_, result) = catalog.cached.as_ref()?;
            if !result.matches_live_scope(account, &status) { return None; }
            let instant = Instant::now();
            let valid_until = |index: usize| {
                let remaining = catalog.fresh_until[index]?.checked_duration_since(instant)?;
                now.checked_add(u64::try_from(remaining.as_millis()).ok()?)
            };
            let scope = Scope { account, character: current.character, session: current.session,
                document_href: current.href, document_token: current.token };
            let channels = [(Platform::Twitch, &result.twitch), (Platform::Kick, &result.kick)]
                .into_iter().flat_map(|(platform, urls)| urls.iter().map(move |url| Channel { platform, url: url.clone() })).collect();
            let confirmation = |platform| Some(SessionConfirmation {
                scope: scope.clone(), platform, valid_until: now + 60_000,
            });
            Some(Snapshot { preference_enabled: live_playback_preference(dir, account, &scope.character),
                current: scope.clone(), catalog_scope: scope.clone(),
                twitch_catalog_valid_until: valid_until(0), kick_catalog_valid_until: valid_until(1),
                twitch_session: confirmation(Platform::Twitch), kick_session: confirmation(Platform::Kick), channels, manual: None })
        }
        fn status(dir: &Path, account: u8, name: &str, session: &str, document: &str) -> io::Result<Status> {
            let mut s = Status::default();
            s.connected = true; s.character = Some(name.into()); s.session = Some(session.into());
            s.document_href = Some("https://pokeafk.io/".into()); s.document_token = Some(document.into());
            fs::write(dir.join(format!("conta-{account}-status.json")), serde_json::to_vec(&s)?)?;
            Ok(s)
        }
        fn fetch_fixture(dir: &Path, account: u8, s: &Status, catalog: &mut LiveCatalogAccount) -> io::Result<()> {
            catalog.sync_scope(dir, LiveListScope::current(account, s));
            assert!(matches!(catalog.tick(dir, s, true), Some(LiveCatalogEvent::Requested)));
            let ticket = &catalog.work.as_ref().unwrap().ticket;
            let result = serde_json::json!({ "id":ticket.id, "account":account, "session":s.session,
                "expires":serde_json::to_value(ticket)?["expires"], "document_href":s.document_href, "document_token":s.document_token,
                "status":"complete", "restored":true,
                "twitch":["https://www.twitch.tv/a", "https://www.twitch.tv/b", "https://www.twitch.tv/c"],
                "kick":["https://kick.com/a", "https://kick.com/b", "https://kick.com/c"], "viewers":{},
                "platform_captured_at":{"twitch":UNIX_EPOCH.elapsed().unwrap().as_millis() as u64,"kick":UNIX_EPOCH.elapsed().unwrap().as_millis() as u64} });
            fs::remove_file(dir.join(format!("conta-{account}-buscar-lives.json")))?;
            fs::write(dir.join(format!("conta-{account}-buscar-lives-resultado.json")), serde_json::to_vec(&result)?)?;
            assert!(matches!(catalog.tick(dir, s, true), Some(LiveCatalogEvent::Updated)));
            Ok(())
        }
        let dir = env_fixture("auto-driver")?;
        let now = UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
        let first = status(&dir, 1, "Atlas", "100:1", "doc-1")?;
        let second = status(&dir, 2, "Boreal", "200:1", "doc-2")?;
        crate::chrome_restock::save_live_playback_preference(&dir, 1, "Atlas", "100:1", true)?;
        crate::chrome_restock::save_live_playback_preference(&dir, 2, "Boreal", "200:1", true)?;
        let mut catalogs: [LiveCatalogAccount; 2] = std::array::from_fn(|_| Default::default());
        fetch_fixture(&dir, 1, &first, &mut catalogs[0])?;
        fetch_fixture(&dir, 2, &second, &mut catalogs[1])?;
        assert!(snapshot(&dir, 2, &catalogs[0], now).is_none());
        let mut other_session = first.clone();
        other_session.session = Some("100:2".into());
        fs::write(dir.join("conta-1-status.json"), serde_json::to_vec(&other_session)?)?;
        assert!(snapshot(&dir, 1, &catalogs[0], now).is_none());
        fs::write(dir.join("conta-1-status.json"), serde_json::to_vec(&first)?)?;
        let mut auto = Auto::new(Fake::default());
        for account in 1..=2 { auto.reconcile(account, snapshot(&dir, account, &catalogs[usize::from(account - 1)], now).as_ref(), now)?; }
        assert_eq!(auto.player.starts.len(), 8);
        // Focus and page do not enter this loop; reordering accounts changes no players.
        for account in (1..=2).rev() { auto.reconcile(account, snapshot(&dir, account, &catalogs[usize::from(account - 1)], now).as_ref(), now)?; }
        assert_eq!(auto.player.starts.len(), 8);
        let replaced = status(&dir, 1, "Atlas", "100:1", "doc-new")?;
        auto.reconcile(1, snapshot(&dir, 1, &catalogs[0], now).as_ref(), now)?;
        assert_eq!(auto.player.closes.len(), 4);
        assert!(auto.player.closes.iter().all(|(account, _)| *account == 1));
        fetch_fixture(&dir, 1, &replaced, &mut catalogs[0])?;
        auto.reconcile(1, snapshot(&dir, 1, &catalogs[0], now).as_ref(), now)?;
        assert_eq!(auto.player.starts.len(), 12);
        catalogs[0].cached.as_mut().unwrap().1.expires = now / 1_000;
        assert!(catalogs[0].work.is_none());
        auto.reconcile(1, snapshot(&dir, 1, &catalogs[0], now).as_ref(), now)?;
        assert_eq!(auto.player.closes.len(), 4, "an expired request must not close fresh channels");
        assert_eq!(auto.player.starts.len(), 12);
        catalogs[0].fresh_until = [Some(Instant::now()); 2];
        auto.reconcile(1, snapshot(&dir, 1, &catalogs[0], now).as_ref(), now)?;
        assert_eq!(auto.player.closes.len(), 8);
        let mut disconnected = second.clone(); disconnected.connected = false;
        fs::write(dir.join("conta-2-status.json"), serde_json::to_vec(&disconnected)?)?;
        auto.reconcile(2, snapshot(&dir, 2, &catalogs[1], now).as_ref(), now)?;
        assert_eq!(auto.player.closes.len(), 12);
        assert!(catalogs[1].sync_scope(&dir, LiveListScope::current(2, &disconnected)));
        assert!(catalogs[1].cached.is_none());
        // Reconstructing the controller is insufficient until a fresh catalog arrives.
        let mut restarted = Auto::new(Fake::default());
        let mut fresh: LiveCatalogAccount = Default::default();
        let logged_in = status(&dir, 2, "Boreal", "200:2", "doc-3")?;
        assert!(snapshot(&dir, 2, &fresh, now).is_none());
        restarted.reconcile(2, None, now)?;
        fetch_fixture(&dir, 2, &logged_in, &mut fresh)?;
        restarted.reconcile(2, snapshot(&dir, 2, &fresh, now).as_ref(), now)?;
        assert_eq!(restarted.player.starts.len(), 4);
        crate::chrome_restock::save_live_playback_preference(&dir, 2, "Boreal", "200:2", false)?;
        restarted.reconcile(2, snapshot(&dir, 2, &fresh, now).as_ref(), now)?;
        assert_eq!(restarted.player.closes.len(), 4);
        crate::chrome_restock::save_live_playback_preference(&dir, 2, "Boreal", "200:2", true)?;
        restarted.reconcile(2, snapshot(&dir, 2, &fresh, now).as_ref(), now)?;
        assert_eq!(restarted.player.starts.len(), 8);
        let previous = snapshot(&dir, 2, &fresh, now).unwrap();
        restarted.reconcile(2, Some(&previous), now + 60_000)?;
        assert_eq!(restarted.player.closes.len(), 8);

        // Expire just Twitch without waiting for the presentation tick to clear it.
        let mut partial = Auto::new(Fake::default());
        partial.reconcile(2, snapshot(&dir, 2, &fresh, now).as_ref(), now)?;
        assert_eq!(partial.player.starts.len(), 4);
        fresh.fresh_until[0] = Some(Instant::now());
        partial.reconcile(2, snapshot(&dir, 2, &fresh, now).as_ref(), now)?;
        assert_eq!(partial.player.closes.len(), 2);
        assert!(partial.player.closes.iter().all(|(_, url)| url.starts_with("https://www.twitch.tv/")));
        fresh.expire();
        partial.reconcile(2, snapshot(&dir, 2, &fresh, now).as_ref(), now)?;
        assert_eq!(partial.player.closes.len(), 2);
        let mut fresh_auto = Auto::new(Fake::default());
        fresh_auto.reconcile(2, snapshot(&dir, 2, &fresh, now).as_ref(), now)?;
        assert_eq!(fresh_auto.player.starts.len(), 2);
        assert!(fresh_auto.player.starts.iter().all(|(_, url)| url.starts_with("https://kick.com/")));
        Ok(fs::remove_dir_all(dir)?)
    }

    fn env_fixture(name: &str) -> io::Result<PathBuf> {
        let tick = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("pokehub-{name}-{}-{tick}", std::process::id()));
        fs::create_dir(&dir)?;
        Ok(dir)
    }

    #[test]
    fn notes_are_bounded_plain_text_for_the_offered_package() -> std::io::Result<()> {
        let dir = std::env::temp_dir().join(format!("pokeafk-update-notes-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let id = "a".repeat(64);
        let path = dir.join(format!("update-notes-{id}.json"));
        let item =
            serde_json::json!({ "title": "<b>Ação</b>\nseguinte", "summary": "á".repeat(160) });
        let json = serde_json::json!({ "version": "v0.2.0", "title": "Atualização", "items": vec![item; 6] });
        fs::write(&path, json.to_string())?;
        let notes = read_release_notes(&dir, &id).unwrap();
        assert_eq!(notes.items.len(), 4);
        assert_eq!(notes.items[0].title, "<b>Ação</b> seguinte");
        assert_eq!(notes.items[0].summary.chars().count(), 131);
        assert!(read_release_notes(&dir, &"b".repeat(64)).is_none());
        assert!(read_release_notes(&dir, "../dados").is_none());
        fs::write(dir.join(chrome_update::OFFER), "../dados")?;
        assert!(read_update_offer(&dir).is_none());
        fs::write(dir.join(chrome_update::OFFER), &id)?;
        assert_eq!(read_update_offer(&dir), Some(id.clone()));
        fs::write(&path, " ".repeat(17000) + &json.to_string())?;
        assert!(read_release_notes(&dir, &id).is_none());
        fs::remove_dir_all(dir)
    }

    #[test]
    fn renders_the_brand_at_the_requested_device_size() {
        for (svg, size) in [
            (
                &include_bytes!("../runtime/brand/assinatura.svg")[..],
                (213, 42),
            ),
            (&include_bytes!("../runtime/brand/orbita.svg")[..], (52, 52)),
        ] {
            let bytes = gtk::glib::Bytes::from_static(svg);
            let image = brand_pixbuf(&bytes, size).unwrap();
            assert_eq!((image.width(), image.height()), size);
        }
    }

    #[test]
    fn reserves_space_for_the_top_toolbar() {
        assert_eq!(toolbar_space([2376, 1287]), 26);
        assert_eq!(toolbar_space([1800, 1000]), 26);
    }

    #[test]
    fn channel_command_uses_account_profile_and_outer_wayland_only() {
        let dir = Path::new("/data/automacao");
        let first_profile = lives_profile_path(dir, 1);
        let second_profile = lives_profile_path(dir, 2);
        assert_eq!(first_profile, Path::new("/data/chrome-lives/conta-1"));
        assert_eq!(second_profile, Path::new("/data/chrome-lives/conta-2"));
        assert_ne!(first_profile, second_profile);
        assert!(!first_profile.to_string_lossy().contains("chrome-app"));

        let host =
            HostDisplay::from_values(Some("wayland-host".into()), Some("/run/user/1000".into()))
                .unwrap();
        let command = lives_command(&first_profile, "https://www.twitch.tv/first", &host);
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            vec![
                "--user-data-dir=/data/chrome-lives/conta-1".to_owned(),
                "--no-first-run".to_owned(),
                "--no-default-browser-check".to_owned(),
                "--new-window".to_owned(),
                "--ozone-platform=wayland".to_owned(),
                "https://www.twitch.tv/first".to_owned(),
            ]
        );
        assert!(
            args.iter()
                .all(|arg| !arg.contains("pokeafk.io") && !arg.starts_with("--app="))
        );
        assert_eq!(command.get_program(), std::ffi::OsStr::new(crate::CHROME));
        let env_value = |name: &str| {
            command
                .get_envs()
                .find(|(key, _)| *key == std::ffi::OsStr::new(name))
                .and_then(|(_, value)| value.map(std::ffi::OsStr::to_os_string))
        };
        assert_eq!(
            env_value("WAYLAND_DISPLAY").as_deref(),
            Some(std::ffi::OsStr::new("wayland-host"))
        );
        assert_eq!(
            env_value("XDG_RUNTIME_DIR").as_deref(),
            Some(std::ffi::OsStr::new("/run/user/1000"))
        );
        assert!(command.get_envs().any(|(key, value)| {
            key == std::ffi::OsStr::new("WAYLAND_SOCKET") && value.is_none()
        }));
        assert!(
            command
                .get_envs()
                .any(|(key, value)| { key == std::ffi::OsStr::new("DISPLAY") && value.is_none() })
        );
    }

    #[test]
    fn unavailable_outer_display_is_rejected_before_launch() {
        assert!(HostDisplay::from_values(None, Some("/run/user/1000".into())).is_none());
        assert!(HostDisplay::from_values(Some("wayland-0".into()), None).is_none());
        assert!(HostDisplay::from_values(Some("".into()), Some("/run/user/1000".into())).is_none());
        assert!(
            HostDisplay::from_values(Some("../wayland-0".into()), Some("/run/user/1000".into()))
                .is_none()
        );
        assert!(
            HostDisplay::from_values(Some("wayland-0".into()), Some("runtime".into())).is_none()
        );
        let relative =
            HostDisplay::from_values(Some("wayland-2".into()), Some("/run/user/1000".into()))
                .unwrap();
        assert_eq!(
            relative.socket_path(),
            Path::new("/run/user/1000/wayland-2")
        );
        let absolute = HostDisplay::from_values(
            Some("/run/user/1000/wayland-2".into()),
            Some("/run/user/1000".into()),
        )
        .unwrap();
        assert_eq!(
            absolute.socket_path(),
            Path::new("/run/user/1000/wayland-2")
        );
    }

    #[test]
    fn an_unavailable_display_does_not_create_a_channel_profile() {
        let dir = std::env::temp_dir().join(format!("pokeafk-live-missing-display-{}", std::process::id())).join("automacao");
        assert!(matches!(
            open_live_channels(&dir, 1, None, "https://www.twitch.tv/one"),
            Err(LivesOpenError::NoHostDisplay)
        ));
        assert!(!dir.with_file_name("chrome-lives").exists());
    }

    #[test]
    fn stale_wayland_socket_is_not_treated_as_a_launchable_display() -> io::Result<()> {
        let socket = std::env::temp_dir().join(format!(
            "pokeafk-stale-wayland-{}-{}.sock",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        drop(std::os::unix::net::UnixListener::bind(&socket)?);
        let host = HostDisplay::from_values(
            Some(socket.as_os_str().to_owned()),
            Some(std::env::temp_dir().into_os_string()),
        )
        .unwrap();
        assert!(!host.is_available());
        fs::remove_file(socket)
    }
}


#[cfg(all(test,feature="lives-media"))]
mod fixture_background_lives {
    use super::*;
    struct Handles {
        toolbar:Rc<Toolbar>, page:gtk::ApplicationWindow, pages:gtk::Stack,
        nav:Vec<(&'static str,gtk::Button)>, lives:Rc<chrome_lives::LivesPage>, picker:Rc<AccountPicker>,
    }
    thread_local! {static CURRENT:RefCell<Option<Handles>>=const {RefCell::new(None)};}
    pub(super) fn capture(toolbar:&Rc<Toolbar>,page:&gtk::ApplicationWindow,pages:&gtk::Stack,
        nav:&[(&'static str,gtk::Button)],lives:&Rc<chrome_lives::LivesPage>,
        picker:&Rc<AccountPicker>) {
        CURRENT.with(|v|*v.borrow_mut()=Some(Handles{toolbar:toolbar.clone(),page:page.clone(),pages:pages.clone(),nav:nav.to_vec(),lives:lives.clone(),picker:picker.clone()}));
    }
    #[test]
    #[ignore="private real toolbar; synthetic local sessions"]
    fn auto_twitch_real_toolbar_scope_and_cadence() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("auto-profile-{}", std::process::id()));
        crate::private_dir(&dir).unwrap();
        let locks: Vec<_> = (1..=2).map(|slot| { let f = std::fs::File::create(dir.join(format!("conta-{slot}.lock"))).unwrap(); f.try_lock().unwrap(); f }).collect();
        let status = |slot: u8, name: &str, token: &str| {
            let mut s = Status::default(); s.connected = true; s.character = Some(name.into());
            s.session = Some(format!("{}:{slot}", std::process::id()));
            s.document_href = Some("https://pokeafk.io/".into()); s.document_token = Some(token.into()); s
        };
        let mut a = status(1, "Alpha", "doc-1"); let b = status(2, "Beta", "doc-2");
        let write_status = |slot: u8, status: &Status| crate::chrome_restock::fixture_write_live_document(&dir, slot, status).unwrap();
        write_status(1, &a); write_status(2, &b);
        crate::chrome_restock::save_live_playback_preference(&dir, 1, "Alpha", a.session.as_deref().unwrap(), true).unwrap();
        crate::chrome_restock::save_live_playback_preference(&dir, 2, "Beta", b.session.as_deref().unwrap(), false).unwrap();
        let app = gtk::Application::new(None::<&str>, gtk::gio::ApplicationFlags::NON_UNIQUE);
        app.register(gtk::gio::Cancellable::NONE).unwrap();
        let game = gtk::ApplicationWindow::new(&app); game.set_default_size(1024, 760); game.present();
        build(&app, &dir, None);
        let wait = |name: &str, ready: &dyn Fn() -> bool| {
            let end = Instant::now() + Duration::from_secs(16);
            while !ready() && Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                thread::sleep(Duration::from_millis(10));
            }
            assert!(ready(), "timeout {name}");
        };
        let pump = |ms: u64| { let end=Instant::now()+Duration::from_millis(ms); while Instant::now()<end { while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); } thread::sleep(Duration::from_millis(10)); } };
        let h = CURRENT.with(|v| v.borrow_mut().take().unwrap());
        let nav = |name: &str| h.nav.iter().find(|(route,_)| *route == name).unwrap().1.emit_clicked();
        let choose = |slot: u8| {
            let popover = h.picker.button.popover().unwrap();
            let revealer = popover.child().unwrap().downcast::<gtk::Revealer>().unwrap();
            let scroll = revealer.child().unwrap().downcast::<gtk::ScrolledWindow>().unwrap();
            let viewport = scroll.child().unwrap().downcast::<gtk::Viewport>().unwrap();
            let list = viewport.child().unwrap().downcast::<gtk::ListBox>().unwrap();
            revealer.set_reveal_child(true); // Synthetic activation of the real selector callback.
            let row = list.row_at_index(i32::from(slot)-1).unwrap(); list.emit_by_name::<()>("row-activated", &[&row]);
            wait("account selected", &|| h.toolbar.account.get() == slot);
        };
        let html = "<title>synthetic</title><h1>Profile Settings</h1><label id='l' for='u'>Username</label><input id='u' aria-labelledby='l' value='fixture_twitch' disabled>";
        h.lives.fixture_auto_html(1, html); h.lives.fixture_auto_html(2, html); h.lives.fixture_auto_hold();
        wait("toolbar mapped", &|| h.picker.button.is_mapped()); choose(2);
        assert!(!h.lives.root.is_mapped(), "Auto eligibility must remain active outside Lives");
        assert!(h.lives.fixture_current_channel().is_none(), "fixture has no manual channel selection");
        wait("cold A response held", &|| h.lives.fixture_auto_held());
        assert_eq!(h.lives.fixture_auto_work(), Some(1));
        assert!(h.lives.fixture_auto_work_session_matches(), "saved NetworkSession owns this view");
        assert!(!h.lives.fixture_auto_session_present(2), "disabled slot must not create a session");
        assert_eq!(h.lives.fixture_auto_starts(), 1);
        h.lives.fixture_auto_deliver();
        assert!(h.lives.auto_twitch_confirmation(&dir, 1).is_some());
        assert!(h.lives.auto_twitch_confirmation(&dir, 2).is_none());
        pump(2500); assert_eq!(h.lives.fixture_auto_starts(), 1, "not every tick starts a request");
        h.lives.fixture_account_session(2, webkit6::NetworkSession::new_ephemeral());
        nav("lives"); wait("Lives B", &|| h.lives.root.is_mapped());
        h.lives.fixture_select_alpha();
        let (player, chat) = h.lives.fixture_default_views().unwrap();
        wait("neutral B views", &|| player.title().as_deref() == Some("video-neutral") && chat.title().as_deref() == Some("chat-neutral") && !player.is_loading() && !chat.is_loading());
        let starts = Rc::new(Cell::new(0));
        for view in [&player, &chat] { let starts = starts.clone(); view.connect_load_changed(move |_, e| if e == webkit6::LoadEvent::Started { starts.set(starts.get()+1); }); }
        let load_count = h.lives.fixture_media_load_count();
        nav("resumo"); wait("back to summary", &|| !h.lives.root.is_mapped());
        h.lives.fixture_auto_expire(1); assert!(h.lives.auto_twitch_confirmation(&dir, 1).is_none(), "expired proof cannot authorize");
        h.lives.fixture_auto_hold();
        wait("renewal held", &|| h.lives.fixture_auto_held());
        assert!(h.lives.set_twitch_auto_enabled(1, false));
        h.lives.fixture_auto_deliver();
        assert!(h.lives.auto_twitch_confirmation(&dir, 1).is_none(), "turning off during response revokes");
        let stopped = h.lives.fixture_auto_starts(); pump(2500); assert_eq!(h.lives.fixture_auto_starts(), stopped, "off must not start requests");
        assert!(h.lives.set_twitch_auto_enabled(1, true));
        a.document_token = Some("doc-new".into()); write_status(1, &a); h.lives.fixture_auto_hold();
        wait("new scope response held", &|| h.lives.fixture_auto_held());
        a.document_token = Some("doc-newer".into()); write_status(1, &a);
        h.lives.fixture_auto_deliver();
        let verified = h.lives.twitch_owner(1).expect("a game navigation does not invalidate Twitch");
        a.connected = false;
        write_status(1, &a);
        pump(2500);
        assert_eq!(h.lives.twitch_owner(1), Some(verified), "a game outage must preserve the same Twitch owner");
        a.connected = true;
        write_status(1, &a);
        h.lives.fixture_auto_hold(); h.lives.fixture_auto_due(1);
        wait("session replacement response held", &|| h.lives.fixture_auto_held());
        h.lives.fixture_account_session(1, webkit6::NetworkSession::new_ephemeral()); h.lives.fixture_auto_deliver();
        assert!(h.lives.auto_twitch_confirmation(&dir, 1).is_none(), "replacement session rejects old response");
        h.lives.fixture_auto_html(1, "<title>pending</title><main>pending</main>"); h.lives.fixture_auto_due(1);
        wait("pending request", &|| h.lives.fixture_auto_work() == Some(1));
        let pending = h.lives.fixture_auto_starts(); pump(2500); assert_eq!(h.lives.fixture_auto_starts(), pending, "pending work cannot repeat");
        wait("timeout cleanup", &|| h.lives.fixture_auto_work().is_none());
        assert!(h.lives.auto_twitch_confirmation(&dir, 1).is_none());
        pump(2500); assert_eq!(h.lives.fixture_auto_starts(), pending, "timeout respects retry cadence");
        assert_eq!(starts.get(), 0, "background checks do not reload focused media");
        assert_eq!(h.lives.fixture_media_load_count(), load_count);
        h.lives.fixture_auto_html(1, html); h.lives.fixture_auto_hold(); h.lives.fixture_auto_due(1);
        wait("shared request held", &|| h.lives.fixture_auto_held());
        h.lives.fixture_auto_mark_confirmed(1);
        nav("lives"); wait("Lives before shared selection", &|| h.lives.root.is_mapped());
        let checks = h.lives.fixture_auto_starts(); choose(1);
        assert_eq!(h.lives.fixture_auto_starts(), checks);
        assert!(!h.lives.fixture_foreground_recheck_running(), "foreground must share the in-flight account check");
        h.lives.fixture_auto_deliver();
        wait("shared identity", &|| h.lives.fixture_twitch_button().tooltip_text().as_deref() == Some("Twitch conectada como fixture_twitch"));
        assert!(h.lives.auto_twitch_confirmation(&dir, 1).is_some());
        eprintln!("STAGE begin_focus_change");
        nav("resumo"); wait("summary before focus change", &|| !h.lives.root.is_mapped());
        h.lives.fixture_auto_hold(); h.lives.fixture_auto_due(1);
        wait("A pending before selecting B", &|| h.lives.fixture_auto_held());
        h.lives.fixture_auto_mark_confirmed(2); nav("lives"); wait("Lives before B", &|| h.lives.root.is_mapped());
        eprintln!("STAGE selecting_B");
        choose(2);
        eprintln!("STAGE selected_B");
        assert_eq!(h.lives.fixture_auto_work(), Some(1), "focus change must not cancel A");
        assert!(!h.lives.fixture_foreground_recheck_running());
        eprintln!("STAGE delivering_A"); h.lives.fixture_auto_deliver();
        eprintln!("STAGE delivered_A");
        wait("deferred B identity", &|| h.lives.fixture_twitch_button().tooltip_text().as_deref() == Some("Twitch conectada como fixture_twitch"));
        assert!(h.lives.auto_twitch_confirmation(&dir, 1).is_some());
        eprintln!("STAGE before_anonymous");
        nav("resumo"); wait("summary before anonymous", &|| !h.lives.root.is_mapped());
        h.lives.fixture_auto_html(1, "<title>anonymous</title><button>Log In</button>");
        let before_anonymous = h.lives.fixture_auto_starts(); h.lives.fixture_auto_due(1);
        wait("anonymous started", &|| h.lives.fixture_auto_starts() > before_anonymous);
        wait("anonymous revoked", &|| h.lives.fixture_auto_work().is_none() && h.lives.auto_twitch_confirmation(&dir, 1).is_none());
        eprintln!("STAGE before_dialog");
        h.lives.fixture_auto_html(1, "<script>alert('neutral');</script><title>challenge</title>");
        let before_dialog = h.lives.fixture_auto_starts(); h.lives.fixture_auto_due(1);
        wait("challenge started", &|| h.lives.fixture_auto_starts() > before_dialog);
        wait("challenge refused", &|| h.lives.fixture_auto_work().is_none());
        assert!(h.lives.auto_twitch_confirmation(&dir, 1).is_none());
        eprintln!("AUTO_PROFILE_TOOLBAR off_lives=true cold=enabled_only focus=B expiry=revoked off_inflight=rejected document_rollover=preserved outage=preserved replacement=rejected timeout=clean cadence=bounded foreground=shared focus_change=preserved anonymous=revoked dialog=refused media_reloads=0");
        for window in app.windows() { window.close(); }
        for lock in locks { lock.unlock().unwrap(); }
    }

    #[cfg(feature = "lives-media")]
    include!("chrome_auto_2x2_fixture.rs");

    include!("chrome_auto_local_collision_fixture.rs");

    #[test]
    #[ignore="private real toolbar and local Auto media"]
    fn runtime_auto_uses_scoped_catalog_and_native_session() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("runtime-auto-{}", std::process::id()));
        crate::private_dir(&dir).unwrap();
        let host = std::fs::File::create(dir.join("conta-1.lock")).unwrap(); host.try_lock().unwrap();
        let host_b = std::fs::File::create(dir.join("conta-2.lock")).unwrap(); host_b.try_lock().unwrap();
        let mut status = Status::default(); status.connected = true; status.character = Some("Alpha".into());
        status.session = Some(format!("{}:1", std::process::id()));
        status.document_href = Some("https://pokeafk.io/".into()); status.document_token = Some("doc-1".into());
        crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
        crate::chrome_restock::save_live_playback_preference(&dir, 1, "Alpha", status.session.as_deref().unwrap(), true).unwrap();
        let mut status_b = status.clone(); status_b.character = Some("Beta".into()); status_b.session = Some(format!("{}:2", std::process::id())); status_b.document_token = Some("doc-b".into());
        crate::chrome_restock::fixture_write_live_document(&dir, 2, &status_b).unwrap();
        crate::chrome_restock::save_live_playback_preference(&dir, 2, "Beta", status_b.session.as_deref().unwrap(), false).unwrap();
        let app = gtk::Application::new(None::<&str>, gtk::gio::ApplicationFlags::NON_UNIQUE); app.register(gtk::gio::Cancellable::NONE).unwrap();
        let game = gtk::ApplicationWindow::new(&app); game.set_title(Some("neutral-auto-game")); game.set_decorated(false);
        let game_area = gtk::DrawingArea::new(); game_area.set_draw_func(|_,c,w,h| { c.set_source_rgb(0.0,0.65,0.15); c.rectangle(0.0,0.0,w as f64,h as f64); c.fill().unwrap(); });
        game.set_child(Some(&game_area)); game.set_default_size(1024,760); game.present(); build(&app, &dir, None);
        let h = CURRENT.with(|v| v.borrow_mut().take().unwrap());
        h.lives.fixture_auto_html(1, "<title>synthetic</title><h1>Profile Settings</h1><label id='l' for='u'>Username</label><input id='u' aria-labelledby='l' value='fixture_twitch' disabled>");
        let captured = status.clone();
        TEST_AFTER_FOCUSED_TICK.with(|hook| hook.replace(Some(Box::new(move |catalog| {
            let now = UNIX_EPOCH.elapsed().unwrap();
            let result: LiveDiscoveryResult = serde_json::from_value(serde_json::json!({"id":"fixture", "account":1, "session":captured.session,
                "expires":now.as_secs()+60,"document_href":captured.document_href,"document_token":captured.document_token,"status":"complete","restored":true,
                "twitch":["https://www.twitch.tv/alpha", "https://www.twitch.tv/beta", "https://www.twitch.tv/gamma"],"kick":["https://kick.com/alpha"],"viewers":{},
                "platform_captured_at":{"twitch":now.as_millis() as u64,"kick":now.as_millis() as u64}})).unwrap();
            assert!(catalog.merge(result)); catalog.next_scan = Some(Instant::now()+Duration::from_secs(30));
        }))));
        let wait = |name: &str, ready: &dyn Fn() -> bool| { let end=Instant::now()+Duration::from_secs(18); while !ready() && Instant::now()<end { while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); } thread::sleep(Duration::from_millis(10)); } assert!(ready(),"timeout {name}"); };
        assert!(!h.lives.root.is_mapped(), "Auto profile checks must run while Lives is hidden");
        wait("two Twitch local owners", &|| TEST_RUNTIME_MEDIA.with(|v| v.borrow().iter().filter(|event| event.0).count()) == 2);
        let views = TEST_RUNTIME_MEDIA.with(|v| v.borrow().iter().filter(|e| e.0).map(|e| (e.1,e.2.clone(),e.3.upgrade().unwrap())).collect::<Vec<_>>());
        assert!(views.iter().all(|(slot,url,view)| *slot==1 && url.starts_with("https://www.twitch.tv/") && h.lives.fixture_view_uses_slot_session(1,view)));
        wait("local pages loaded", &|| views.iter().all(|(_,_,v)| !v.is_loading() && v.title().as_deref() == Some("video-neutral")));
        h.lives.fixture_auto_html(2, "<title>synthetic</title><h1>Profile Settings</h1><label id='l' for='u'>Username</label><input id='u' aria-labelledby='l' value='fixture_beta' disabled>");
        assert!(h.lives.set_twitch_auto_enabled(2, true));
        let captured_b = status_b.clone();
        TEST_AFTER_FOCUSED_TICK.with(|hook| hook.replace(Some(Box::new(move |catalog| {
            let now = UNIX_EPOCH.elapsed().unwrap();
            let result: LiveDiscoveryResult = serde_json::from_value(serde_json::json!({"id":"fixture-b", "account":2, "session":captured_b.session,
                "expires":now.as_secs()+60,"document_href":captured_b.document_href,"document_token":captured_b.document_token,"status":"complete","restored":true,
                "twitch":["https://www.twitch.tv/alpha", "https://www.twitch.tv/beta", "https://www.twitch.tv/gamma"],"kick":["https://kick.com/alpha"],"viewers":{},
                "platform_captured_at":{"twitch":now.as_millis() as u64,"kick":now.as_millis() as u64}})).unwrap();
            assert!(catalog.merge(result)); catalog.next_scan = Some(Instant::now()+Duration::from_secs(30));
        }))));
        let popover = h.picker.button.popover().unwrap(); let revealer = popover.child().unwrap().downcast::<gtk::Revealer>().unwrap();
        let scroll = revealer.child().unwrap().downcast::<gtk::ScrolledWindow>().unwrap(); let viewport = scroll.child().unwrap().downcast::<gtk::Viewport>().unwrap();
        let list = viewport.child().unwrap().downcast::<gtk::ListBox>().unwrap(); revealer.set_reveal_child(true);
        let row = list.row_at_index(1).unwrap(); list.emit_by_name::<()>("row-activated", &[&row]);
        wait("slot B selected", &|| h.toolbar.account.get() == 2);
        wait("slot B owns two", &|| TEST_RUNTIME_MEDIA.with(|v| v.borrow().iter().filter(|e| e.0 && e.1==2).count()) == 2);
        assert_eq!(TEST_RUNTIME_MEDIA.with(|v| v.borrow().iter().filter(|e| !e.0 && e.1==1).count()),0);
        let b_views = TEST_RUNTIME_MEDIA.with(|v| v.borrow().iter().filter(|e| e.0 && e.1==2).map(|e|e.3.upgrade().unwrap()).collect::<Vec<_>>());
        assert!(b_views.iter().all(|v| h.lives.fixture_view_uses_slot_session(2,v) && !h.lives.fixture_view_uses_slot_session(1,v)));
        let all = views.iter().map(|(_,_,v)| v.clone()).chain(b_views.iter().cloned()).collect::<Vec<_>>();
        eprintln!("AUTO_MOUNT parented={:?} mapped={:?}", all.iter().map(|v|v.parent().is_some()).collect::<Vec<_>>(), all.iter().map(|v|v.is_mapped()).collect::<Vec<_>>());
        assert!(all.iter().all(|v| v.parent().is_some() && v.is_mapped()), "Auto views must use the mounted background host");
        wait("all documents loaded", &|| all.iter().all(|v| !v.is_loading() && v.title().as_deref() == Some("video-neutral")));
        assert!(all.iter().all(|v| !v.can_focus() && !v.can_target()), "background must not take input");
        let loads=Rc::new(Cell::new(0u32)); for v in &all { let loads=loads.clone(); v.connect_load_changed(move |_,e| if e==webkit6::LoadEvent::Started { loads.set(loads.get()+1); }); }
        h.nav.iter().find(|(route,_)| *route=="lives").unwrap().1.emit_clicked();wait("four views while Lives",&||h.lives.root.is_mapped()&&all.iter().all(|v|v.is_mapped()));
        h.nav.iter().find(|(route,_)| *route=="resumo").unwrap().1.emit_clicked();wait("summary after Lives",&||!h.lives.root.is_mapped()&&h.page.is_mapped());assert_eq!(loads.get(),0);
        let eval = |view:&webkit6::WebView| -> serde_json::Value {
            let result=Rc::new(RefCell::new(None)); let slot=result.clone();
            view.evaluate_javascript("JSON.stringify((()=>{let v=document.querySelector('video');return {time:v.currentTime,frames:v.getVideoPlaybackQuality().totalVideoFrames,paused:v.paused,origin:performance.timeOrigin}})())",None,None,gtk::gio::Cancellable::NONE,move |r| { slot.replace(Some(r.map(|value| value.to_str().to_string()))); });
            wait("sample",&||result.borrow().is_some()); let out=result.borrow_mut().take().unwrap().expect("sample JS"); serde_json::from_str(&out).unwrap()
        };
        let sample = || all.iter().map(&eval).collect::<Vec<_>>();
        let pump = |ms:u64| { let until=Instant::now()+Duration::from_millis(ms); while Instant::now()<until { while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); } thread::sleep(Duration::from_millis(10)); } };
        let a=sample(); pump(4000); let b=sample(); eprintln!("AUTO_RESUMO before={a:?} after={b:?}");
        for (old,new) in a.iter().zip(&b) { assert_eq!(old["origin"],new["origin"]); assert_eq!(new["paused"],false); assert!(new["time"].as_f64().unwrap()>old["time"].as_f64().unwrap()+2.0 && new["frames"].as_u64().unwrap()>old["frames"].as_u64().unwrap(), "video did not advance in Resumo"); }
        let owner_before_outage = h.lives.twitch_owner(1).unwrap();
        let starts_before_outage = TEST_RUNTIME_MEDIA.with(|events| events.borrow().iter().filter(|event| event.0).count());
        status.connected = false; crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
        let offline_before = sample(); pump(4000); let offline_after = sample();
        for (old,new) in offline_before.iter().zip(&offline_after) {
            assert_eq!(old["origin"],new["origin"], "game outage replaced a Twitch document");
            assert_eq!(new["paused"],false, "game outage paused Twitch playback");
            assert!(new["time"].as_f64().unwrap()>old["time"].as_f64().unwrap()+2.0
                && new["frames"].as_u64().unwrap()>old["frames"].as_u64().unwrap(), "Twitch stopped advancing after the game went offline");
        }
        assert_eq!(h.lives.twitch_owner(1), Some(owner_before_outage), "game outage must keep the same Twitch owner");
        assert_eq!(TEST_RUNTIME_MEDIA.with(|events| events.borrow().iter().filter(|event| event.0).count()), starts_before_outage,
            "game outage must not start duplicate Twitch players");
        eprintln!("AUTO_RESUMO_GAME_OFFLINE before={offline_before:?} after={offline_after:?} starts={starts_before_outage}");
        h.nav.iter().find(|(route,_)| *route=="jogo").unwrap().1.emit_clicked(); wait("game focus", &|| !h.page.is_mapped() && game.is_active());
        let game_start=Instant::now(); let mut prior=sample(); let origins=prior.iter().map(|v|v["origin"].clone()).collect::<Vec<_>>();
        for interval in 1..=3 {
            pump(3500); let next=sample(); eprintln!("AUTO_JOGO interval={interval} before={prior:?} after={next:?}");
            for (i,(old,new)) in prior.iter().zip(&next).enumerate() { assert_eq!(origins[i],new["origin"]); assert_eq!(new["paused"],false); assert!(new["time"].as_f64().unwrap()>old["time"].as_f64().unwrap()+1.5 && new["frames"].as_u64().unwrap()>old["frames"].as_u64().unwrap(), "video did not advance in Jogo"); }
            assert!(game.is_active(),"game lost focus"); prior=next;
        }
        assert!(game_start.elapsed()>=Duration::from_secs(10));
        assert_eq!(loads.get(),0,"route must not reload documents");
        h.nav.iter().find(|(route,_)| *route=="lives").unwrap().1.emit_clicked();wait("four views return to Lives",&||h.lives.root.is_mapped()&&all.iter().all(|v|v.is_mapped()));
        let returned=sample();for (i,v) in returned.iter().enumerate(){assert_eq!(v["origin"],origins[i]);}assert_eq!(loads.get(),0);
        h.nav.iter().find(|(route,_)| *route=="jogo").unwrap().1.emit_clicked();wait("game focus restored",&||!h.page.is_mapped()&&game.is_active());
        eprintln!("AUTO_ROUTE lives_to_jogo_to_lives=true same_documents=true reloads=0 focus_restored=true");
        fn find(node:&serde_json::Value)->Option<String>{if node["name"]=="neutral-auto-game" {return node["foreign_toplevel_identifier"].as_str().map(str::to_owned)}for key in ["nodes","floating_nodes"] {if let Some(xs)=node[key].as_array(){for x in xs {if let Some(v)=find(x){return Some(v)}}}}None}
        let tree=std::process::Command::new(std::env::var("FIXTURE_SWAYMSG").unwrap()).args(["-s",&std::env::var("SWAYSOCK").unwrap(),"-r","-t","get_tree"]).output().unwrap();
        let id=find(&serde_json::from_slice(&tree.stdout).unwrap()).expect("synthetic game missing"); let shot=format!("{}/auto-game.png",std::env::var("FIXTURE_CAPTURE_DIR").unwrap());
        assert!(std::process::Command::new("/usr/bin/grim").args(["-s","1","-T",&id,&shot]).status().unwrap().success());
        let pixel=std::process::Command::new("/usr/bin/magick").args(["identify","-format","%wx%h %k %[pixel:p{0,0}]",&shot]).output().unwrap(); let pixels=String::from_utf8(pixel.stdout).unwrap(); eprintln!("AUTO_GAME_CAPTURE {pixels}"); assert_eq!(pixels,"1024x760 1 srgb(0,166,38)");
        game.set_visible(false); wait("synthetic game hidden",&||!game.is_mapped()); pump(1500);
        let image=|name:&str|{let path=format!("{}/{}.png",std::env::var("FIXTURE_CAPTURE_DIR").unwrap(),name); assert!(std::process::Command::new("/usr/bin/grim").arg(&path).status().unwrap().success()); let out=std::process::Command::new("/usr/bin/magick").args([&path,"-crop","1024x804+0+96","+repage","-format","%#","info:"]).output().unwrap();assert!(out.status.success());String::from_utf8(out.stdout).unwrap()};
        let uncovered_a=sample();let before_image=image("uncovered-before");pump(2200);let uncovered_b=sample();let after_image=image("uncovered-after");
        eprintln!("AUTO_BACKGROUND same_pixels={} before={uncovered_a:?} after={uncovered_b:?}",before_image==after_image);
        for (a,b) in uncovered_a.iter().zip(&uncovered_b) {assert!(b["frames"].as_u64().unwrap()>a["frames"].as_u64().unwrap());assert_eq!(a["origin"],b["origin"]);}
        assert_eq!(before_image,after_image,"background contains changing video pixels");assert_eq!(loads.get(),0);
        let weak_b=b_views.iter().map(|v|v.downgrade()).collect::<Vec<_>>();
        drop(all);
        h.nav.iter().find(|(route,_)| *route=="resumo").unwrap().1.emit_clicked(); wait("summary return", &|| h.page.is_mapped());
        assert!(h.lives.set_twitch_auto_enabled(2, false));
        wait("B off closes only B", &|| TEST_RUNTIME_MEDIA.with(|v| v.borrow().iter().filter(|e| !e.0 && e.1==2).count()) == 2);
        assert_eq!(TEST_RUNTIME_MEDIA.with(|v| v.borrow().iter().filter(|e| !e.0 && e.1==1).count()),0);
        assert!(b_views.iter().all(|v| v.parent().is_none()), "B must be detached on disable");
        wait("B blank", &|| b_views.iter().all(|v| v.uri().as_deref()==Some("about:blank") && !v.is_loading()));
        drop(b_views);wait("B owner released",&||weak_b.iter().all(|v|v.upgrade().is_none()));
        assert!(views.iter().all(|(_,_,v)| v.parent().is_some()), "A must stay mounted");
        let a_before=views.iter().map(|(_,_,v)|eval(v)).collect::<Vec<_>>();pump(2200);let a_after=views.iter().map(|(_,_,v)|eval(v)).collect::<Vec<_>>();
        for (before,after) in a_before.iter().zip(&a_after) {assert_eq!(before["origin"],after["origin"]);assert_eq!(after["paused"],false);assert!(after["frames"].as_u64().unwrap()>before["frames"].as_u64().unwrap());}
        eprintln!("AUTO_ISOLATION B_off=true A_before={a_before:?} A_after={a_after:?}");
        assert!(h.lives.set_twitch_auto_enabled(1, false));
        wait("A off closes A", &|| TEST_RUNTIME_MEDIA.with(|v| v.borrow().iter().filter(|e| !e.0 && e.1==1).count()) == 2);
        wait("A blank",&||views.iter().all(|(_,_,v)|v.parent().is_none()&&v.uri().as_deref()==Some("about:blank")&&!v.is_loading()));
        let weak_a=views.iter().map(|(_,_,v)|v.downgrade()).collect::<Vec<_>>();drop(views);wait("A owner released",&||weak_a.iter().all(|v|v.upgrade().is_none()));
        assert!(h.lives.set_twitch_auto_enabled(1, true));
        wait("fresh A authorization restarts", &|| TEST_RUNTIME_MEDIA.with(|v| v.borrow().iter().filter(|e| e.0 && e.1==1).count()) == 4);
        let weak_restarted=TEST_RUNTIME_MEDIA.with(|v|v.borrow().iter().filter(|e|e.0&&e.1==1).skip(2).map(|e|e.3.clone()).collect::<Vec<_>>());
        status.document_token = Some("doc-2".into()); crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
        pump(2500);
        assert!(weak_restarted.iter().all(|v|v.upgrade().is_some()), "game document must not replace Twitch players");
        assert!(h.lives.set_twitch_auto_enabled(1, false));
        wait("Auto OFF closes A", &|| TEST_RUNTIME_MEDIA.with(|v| v.borrow().iter().filter(|e| !e.0 && e.1==1).count()) == 4);
        wait("disabled owners released",&||weak_restarted.iter().all(|v|v.upgrade().is_none()));eprintln!("AUTO_RELEASE B=2 A=2 rollover=0");
        assert_eq!(TEST_RUNTIME_MEDIA.with(|v| v.borrow().iter().filter(|e| e.0 && e.1==1).count()),4);
        eprintln!("AUTO_RUNTIME toolbar=tick off_lives=eligibility_and_revocation catalog=scoped sessions=separate local_twitch_per_account=2 kick=0 B_off=A_preserved A_rollover=preserved unsupported_prod=closed");
        for w in app.windows(){w.close();} host.unlock().unwrap(); host_b.unlock().unwrap();
    }

    #[test]
    #[ignore="private manual player with Auto overlay"]
    fn manual_player_unchanged_with_auto_overlay() {
        gtk::init().unwrap(); let dir=std::env::temp_dir().join(format!("manual-overlay-{}",std::process::id())); crate::private_dir(&dir).unwrap();
        let app=gtk::Application::new(None::<&str>,gtk::gio::ApplicationFlags::NON_UNIQUE); app.register(gtk::gio::Cancellable::NONE).unwrap();
        let game=gtk::ApplicationWindow::new(&app);game.set_default_size(1024,760);game.present();build(&app,&dir,None);
        let wait=|name:&str,ready:&dyn Fn()->bool|{let end=Instant::now()+Duration::from_secs(16);while !ready()&&Instant::now()<end{while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}thread::sleep(Duration::from_millis(10));}assert!(ready(),"timeout {name}");};
        let pump=|ms:u64|{let end=Instant::now()+Duration::from_millis(ms);while Instant::now()<end{while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}thread::sleep(Duration::from_millis(10));}};
        let h=CURRENT.with(|v|v.borrow_mut().take().unwrap());let nav=|name:&str|h.nav.iter().find(|(route,_)|*route==name).unwrap().1.emit_clicked();
        h.lives.fixture_account_session(1,webkit6::NetworkSession::new_ephemeral());wait("summary",&||h.page.is_mapped());nav("lives");wait("lives",&||h.lives.root.is_mapped());h.lives.fixture_select_alpha();
        let (player,chat)=h.lives.fixture_default_views().unwrap();wait("manual documents",&||!player.is_loading()&&!chat.is_loading()&&player.title().as_deref()==Some("video-neutral")&&chat.title().as_deref()==Some("chat-neutral"));
        let loads=Rc::new(Cell::new(0u32));let c=loads.clone();player.connect_load_changed(move|_,e|if e==webkit6::LoadEvent::Started{c.set(c.get()+1)});
        let eval=|script:&str|->serde_json::Value{let result=Rc::new(RefCell::new(None));let slot=result.clone();player.evaluate_javascript(script,None,None,gtk::gio::Cancellable::NONE,move|r|{slot.replace(Some(r.map(|v|v.to_str().to_string())));});wait("manual JS",&||result.borrow().is_some());let raw=result.borrow_mut().take().unwrap().unwrap();serde_json::from_str(&raw).unwrap()};
        let sample=||eval("JSON.stringify((()=>{let v=document.querySelector('video');return {time:v.currentTime,frames:v.getVideoPlaybackQuality().totalVideoFrames,paused:v.paused,origin:performance.timeOrigin}})())");
        wait("initial playback",&||sample()["frames"].as_u64().unwrap_or(0)>5);let before=sample();
        nav("resumo");wait("parked",&||!h.lives.root.is_mapped()&&player.is_mapped());assert!(!player.can_focus()&&!player.can_target()&&!chat.is_mapped());
        nav("jogo");wait("game",&||!h.page.is_mapped()&&game.is_active());pump(2500);let during=sample();assert!(during["frames"].as_u64().unwrap()>before["frames"].as_u64().unwrap());assert_eq!(before["origin"],during["origin"]);assert_eq!(loads.get(),0);
        nav("lives");wait("return",&||h.lives.root.is_mapped()&&player.is_mapped()&&chat.is_mapped());assert_eq!(h.lives.fixture_default_views().unwrap(),(player.clone(),chat.clone()));assert_eq!(loads.get(),0);
        eval("(()=>{document.querySelector('video').pause();return JSON.stringify(true)})()");let paused=sample();assert_eq!(paused["paused"],true);
        nav("resumo");pump(1800);let after=sample();assert_eq!(after["paused"],true);assert_eq!(after["time"],paused["time"]);assert_eq!(after["origin"],paused["origin"]);assert_eq!(loads.get(),0);
        eprintln!("MANUAL_OVERLAY same_document=true chat_returned=true focus_game=true frames={}->{} pause_preserved=true reloads=0",before["frames"],during["frames"]);for w in app.windows(){w.close();}
    }

    #[test]
    #[ignore="private 30-second local playback"]
    fn long_neutral_playback_and_controls() {
        gtk::init().unwrap();let dir=std::env::temp_dir().join(format!("long-playback-{}",std::process::id()));crate::private_dir(&dir).unwrap();
        let app=gtk::Application::new(None::<&str>,gtk::gio::ApplicationFlags::NON_UNIQUE);app.register(gtk::gio::Cancellable::NONE).unwrap();
        let game=gtk::ApplicationWindow::new(&app);game.set_decorated(false);let area=gtk::DrawingArea::new();area.set_draw_func(|_,c,w,h|{c.set_source_rgb(0.0,0.65,0.15);c.rectangle(0.0,0.0,w as f64,h as f64);c.fill().unwrap();});game.set_child(Some(&area));
        let width:i32=std::env::var("FIXTURE_INITIAL_WIDTH").unwrap().parse().unwrap();let height:i32=std::env::var("FIXTURE_INITIAL_HEIGHT").unwrap().parse().unwrap();game.set_default_size(width,height);game.present();
        let hits=Rc::new(Cell::new(0u32));let n=hits.clone();let tap=gtk::GestureClick::new();tap.set_propagation_phase(gtk::PropagationPhase::Capture);tap.connect_pressed(move|_,_,_,_|n.set(n.get()+1));game.add_controller(tap);
        build(&app,&dir,None);
        let wait=|name:&str,ready:&dyn Fn()->bool|{let end=Instant::now()+Duration::from_secs(15);while !ready()&&Instant::now()<end {while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}thread::sleep(Duration::from_millis(5));}assert!(ready(),"timeout {name}");};
        let pump=|ms:u64|{let end=Instant::now()+Duration::from_millis(ms);while Instant::now()<end {while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}thread::sleep(Duration::from_millis(10));}};
        let h=CURRENT.with(|v|v.borrow_mut().take().unwrap());let nav=|name:&str|h.nav.iter().find(|(route,_)|*route==name).unwrap().1.emit_clicked();
        let sa=webkit6::NetworkSession::new_ephemeral();h.lives.fixture_account_session(1,sa.clone());h.lives.fixture_account_session(2,webkit6::NetworkSession::new_ephemeral());
        wait("summary",&||h.page.is_mapped());nav("lives");wait("lives",&||h.lives.root.is_mapped());h.lives.fixture_select_alpha();
        let (player,chat)=h.lives.fixture_default_views().unwrap();assert_eq!(player.network_session(),Some(sa));wait("player",&||!player.is_loading()&&player.title().as_deref()==Some("Vídeo neutro"));wait("chat",&||!chat.is_loading()&&chat.title().as_deref()==Some("Chat neutro"));
        let starts=Rc::new(Cell::new(0u32));let n=starts.clone();player.connect_load_changed(move|_,e|if e==webkit6::LoadEvent::Started{n.set(n.get()+1)});
        let eval=|view:&webkit6::WebView,js:&str|->String{let cell=Rc::new(RefCell::new(None));let save=cell.clone();view.evaluate_javascript(js,None,None,gtk::gio::Cancellable::NONE,move|r|{save.replace(Some(r.unwrap().to_str().to_string()));});wait("JS",&||cell.borrow().is_some());let out=cell.borrow_mut().take().unwrap();out};
        let sample=||->serde_json::Value{serde_json::from_str(&eval(&player,"JSON.stringify((()=>{let v=document.querySelector('video');return {time:v.currentTime,frames:v.getVideoPlaybackQuality().totalVideoFrames,decoded:v.webkitDecodedFrameCount??null,paused:v.paused,origin:performance.timeOrigin,controls:v.controls,duration:v.duration}})())")).unwrap()};
        wait("initial playback",&||sample()["frames"].as_u64().unwrap_or(0)>5);let initial=sample();assert_eq!(initial["controls"],true);assert!(initial["duration"].as_f64().unwrap()>60.0);
        let take=|label:&str|{let cell=Rc::new(RefCell::new(None));let save=cell.clone();player.snapshot(webkit6::SnapshotRegion::Visible,webkit6::SnapshotOptions::empty(),gtk::gio::Cancellable::NONE,move|r|{save.replace(Some(r));});wait("snapshot",&||cell.borrow().is_some());let tex=cell.borrow_mut().take().unwrap().unwrap();assert!(tex.width()>0&&tex.height()>0);let bytes=tex.save_to_png_bytes();std::fs::write(format!("{}/{}.png",std::env::var("FIXTURE_CAPTURE_DIR").unwrap(),label),bytes.as_ref()).unwrap();bytes};
        assert!(h.pages.child_by_name("integral").is_none());
        let initial_image=take("video-initial");nav("resumo");wait("resumo",&||h.pages.visible_child_name().as_deref()==Some("resumo"));
        assert!(!player.can_target() && !player.can_focus());assert!(!chat.is_mapped());
        let save=std::env::var("FIXTURE_CAPTURE_DIR").unwrap();assert!(Command::new("/usr/bin/grim").arg(format!("{save}/long-resumo.png")).status().unwrap().success());
        let mut previous=sample();let began=Instant::now();eprintln!("LONG_START {previous}");
        for i in 1..=6 {
            if i==4 {nav("jogo");wait("game",&||!h.page.is_mapped()&&game.is_active());assert!(!chat.is_mapped());
                let lock=crate::chrome_dashboard::overlay_access(&dir).unwrap();wait("input released",&||match lock.try_lock(){Ok(())=>{lock.unlock().unwrap();true},Err(std::fs::TryLockError::WouldBlock)=>false,Err(e)=>panic!("lock {e}")});
                assert!(Command::new("/usr/bin/grim").arg(format!("{save}/long-game.png")).status().unwrap().success());
                let crop=format!("{}x{}+0+{}",width,height-96,96);let out=Command::new("/usr/bin/magick").args([&format!("{save}/long-game.png"),"-crop",&crop,"+repage","-format","%k","info:"]).output().unwrap();assert!(out.status.success());assert_eq!(String::from_utf8(out.stdout).unwrap(),"1","game region contains unexpected pixels");
                let child=RefCell::new(Command::new(std::env::var("FIXTURE_CLICK").unwrap()).args([(width/2).to_string(),(height/2).to_string(),width.to_string(),height.to_string()]).spawn().unwrap());wait("click helper",&||child.borrow_mut().try_wait().unwrap().is_some());wait("game click",&||hits.get()==1);eprintln!("GAME_INTACT pixels=single_color pageinput_released=true click=1");
            }
            pump(5000);let now=sample();eprintln!("LONG_SAMPLE interval={i} elapsed={:.3} route={} data={now}",began.elapsed().as_secs_f64(),if i<4{"resumo"}else{"jogo"});
            assert_eq!(now["origin"],initial["origin"]);assert_eq!(starts.get(),0);assert_eq!(now["paused"],false);assert!(now["time"].as_f64().unwrap()>previous["time"].as_f64().unwrap()+4.0);assert!(now["frames"].as_u64().unwrap()>previous["frames"].as_u64().unwrap());assert!(!chat.is_mapped());previous=now;
        }
        assert!(began.elapsed()>=Duration::from_secs(30));nav("lives");wait("return lives",&||h.lives.root.is_mapped()&&player.is_mapped()&&chat.is_mapped());pump(800);
        assert_eq!(h.lives.fixture_default_views().unwrap(),(player.clone(),chat.clone()));let back=sample();assert_eq!(back["origin"],initial["origin"]);assert_eq!(starts.get(),0);let image=take("video-returned");pump(1300);let image_later=take("video-returned-later");assert_ne!(initial_image.as_ref(),image.as_ref());assert_ne!(image.as_ref(),image_later.as_ref());assert_eq!(sample()["controls"],true);
        assert!(Command::new("/usr/bin/grim").arg(format!("{save}/long-lives-return.png")).status().unwrap().success());
        let toggle=h.lives.fixture_video_toggle();toggle.emit_clicked();assert!(toggle.has_css_class("video-hidden"));assert!(!player.can_target());assert!(chat.is_mapped());toggle.emit_clicked();assert!(!toggle.has_css_class("video-hidden"));assert!(player.can_target());assert_eq!(starts.get(),0);
        eval(&chat,"document.querySelector('#chat-button').onclick=()=>window.fixtureChatHits=(window.fixtureChatHits||0)+1; 'installed'");
        let dims:Vec<f64>=serde_json::from_str(&eval(&chat,"JSON.stringify((()=>{let r=document.querySelector('#chat-button').getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2,innerWidth,innerHeight]})())")).unwrap();
        let rect=chat.compute_bounds(&h.page).unwrap();let x=(rect.x() as f64+dims[0]*f64::from(chat.width())/dims[2]).round() as i32;let y=height-h.page.height()+(rect.y() as f64+dims[1]*f64::from(chat.height())/dims[3]).round() as i32;
        let child=RefCell::new(Command::new(std::env::var("FIXTURE_CLICK").unwrap()).args([x.to_string(),y.to_string(),width.to_string(),height.to_string()]).spawn().unwrap());wait("chat click helper",&||child.borrow_mut().try_wait().unwrap().is_some());wait("chat hit",&||eval(&chat,"String(window.fixtureChatHits||0)")=="1");eprintln!("RETURN same_document=true current_video_snapshots_differ=true native_video_toggle=true chat_click=1 no_reload=true");
        eval(&player,"(()=>{document.querySelector('video').pause();return 'paused'})()");wait("explicit pause",&||sample()["paused"]==true);let paused=sample();nav("resumo");pump(2500);let parked=sample();assert_eq!(parked["paused"],true);assert_eq!(parked["time"],paused["time"]);nav("jogo");pump(1200);assert_eq!(sample()["paused"],true);nav("lives");wait("paused back",&||player.is_mapped());let after_pause=sample();assert_eq!(after_pause["paused"],true);assert_eq!(after_pause["time"],paused["time"]);eprintln!("PAUSE preserved=true time={}",after_pause["time"]);
        nav("resumo");let pop=h.picker.button.popover().unwrap();h.picker.button.popup();let rev=pop.child().unwrap().downcast::<gtk::Revealer>().unwrap();wait("picker",&||rev.reveals_child());let scroll=rev.child().unwrap().downcast::<gtk::ScrolledWindow>().unwrap();let vp=scroll.child().unwrap().downcast::<gtk::Viewport>().unwrap();let list=vp.child().unwrap().downcast::<gtk::ListBox>().unwrap();let b=list.row_at_index(1).unwrap();list.emit_by_name::<()>("row-activated",&[&b]);wait("account 2",&||h.toolbar.account.get()==2);assert!(player.parent().is_none());assert!(!player.is_mapped());eprintln!("ACCOUNT_CHANGE old_view_released=true account=2");
        for w in app.windows(){w.close();}
    }
    #[test]
    #[ignore="private synthetic channel change while parked"]
    fn synthetic_hidden_channel_change_revokes_old_player() {
        gtk::init().unwrap();let dir=std::env::temp_dir().join(format!("channel-change-{}",std::process::id()));crate::private_dir(&dir).unwrap();
        let app=gtk::Application::new(None::<&str>,gtk::gio::ApplicationFlags::NON_UNIQUE);app.register(gtk::gio::Cancellable::NONE).unwrap();let game=gtk::ApplicationWindow::new(&app);game.set_default_size(1024,760);game.present();build(&app,&dir,None);
        let wait=|name:&str,ready:&dyn Fn()->bool|{let end=Instant::now()+Duration::from_secs(15);while !ready()&&Instant::now()<end {while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}thread::sleep(Duration::from_millis(5));}assert!(ready(),"timeout {name}");};
        let h=CURRENT.with(|v|v.borrow_mut().take().unwrap());let nav=|name:&str|h.nav.iter().find(|(route,_)|*route==name).unwrap().1.emit_clicked();h.lives.fixture_account_session(1,webkit6::NetworkSession::new_ephemeral());wait("summary",&||h.page.is_mapped());nav("lives");wait("lives",&||h.lives.root.is_mapped());h.lives.fixture_select_alpha();let (old,_)=h.lives.fixture_default_views().unwrap();wait("player",&||!old.is_loading()&&old.title().as_deref()==Some("Vídeo neutro"));nav("resumo");wait("parked",&||!h.lives.root.is_mapped()&&old.is_mapped());let uri=old.uri().unwrap();
        let toggle=h.lives.fixture_video_toggle();toggle.emit_clicked();toggle.emit_clicked();assert!(!old.can_focus()&&!old.can_target(),"parked player cannot regain input");
        h.lives.fixture_select_kick();let selected=h.lives.fixture_current_channel();let same_uri=old.uri().as_ref()==Some(&uri);eprintln!("SYNTHETIC_HIDDEN_CHANNEL selected={selected:?} old_same_uri={same_uri} old_parent={} old_mapped={}",old.parent().is_some(),old.is_mapped());assert_eq!(selected.as_deref(),Some("beta"));assert!(!same_uri||!old.is_mapped()||old.parent().is_none(),"old channel view remains active after synthetic hidden selection");
        for w in app.windows(){w.close();}
    }
    #[test]
    #[ignore="private direct game-window capture"]
    fn parked_player_does_not_pollute_game_window_capture() {
        gtk::init().unwrap();let dir=std::env::temp_dir().join(format!("capture-isolation-{}",std::process::id()));crate::private_dir(&dir).unwrap();let app=gtk::Application::new(None::<&str>,gtk::gio::ApplicationFlags::NON_UNIQUE);app.register(gtk::gio::Cancellable::NONE).unwrap();
        let game=gtk::ApplicationWindow::new(&app);game.set_title(Some("neutral-game-capture"));game.set_decorated(false);game.set_default_size(1024,760);let area=gtk::DrawingArea::new();area.set_draw_func(|_,c,w,h|{c.set_source_rgb(0.0,0.65,0.15);c.rectangle(0.0,0.0,w as f64,h as f64);c.fill().unwrap();});game.set_child(Some(&area));game.present();build(&app,&dir,None);
        let wait=|name:&str,ready:&dyn Fn()->bool|{let end=Instant::now()+Duration::from_secs(15);while !ready()&&Instant::now()<end {while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}thread::sleep(Duration::from_millis(5));}assert!(ready(),"timeout {name}");};
        let h=CURRENT.with(|v|v.borrow_mut().take().unwrap());let nav=|name:&str|h.nav.iter().find(|(route,_)|*route==name).unwrap().1.emit_clicked();h.lives.fixture_account_session(1,webkit6::NetworkSession::new_ephemeral());wait("summary",&||h.page.is_mapped());nav("lives");wait("lives",&||h.lives.root.is_mapped());h.lives.fixture_select_alpha();let (old,_)=h.lives.fixture_default_views().unwrap();wait("player",&||!old.is_loading()&&old.title().as_deref()==Some("Vídeo neutro"));nav("jogo");wait("game",&||!h.page.is_mapped()&&game.is_mapped()&&old.is_mapped());
        fn find(node:&serde_json::Value)->Option<String>{if node["name"]=="neutral-game-capture" {return node["foreign_toplevel_identifier"].as_str().map(str::to_owned)}for key in ["nodes","floating_nodes"] {if let Some(xs)=node[key].as_array(){for x in xs {if let Some(v)=find(x){return Some(v)}}}}None}
        let json=Command::new(std::env::var("FIXTURE_SWAYMSG").unwrap()).args(["-s",&std::env::var("SWAYSOCK").unwrap(),"-r","-t","get_tree"]).output().unwrap();assert!(json.status.success());let tree:serde_json::Value=serde_json::from_slice(&json.stdout).unwrap();let id=find(&tree).expect("synthetic game lacks foreign-toplevel identifier");let path=format!("{}/direct-game-capture.png",std::env::var("FIXTURE_CAPTURE_DIR").unwrap());assert!(Command::new("/usr/bin/grim").args(["-s","1","-T",&id,&path]).status().unwrap().success());
        let out=Command::new("/usr/bin/magick").args(["identify","-format","%wx%h %k %[pixel:p{0,0}]",&path]).output().unwrap();assert!(out.status.success());let pixel=String::from_utf8(out.stdout).unwrap();eprintln!("DIRECT_GAME_CAPTURE {pixel} player_parked={}",old.is_mapped());assert_eq!(pixel,"1024x760 1 srgb(0,166,38)");for w in app.windows(){w.close();}
    }
    #[test]
    #[ignore="private summary page render and input"]
    fn parked_video_does_not_block_summary_input() {
        gtk::init().unwrap();let dir=std::env::temp_dir().join(format!("summary-isolation-{}",std::process::id()));crate::private_dir(&dir).unwrap();let app=gtk::Application::new(None::<&str>,gtk::gio::ApplicationFlags::NON_UNIQUE);app.register(gtk::gio::Cancellable::NONE).unwrap();
        let game=gtk::ApplicationWindow::new(&app);game.set_default_size(1024,760);game.present();build(&app,&dir,None);
        let wait=|name:&str,ready:&dyn Fn()->bool|{let end=Instant::now()+Duration::from_secs(15);while !ready()&&Instant::now()<end {while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}thread::sleep(Duration::from_millis(5));}assert!(ready(),"timeout {name}");};
        let pump=|ms:u64|{let end=Instant::now()+Duration::from_millis(ms);while Instant::now()<end {while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}thread::sleep(Duration::from_millis(5));}};
        let h=CURRENT.with(|v|v.borrow_mut().take().unwrap());let nav=|name:&str|h.nav.iter().find(|(route,_)|*route==name).unwrap().1.emit_clicked();h.lives.fixture_account_session(1,webkit6::NetworkSession::new_ephemeral());wait("summary",&||h.page.is_mapped());nav("lives");wait("lives",&||h.lives.root.is_mapped());h.lives.fixture_select_alpha();let (player,chat)=h.lives.fixture_default_views().unwrap();wait("player",&||!player.is_loading()&&player.title().as_deref()==Some("Vídeo neutro"));nav("resumo");wait("summary",&||h.pages.visible_child_name().as_deref()==Some("resumo")&&!h.lives.root.is_mapped());pump(1800);
        fn find(w:&gtk::Widget)->Option<gtk::ToggleButton>{if let Ok(b)=w.clone().downcast::<gtk::ToggleButton>() {if b.label().as_deref()==Some("1h") {return Some(b)}}let mut child=w.first_child();while let Some(c)=child {child=c.next_sibling();if let Some(b)=find(&c){return Some(b)}}None}
        let btn=find(h.pages.upcast_ref()).expect("summary 1h filter missing");assert!(btn.is_mapped()&&!btn.is_active());let path=format!("{}/summary-settled.png",std::env::var("FIXTURE_CAPTURE_DIR").unwrap());assert!(Command::new("/usr/bin/grim").arg(&path).status().unwrap().success());let rect=btn.compute_bounds(&h.page).unwrap();let x=(rect.x()+rect.width()/2.0).round() as i32;let y=760-h.page.height()+(rect.y()+rect.height()/2.0).round() as i32;let child=RefCell::new(Command::new(std::env::var("FIXTURE_CLICK").unwrap()).args([x.to_string(),y.to_string(),"1024".to_string(),"760".to_string()]).spawn().unwrap());wait("click helper",&||child.borrow_mut().try_wait().unwrap().is_some());wait("summary filter clicked",&||btn.is_active());assert!(player.is_mapped()&&!chat.is_mapped());eprintln!("SUMMARY_INPUT filter_1h_active=true player_parked=true chat_hidden=true screenshot={path}");for w in app.windows(){w.close();}
    }
    #[test]
    #[ignore="private real catalog timer scope reset"]
    fn real_scope_change_resets_parked_media() {
        gtk::init().unwrap();let dir=std::env::temp_dir().join(format!("real-scope-reset-{}",std::process::id()));crate::private_dir(&dir).unwrap();
        let lock=std::fs::File::create(dir.join("conta-1.lock")).unwrap();lock.try_lock().unwrap();
        let mut status=Status::default();status.connected=true;status.character=Some("Fixture".into());status.session=Some(format!("{}:1",std::process::id()));status.document_href=Some("https://pokeafk.io/".into());status.document_token=Some("old-document".into());
        let file=dir.join("conta-1-status.json");std::fs::write(&file,serde_json::to_vec(&status).unwrap()).unwrap();
        let app=gtk::Application::new(None::<&str>,gtk::gio::ApplicationFlags::NON_UNIQUE);app.register(gtk::gio::Cancellable::NONE).unwrap();let game=gtk::ApplicationWindow::new(&app);game.set_default_size(1024,760);game.present();build(&app,&dir,None);
        let wait=|name:&str,ready:&dyn Fn()->bool|{let end=Instant::now()+Duration::from_secs(15);while !ready()&&Instant::now()<end {while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}thread::sleep(Duration::from_millis(5));}assert!(ready(),"timeout {name}");};
        let pump=|ms:u64|{let end=Instant::now()+Duration::from_millis(ms);while Instant::now()<end {while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}thread::sleep(Duration::from_millis(10));}};
        let h=CURRENT.with(|v|v.borrow_mut().take().unwrap());let nav=|name:&str|h.nav.iter().find(|(route,_)|*route==name).unwrap().1.emit_clicked();h.lives.fixture_account_session(1,webkit6::NetworkSession::new_ephemeral());wait("summary",&||h.page.is_mapped());assert_eq!(load_lives_status(&dir,1).document_token.as_deref(),Some("old-document"));pump(2500);
        nav("lives");wait("lives",&||h.lives.root.is_mapped());h.lives.fixture_select_alpha();let (player,chat)=h.lives.fixture_default_views().unwrap();wait("player",&||!player.is_loading()&&player.title().as_deref()==Some("Vídeo neutro"));h.lives.fixture_hold_chat_balance();chat.load_html("<title>old-balance</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>777</span></div>",Some("https://www.twitch.tv/popout/alpha/chat?darkpopout"));
        wait("old balance result held",&||h.lives.fixture_held_chat_balance()==Some(777));
        nav("resumo");wait("parked",&||!h.lives.root.is_mapped()&&player.is_mapped());
        status.document_token=Some("new-document".into());std::fs::write(&file,serde_json::to_vec(&status).unwrap()).unwrap();assert_eq!(load_lives_status(&dir,1).document_token.as_deref(),Some("new-document"));
        wait("timer discards old media",&||h.lives.fixture_default_views().is_none()&&player.parent().is_none()&&chat.parent().is_none());assert_eq!(h.lives.fixture_current_channel(),None);h.lives.fixture_deliver_chat_balance();assert_eq!(h.lives.fixture_balance(),None);eprintln!("REAL_TIMER_SCOPE_RESET old_player_detached=true old_chat_detached=true selection_cleared=true new_document_observed=true delayed_balance_rejected=true");
        for w in app.windows(){w.close();}lock.unlock().unwrap();
    }
    #[test]
    #[ignore="private background uncovered pixel control"]
    fn parked_video_is_covered_when_game_is_absent() {
        gtk::init().unwrap();let dir=std::env::temp_dir().join(format!("empty-game-{}",std::process::id()));crate::private_dir(&dir).unwrap();let app=gtk::Application::new(None::<&str>,gtk::gio::ApplicationFlags::NON_UNIQUE);app.register(gtk::gio::Cancellable::NONE).unwrap();let game=gtk::ApplicationWindow::new(&app);game.set_default_size(1024,760);game.present();build(&app,&dir,None);
        let wait=|name:&str,ready:&dyn Fn()->bool|{let end=Instant::now()+Duration::from_secs(15);while !ready()&&Instant::now()<end {while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}thread::sleep(Duration::from_millis(5));}assert!(ready(),"timeout {name}");};let pump=|ms:u64|{let end=Instant::now()+Duration::from_millis(ms);while Instant::now()<end {while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}thread::sleep(Duration::from_millis(10));}};
        let h=CURRENT.with(|v|v.borrow_mut().take().unwrap());let nav=|name:&str|h.nav.iter().find(|(route,_)|*route==name).unwrap().1.emit_clicked();h.lives.fixture_account_session(1,webkit6::NetworkSession::new_ephemeral());wait("summary",&||h.page.is_mapped());nav("lives");wait("lives",&||h.lives.root.is_mapped());h.lives.fixture_select_alpha();let (player,_)=h.lives.fixture_default_views().unwrap();
        #[cfg(feature = "dev-logs")]
        let player = if std::env::var_os("FIXTURE_PARK_NATIVE_VIEW").is_some() {
            wait("official player published", &|| h.lives.fixture_published_channel_view().is_some());
            h.lives.fixture_published_channel_view().unwrap()
        } else {
            player
        };
        wait("player",&||!player.is_loading() && (std::env::var_os("FIXTURE_PARK_NATIVE_VIEW").is_some() || player.title().as_deref()==Some("Vídeo neutro")));nav("jogo");wait("parked",&||!h.page.is_mapped()&&player.is_mapped());assert!(!player.can_target() && !player.can_focus());game.set_visible(false);wait("empty game",&||!game.is_mapped());pump(1500);
        let eval=||->u64{let cell=Rc::new(RefCell::new(None));let save=cell.clone();player.evaluate_javascript("String(document.querySelector('video').getVideoPlaybackQuality().totalVideoFrames)",None,None,gtk::gio::Cancellable::NONE,move|r|{save.replace(Some(r.unwrap().to_str().parse::<u64>().unwrap()));});wait("video frames",&||cell.borrow().is_some());let value=cell.borrow_mut().take().unwrap();value};
        let image=|name:&str|{let p=format!("{}/{}.png",std::env::var("FIXTURE_CAPTURE_DIR").unwrap(),name);assert!(Command::new("/usr/bin/grim").arg(&p).status().unwrap().success());let o=Command::new("/usr/bin/magick").args([&p,"-crop","1024x664+0+96","+repage","-format","%#","info:"]).output().unwrap();assert!(o.status.success());String::from_utf8(o.stdout).unwrap()};
        let a=eval();let before=image("empty-game-before");pump(2200);let b=eval();let after=image("empty-game-after");eprintln!("EMPTY_GAME frames={a}->{b} same_visible_background={} player_mapped={}",before==after,player.is_mapped());assert!(b>a);assert_eq!(before,after,"parked video changed visible grid pixels");for w in app.windows(){w.close();}
    }
}
