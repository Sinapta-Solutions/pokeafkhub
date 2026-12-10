#[cfg(feature = "dev-logs")]
use crate::chrome_log::ActivityPanel;
use crate::{chrome_lives, chrome_pages};
use crate::chrome_restock::{
    LiveDiscoveryResult, LiveDiscoveryStatus, LiveDiscoveryTicket, Status,
    live_catalog_discovery_ready, live_playback_preference, load_control, load_lives_status, load_status,
    valid_avatar,
};
use crate::chrome_update::{self, DOWNLOAD, DownloadProgress, MAX_NOTES, ReleaseNotes};
use gtk::{cairo, prelude::*};
use gtk4 as gtk;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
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

struct LiveCatalogWork {
    ticket: LiveDiscoveryTicket,
    started: Instant,
}

// One request follows the lifetime of one game document.
#[derive(Default)]
struct LiveCatalogAccount {
    scope: Option<LiveListScope>,
    work: Option<LiveCatalogWork>,
    cached: Option<(Instant, LiveDiscoveryResult)>,
    fresh_until: [Option<Instant>; 2],
    last_observed: [Option<u64>; 2],
    next_scan: Option<Instant>,
    failures: u8,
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
            let _ = crate::chrome_restock::cancel_live_discovery(dir, &work.ticket);
        }
    }

    fn sync_scope(&mut self, dir: &Path, scope: Option<LiveListScope>) -> bool {
        if self.scope == scope {
            return false;
        }
        self.cancel(dir);
        *self = Self { scope, ..Self::default() };
        true
    }

    fn retry(&mut self) {
        self.failures = self.failures.saturating_add(1);
        self.next_scan = Some(Instant::now() + live_catalog_retry_delay(self.failures));
    }

    fn cached(&self) -> Option<&LiveDiscoveryResult> {
        self.cached.as_ref()
            .filter(|_| self.fresh_until.iter().flatten().all(|until| *until > Instant::now()))
            .map(|(_, result)| result)
    }

    fn expire(&mut self) -> bool {
        let Some((_, result)) = self.cached.as_mut() else { return false };
        let now = Instant::now();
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
            if at > now_wall || now_wall - at >= LIVE_CATALOG_CACHE_AGE.as_millis() as u64
                || self.last_observed[index].is_some_and(|previous| at <= previous) { continue }
            for url in old_urls.iter() { aggregate.viewers.remove(url); }
            *old_urls = new_urls.clone();
            for url in new_urls {
                if let Some(count) = incoming.viewers.get(url) { aggregate.viewers.insert(url.clone(), *count); }
            }
            *old_at = Some(at);
            self.last_observed[index] = Some(at);
            self.fresh_until[index] = Some(now + LIVE_CATALOG_CACHE_AGE - Duration::from_millis(now_wall - at));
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

    fn tick(
        &mut self,
        dir: &Path,
        current: &Status,
        foreground: bool,
        can_request: bool,
    ) -> Option<LiveCatalogEvent> {
        if self.expire() { return Some(LiveCatalogEvent::Updated); }
        let scope = self.scope.as_ref()?;
        let account = scope.account;
        if !foreground && !live_playback_preference(dir, account, &scope.character) {
            self.cancel(dir);
            self.next_scan = None;
            return None;
        }

        if let Some(work) = self.work.take() {
            return match crate::chrome_restock::poll_live_discovery(dir, &work.ticket) {
                Ok(Some(result)) => {
                    let current = load_status(dir, account);
                    if LiveListScope::current(account, &current).as_ref() != Some(scope) {
                        self.cached = None;
                        return Some(LiveCatalogEvent::Waiting);
                    }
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
                    self.work = Some(work);
                    None
                }
                Ok(None) | Err(_) => {
                    self.work = Some(work);
                    self.cancel(dir);
                    self.retry();
                    Some(LiveCatalogEvent::Failed("Não foi possível atualizar os canais."))
                }
            };
        }

        if !can_request || self.next_scan.is_some_and(|at| Instant::now() < at) {
            return None;
        }
        if !live_catalog_discovery_ready(dir, account, current) {
            self.next_scan = Some(Instant::now() + live_catalog_retry_delay(self.failures.max(1)));
            return Some(LiveCatalogEvent::Waiting);
        }
        match crate::chrome_restock::request_live_discovery(dir, account) {
            Ok(ticket) => {
                self.work = Some(LiveCatalogWork { ticket, started: Instant::now() });
                Some(LiveCatalogEvent::Requested)
            }
            Err(_) => {
                self.retry();
                Some(LiveCatalogEvent::Failed("Não foi possível iniciar a atualização dos canais."))
            }
        }
    }
}

fn live_catalog_retry_delay(failures: u8) -> Duration {
    Duration::from_secs([5, 15, 30, 60][usize::from(failures.saturating_sub(1).min(3))])
}

const LIVE_CATALOG_REFRESH_INTERVAL: Duration = Duration::from_secs(30);
const LIVE_CATALOG_CACHE_AGE: Duration = Duration::from_secs(120);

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

fn show_grid_background(app: &gtk::Application) {
    let pattern = match grid_texture() {
        Ok(pattern) => pattern,
        Err(error) => {
            eprintln!("Textura da grade do Hub: {error}");
            return;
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
    let show_page: Rc<dyn Fn(&'static str)> = {
        let page_window = page_window.clone();
        let pages = pages.clone();
        let nav = nav.clone();
        Rc::new(move |route| {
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
                pages.set_visible_child_name(route);
                page_window.set_visible(true);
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
    let summary = crate::chrome_summary::build(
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
    );
    pages.add_named(&summary, Some("resumo"));
    let settings = chrome_pages::frame("Ajustes");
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

    show_grid_background(app);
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
    gtk::glib::timeout_add_seconds_local(2, move || {
        profiles_tick.refresh(&catalog_toolbar);
        #[cfg(feature = "dev-logs")]
        log.refresh_if_changed(&activity_dir);

        let account = catalog_toolbar.account.get();
        let focused = usize::from(account - 1);
        let statuses: [_; 4] = std::array::from_fn(|index| load_lives_status(&catalog_dir, index as u8 + 1));
        let scope_changed = std::array::from_fn::<_, 4, _>(|index| {
            let scope = LiveListScope::current(index as u8 + 1, &statuses[index]);
            catalogs[index].sync_scope(&catalog_dir, scope)
        });
        for (index, changed) in scope_changed.iter().enumerate() {
            if *changed { lives.forget_saved_selection(index as u8 + 1); }
        }
        let account_changed = lives_account_changed.replace(false);

        #[cfg(feature = "dev-logs")]
        let log_visible = log_window
            .upgrade()
            .is_some_and(|window| window.is_visible());
        #[cfg(not(feature = "dev-logs"))]
        let log_visible = false;
        let lives_selected = page_window_tick
            .upgrade()
            .is_some_and(|window| window.is_visible())
            && pages_tick.visible_child_name().as_deref() == Some("lives")
            && !profiles_tick.is_open()
            && !log_visible;

        if scope_changed[focused] && !account_changed {
            lives.reset(account);
        }
        let show_cached = account_changed || (lives_selected && !was_selected);
        if show_cached || scope_changed[focused] {
            if lives_selected && catalogs[focused].cached().is_none() {
                catalogs[focused].next_scan = None;
            }
            catalog_error_shown = false;
            last_catalog_notice = None;
        }
        was_selected = lives_selected;

        if lives_selected {
            let scope = catalogs[focused].scope.as_ref();
            lives.set_auto_scope(account, scope.map(|scope| {
                (scope.character.as_str(), scope.session.as_str())
            }));
            if show_cached && let Some(result) = catalogs[focused].cached() {
                lives.update_catalog(&result.twitch, &result.kick, &result.viewers,
                    result.status == LiveDiscoveryStatus::Complete);
            }
        }

        let mut event = None;
        let mut can_request = !catalogs.iter().any(|catalog| catalog.work.is_some());
        let slots = catalogs.len();
        let start = next_background_slot;
        let background = (0..slots).map(move |offset| (start + offset) % slots);
        for index in std::iter::once(focused).chain(background.filter(|index| *index != focused)) {
            let update = catalogs[index].tick(
                &catalog_dir, &statuses[index], index == focused && lives_selected, can_request,
            );
            if matches!(update, Some(LiveCatalogEvent::Requested)) {
                can_request = false;
                if index != focused {
                    next_background_slot = (index + 1) % catalogs.len();
                }
            }
            if index == focused {
                event = update;
            }
        }

        if lives_selected {
            let mut notice = |message| {
                if last_catalog_notice.replace(message) != Some(message)
                    && !lives.error.root.is_visible()
                {
                    lives.error.inform(message);
                }
            };
            match event {
                Some(LiveCatalogEvent::Updated) => {
                    if let Some(result) = catalogs[focused].cached() {
                        lives.update_catalog(&result.twitch, &result.kick, &result.viewers,
                            result.status == LiveDiscoveryStatus::Complete);
                    }
                    catalog_error_shown = false;
                }
                Some(LiveCatalogEvent::Requested) => {
                    lives.catalog_waiting();
                    notice("Carregando canais parceiros…");
                }
                Some(LiveCatalogEvent::Waiting) => notice("Aguardando o Jogo ficar livre."),
                Some(LiveCatalogEvent::Failed(message)) => {
                    lives.catalog_waiting();
                    if !catalog_error_shown {
                        lives.error.show(message, "Vamos tentar de novo.");
                        catalog_error_shown = true;
                    }
                }
                None if catalogs[focused].scope.is_none() => notice(if statuses[focused].connected {
                    "Aguardando confirmação do Jogo para carregar as lives."
                } else {
                    "A conta selecionada está desconectada."
                }),
                None => {}
            }
        }
        gtk::glib::ControlFlow::Continue
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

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
            catalog.tick(&dir, &status, true, true),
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
            assert!(matches!(catalog.tick(&dir, &status, true, true), Some(LiveCatalogEvent::Requested)));
            let ticket = &catalog.work.as_ref().unwrap().ticket;
            let result = serde_json::json!({ "id":ticket.id, "account":1, "session":"100:1", "expires":serde_json::to_value(ticket)?["expires"],
                "document_href":"https://pokeafk.io/", "document_token":"document-1", "status":state, "restored":true,
                "twitch":twitch, "kick":kick, "viewers":{}, "platform_captured_at":times });
            fs::remove_file(dir.join("conta-1-buscar-lives.json"))?;
            fs::write(dir.join("conta-1-buscar-lives-resultado.json"), serde_json::to_vec(&result)?)?;
            assert!(matches!(catalog.tick(&dir, &status, true, true), Some(LiveCatalogEvent::Updated)));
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
        assert!(matches!(catalog.tick(&dir, &status, true, false), Some(LiveCatalogEvent::Updated)), "expiry must publish without another result");
        assert!(catalog.cached().unwrap().twitch.is_empty());
        assert!(catalog.cached().unwrap().kick.is_empty());
        assert!(!catalog.merge(old), "expired data cannot be revived by repeating the old feed");
        assert!(catalog.cached().unwrap().kick.is_empty());
        assert_eq!(catalog.scope, LiveListScope::current(1, &status), "expiry must not reset account scope");
        fs::remove_dir_all(dir)
    }

    #[test]
    fn auto_catalog_follows_its_own_account_and_document() -> io::Result<()> {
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

        assert!(one.tick(&dir, &atlas, false, true).is_none());
        assert!(!first.exists());
        crate::chrome_restock::save_live_playback_preference(&dir, 1, "Atlas", "100:1", true)?;
        assert!(matches!(one.tick(&dir, &atlas, false, true), Some(LiveCatalogEvent::Requested)));
        assert!(first.is_file());
        assert!(two.tick(&dir, &boreal, true, false).is_none());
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
        assert!(matches!(one.tick(&dir, &atlas, false, true), Some(LiveCatalogEvent::Updated)));
        assert_eq!(one.cached.as_ref().unwrap().1.twitch, ["https://www.twitch.tv/atlas"]);
        assert!(two.cached.is_none());
        one.next_scan = None;
        assert!(matches!(one.tick(&dir, &atlas, false, true), Some(LiveCatalogEvent::Requested)));
        let mut unknown = complete;
        unknown["id"] = serde_json::json!(one.work.as_ref().unwrap().ticket.id);
        unknown["expires"] = serde_json::to_value(&one.work.as_ref().unwrap().ticket)?["expires"].clone();
        unknown["status"] = serde_json::json!("unknown");
        unknown["twitch"] = serde_json::json!([]);
        unknown["platform_captured_at"] = serde_json::json!({});
        fs::remove_file(&first)?;
        fs::write(dir.join("conta-1-buscar-lives-resultado.json"), serde_json::to_vec(&unknown)?)?;
        let collected_at = one.cached.as_ref().unwrap().0;
        assert!(one.tick(&dir, &atlas, false, true).is_none());
        assert_eq!(one.cached.as_ref().unwrap().0, collected_at);
        assert_eq!(one.cached().unwrap().twitch, ["https://www.twitch.tv/atlas"]);
        assert!(matches!(two.tick(&dir, &boreal, true, true), Some(LiveCatalogEvent::Requested)));
        assert!(second.is_file());

        let reloaded = write_status(1, "Atlas".into(), "100:1".into(), "new-document".into())?;
        assert!(one.sync_scope(&dir, LiveListScope::current(1, &reloaded)));
        assert!(one.cached.is_none());
        assert!(matches!(one.tick(&dir, &reloaded, false, true), Some(LiveCatalogEvent::Requested)));
        assert!(first.is_file());
        crate::chrome_restock::save_live_playback_preference(&dir, 1, "Atlas", "100:1", false)?;
        assert!(one.tick(&dir, &reloaded, false, true).is_none());
        assert!(!first.exists());
        assert!(second.is_file());

        assert!(two.sync_scope(&dir, None));
        assert!(!second.exists());
        fs::remove_dir_all(dir)
    }

    #[test]
    fn auto_driver_uses_real_catalog_and_persisted_account_preference() -> io::Result<()> {
        use crate::chrome_lives_auto::{Auto, Channel, Platform, Player, Scope, Snapshot};
        #[derive(Default)]
        struct Fake { starts: Vec<(u8, String)>, closes: Vec<(u8, String)> }
        impl Player for Fake {
            type Handle = (u8, String);
            type Error = io::Error;
            fn start(&mut self, scope: &Scope, channel: &Channel) -> io::Result<Self::Handle> {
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
            let result = catalog.cached()?;
            let expires = result.confirmed_until(account, &status, now)?;
            let scope = Scope { account, character: current.character, session: current.session,
                document_href: current.href, document_token: current.token };
            let channels = [(Platform::Twitch, &result.twitch), (Platform::Kick, &result.kick)]
                .into_iter().flat_map(|(platform, urls)| urls.iter().map(move |url| Channel { platform, url: url.clone() })).collect();
            Some(Snapshot { preference_enabled: live_playback_preference(dir, account, &scope.character),
                current: scope.clone(), catalog_scope: scope, bridge_valid_until: expires,
                catalog_valid_until: expires, complete: true, twitch_supported: true, kick_supported: true, channels })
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
            assert!(matches!(catalog.tick(dir, s, false, true), Some(LiveCatalogEvent::Requested)));
            let ticket = &catalog.work.as_ref().unwrap().ticket;
            let result = serde_json::json!({ "id":ticket.id, "account":account, "session":s.session,
                "expires":serde_json::to_value(ticket)?["expires"], "document_href":s.document_href, "document_token":s.document_token,
                "status":"complete", "restored":true,
                "twitch":["https://www.twitch.tv/a", "https://www.twitch.tv/b", "https://www.twitch.tv/c"],
                "kick":["https://kick.com/a", "https://kick.com/b", "https://kick.com/c"], "viewers":{},
                "platform_captured_at":{"twitch":UNIX_EPOCH.elapsed().unwrap().as_millis() as u64,"kick":UNIX_EPOCH.elapsed().unwrap().as_millis() as u64} });
            fs::remove_file(dir.join(format!("conta-{account}-buscar-lives.json")))?;
            fs::write(dir.join(format!("conta-{account}-buscar-lives-resultado.json")), serde_json::to_vec(&result)?)?;
            assert!(matches!(catalog.tick(dir, s, false, true), Some(LiveCatalogEvent::Updated)));
            Ok(())
        }
        let dir = env_fixture("auto-driver")?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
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
        let deadline = snapshot(&dir, 1, &catalogs[0], now).unwrap().bridge_valid_until;
        assert!(snapshot(&dir, 1, &catalogs[0], deadline).is_none());
        auto.reconcile(1, snapshot(&dir, 1, &catalogs[0], deadline).as_ref(), deadline)?;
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
        restarted.reconcile(2, snapshot(&dir, 2, &fresh, now + 60).as_ref(), now + 60)?;
        assert_eq!(restarted.player.closes.len(), 8);
        fs::remove_dir_all(dir)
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
