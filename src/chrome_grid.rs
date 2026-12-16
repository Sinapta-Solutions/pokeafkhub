#[cfg(all(feature = "toolbar", any(test, feature = "lives-media")))]
mod chrome_lives_auto;
mod chrome_activity;
mod chrome_dashboard;
#[cfg(all(feature = "toolbar", feature = "dev-logs"))]
mod chrome_log;
#[cfg(feature = "toolbar")]
mod chrome_pages;
#[cfg(feature = "toolbar")]
mod chrome_lives;
#[cfg(feature = "lives-media")]
mod chrome_lives_media;
#[cfg(all(feature = "lives-media", any(test, feature = "dev-logs")))]
mod chrome_lives_chest;
mod chrome_restock;
mod chrome_telemetry;
#[cfg(feature = "toolbar")]
mod chrome_summary;
#[cfg(feature = "toolbar")]
mod chrome_toolbar;
mod chrome_update;
#[cfg(feature = "dev-logs")]
mod chrome_window_capture;
use chrome_update::Installation;
use pokeafk_hub::restock;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::env;
use std::fs::{self, DirBuilder, File};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const CHROME: &str = "/usr/bin/google-chrome-stable";
const APP_ID: &str = "chrome-pokeafk.io__-Default";
const GAME: &str = "https://pokeafk.io/#play";
const SWAY_CONFIG: &str = r#"
    swaybg_command -
    default_border none
    default_floating_border none
    gaps inner 8
    xwayland disable
    focus_follows_mouse no
    mouse_warping none
    seat * xcursor_theme Adwaita 24
    for_window [app_id="^google-chrome$"] floating enable, resize set 1080 780, move position center
    workspace 1
"#;

#[derive(Serialize, Deserialize)]
struct Ready {
    pid: u32,
    profiles: PathBuf,
    #[serde(default)]
    server: u32,
    #[serde(default)]
    build: Option<String>,
}

#[derive(Deserialize)]
struct HostWindow {
    address: String,
    pid: u32,
    class: String,
    mapped: bool,
    #[serde(rename = "initialTitle")]
    initial_title: Option<String>,
    at: [i32; 2],
    size: [i32; 2],
    monitor: i32,
    workspace: Workspace,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
struct Workspace {
    id: i32,
    name: String,
}

impl Workspace {
    fn selector(&self) -> Result<String, String> {
        if self.id > 0 {
            return Ok(self.id.to_string());
        }
        if self.name.is_empty() || self.name.chars().any(char::is_control) {
            return Err("Área de trabalho inválida.".into());
        }
        if self.name.starts_with("special:") {
            Ok(self.name.clone())
        } else {
            Ok(format!("name:{}", self.name))
        }
    }
}

#[derive(Deserialize)]
struct HostMonitor {
    id: i32,
    scale: f64,
}

#[derive(Deserialize)]
struct SwayOutput {
    name: String,
    scale: f64,
    current_mode: Option<OutputMode>,
}

#[derive(Deserialize)]
struct OutputMode {
    width: i32,
    height: i32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
struct Rect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[derive(Deserialize)]
struct Node {
    id: u32,
    focused: bool,
    pid: Option<u32>,
    app_id: Option<String>,
    #[serde(default)]
    visible: Option<bool>,
    #[cfg_attr(not(feature = "dev-logs"), allow(dead_code))]
    #[serde(default)]
    foreign_toplevel_identifier: Option<String>,
    rect: Rect,
    nodes: Vec<Node>,
    floating_nodes: Vec<Node>,
}

impl Node {
    fn descendants(&self) -> Box<dyn Iterator<Item = &Node> + '_> {
        Box::new(
            std::iter::once(self).chain(
                self.nodes
                    .iter()
                    .chain(&self.floating_nodes)
                    .flat_map(Node::descendants),
            ),
        )
    }

    fn chrome(&self) -> impl Iterator<Item = &Node> {
        self.descendants()
            .filter(|node| node.app_id.as_deref() == Some(APP_ID))
    }
}

#[derive(Serialize, Deserialize)]
struct Runtime {
    sway: PathBuf,
    swaymsg: PathBuf,
    libs: Option<PathBuf>,
}

impl Runtime {
    fn installed(data: &Path, bundled: Option<PathBuf>) -> Result<Self, String> {
        if let Some(runtime) = bundled {
            return Ok(Self {
                sway: runtime.join("sway"),
                swaymsg: runtime.join("swaymsg"),
                libs: Some(runtime.join("lib-hub-dpi")),
            });
        }
        let local = data.join("pokeafk-hub-build/sway/usr");
        let dpi_lib = local.join("lib-hub-dpi");
        let libs = if dpi_lib.join("libwlroots-0.20.so").is_file() {
            dpi_lib
        } else {
            local.join("lib")
        };
        for (bin, libs) in [(local.join("bin"), Some(libs)), ("/usr/bin".into(), None)] {
            let sway = bin.join("sway");
            let swaymsg = bin.join("swaymsg");
            if sway.is_file() && swaymsg.is_file() {
                return Ok(Self {
                    sway,
                    swaymsg,
                    libs,
                });
            }
        }
        Err("O runtime Wayland do Hub (Sway) não foi encontrado.".into())
    }

    fn command(&self, path: &Path) -> Command {
        let mut command = Command::new(path);
        command.env_remove(BACKGROUND_LOCK_ENV);
        if let Some(libs) = &self.libs {
            command.env("LD_LIBRARY_PATH", libs);
        }
        command
    }

    fn supports_background_title(&self) -> Result<(), String> {
        let mut command = self.command(Path::new("/usr/bin/timeout"));
        command.arg("2s").arg(&self.sway).arg("--version")
            .env("POKEHUB_WAYLAND_TITLE_PROBE", "1")
            .env_remove("POKEHUB_STATUS_FD_V1");
        if output(&mut command, None)?.lines().any(|line| line == "POKEHUB_WAYLAND_TITLE_V2") {
            Ok(())
        } else {
            Err("O Sway selecionado pelo Hub não oferece abertura protegida em segundo plano.".into())
        }
    }

    fn sway_command(&self, config: &Path, session: &Path, parent_display: &Path, log: File) -> Command {
        let mut command = self.command(&self.sway);
        command
            .args(["--config"])
            .arg(config)
            .env("XDG_RUNTIME_DIR", session)
            .env("WAYLAND_DISPLAY", parent_display)
            .env("WLR_BACKENDS", "wayland")
            .env("WLR_WL_OUTPUTS", "1")
            // Keep game frames advancing behind opaque Hub pages.
            .env("WLR_SCENE_DISABLE_VISIBILITY", "1")
            // Draw the pointer in the Hub frame instead of passing its image to the outer compositor.
            .env("WLR_NO_HARDWARE_CURSORS", "1")
            .env_remove("SWAYSOCK")
            .env_remove("WAYLAND_SOCKET")
            .env_remove("DISPLAY")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(log));
        command
    }

    fn msg<T: DeserializeOwned>(&self, socket: &Path, args: &[&str]) -> Result<T, String> {
        let out = output(
            self.command(Path::new("/usr/bin/timeout"))
                .arg("2s")
                .arg(&self.swaymsg)
                .arg("-s")
                .arg(socket)
                .arg("--raw")
                .args(args),
            None,
        )?;
        serde_json::from_str(&out).map_err(|e| format!("Resposta do Sway inválida: {e}"))
    }

    fn dispatch(&self, socket: &Path, action: &str) -> Result<(), String> {
        let results: Vec<Value> = self.msg(socket, &[action])?;
        if results.iter().all(|result| result["success"] == true) && !results.is_empty() {
            Ok(())
        } else {
            Err(format!("Sway recusou o comando: {results:?}"))
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Diagnostic {
    category: &'static str,
    code: Option<i32>,
    signal: Option<i32>,
}

impl Diagnostic {
    fn category(category: &'static str) -> Self {
        Self { category, code: None, signal: None }
    }

    fn query_ok(category: &'static str) -> Self {
        Self { category, code: Some(0), signal: None }
    }

    fn exited(status: std::process::ExitStatus) -> Self {
        Self { category: "process_exit", code: status.code(), signal: status.signal() }
    }
}

fn write_diagnostic(writer: &mut impl Write, elapsed: Duration, stage: &str, state: Diagnostic) {
    let _ = writeln!(writer, "Hub diagnóstico: t_us={} etapa={} categoria={} codigo={:?} sinal={:?}",
        elapsed.as_micros(), stage, state.category, state.code, state.signal);
}

fn diagnostic_at(elapsed: Duration, stage: &str, state: Diagnostic) {
    write_diagnostic(&mut io::stderr(), elapsed, stage, state);
}

fn diagnostic(start: Instant, stage: &str, state: Diagnostic) {
    diagnostic_at(start.elapsed(), stage, state);
}

#[derive(Clone, Copy)]
struct QueryObservation {
    before: Duration,
    completed: Duration,
    result: Diagnostic,
}

#[derive(Default)]
struct WatchDiagnostics {
    last_query: Option<QueryObservation>,
    query_pending: bool,
    previous_query: Option<Diagnostic>,
    previous_child: Option<Diagnostic>,
}

impl WatchDiagnostics {
    fn latest_query(&mut self, writer: &mut impl Write) {
        if self.query_pending && let Some(query) = self.last_query {
            write_diagnostic(writer, query.before, "compositor_before_query", Diagnostic::category("alive"));
            write_diagnostic(writer, query.completed, "host_query", query.result);
            self.query_pending = false;
        }
    }

    fn query(&mut self, writer: &mut impl Write, query: QueryObservation) -> bool {
        let changed = self.previous_query != Some(query.result);
        self.last_query = Some(query);
        self.query_pending = true;
        if changed {
            self.latest_query(writer);
            self.previous_query = Some(query.result);
        }
        changed
    }

    fn child(&mut self, writer: &mut impl Write, elapsed: Duration, stage: &str,
             state: Diagnostic, force: bool, query_already_reported: bool) {
        if self.previous_child != Some(state) || force {
            if !query_already_reported && state.category != "alive" {
                self.latest_query(writer);
            }
            write_diagnostic(writer, elapsed, stage, state);
            self.previous_child = Some(state);
        }
    }
}

fn output(command: &mut Command, mut observed: Option<&mut Diagnostic>) -> Result<String, String> {
    let out = command.output().map_err(|e| {
        if let Some(state) = observed.as_deref_mut() { *state = Diagnostic::category("command_output_error"); }
        format!("{:?}: {e}", command.get_program())
    })?;
    if !out.status.success() {
        if let Some(state) = observed.as_deref_mut() { *state = Diagnostic::exited(out.status); }
        let detail = if out.stderr.is_empty() {
            &out.stdout
        } else {
            &out.stderr
        };
        return Err(format!(
            "{:?}: {}",
            command.get_program(),
            String::from_utf8_lossy(detail).trim()
        ));
    }
    String::from_utf8(out.stdout).map_err(|e| {
        if let Some(state) = observed { *state = Diagnostic::query_ok("invalid_utf8"); }
        e.to_string()
    })
}

fn hypr(args: &[&str]) -> Result<String, String> {
    hypr_observed(args, None)
}

fn hypr_observed(args: &[&str], observed: Option<&mut Diagnostic>) -> Result<String, String> {
    output(
        Command::new("/usr/bin/timeout")
            .args(["2s", "hyprctl"])
            .args(args),
        observed,
    )
}

fn host_dispatch(action: &str) -> Result<(), String> {
    let result = hypr(&["dispatch", action])?;
    if result.trim() == "ok" {
        Ok(())
    } else {
        Err(result)
    }
}

fn active_workspace() -> Result<Workspace, String> {
    serde_json::from_str(&hypr(&["-j", "activeworkspace"])?)
        .map_err(|e| format!("Não foi possível identificar a área de trabalho atual: {e}"))
}

const BACKGROUND_TITLE_ENV: &str = "POKEHUB_WAYLAND_TITLE";
const BACKGROUND_LOCK_ENV: &str = "POKEHUB_BACKGROUND_LOCK_FD";

fn inherit_background_lock(command: &mut Command, lock: &File, parent: Option<u32>) {
    let fd = lock.as_raw_fd();
    command.env(BACKGROUND_LOCK_ENV, fd.to_string());
    unsafe {
        command.pre_exec(move || {
            // The lock must survive exec but must not leak to browser children.
            if fcntl(fd, 2, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            if let Some(parent) = parent {
                // PR_SET_PDEATHSIG. Check the parent again after installing the guard.
                if prctl(1, 9usize, 0usize, 0usize, 0usize) == -1 {
                    return Err(io::Error::last_os_error());
                }
                if getppid() as u32 != parent {
                    return Err(io::Error::from(io::ErrorKind::BrokenPipe));
                }
            }
            Ok(())
        });
    }
}

fn background_lock_from_launcher(dir: &Path) -> io::Result<File> {
    let fd = env::var(BACKGROUND_LOCK_ENV).ok().and_then(|value| value.parse::<i32>().ok())
        .filter(|fd| *fd >= 3)
        .ok_or_else(|| io::Error::other("A abertura protegida chegou sem a trava."))?;
    if unsafe { fcntl(fd, 2, 1) } == -1 {
        return Err(io::Error::last_os_error());
    }
    let file = unsafe { File::from_raw_fd(fd) };
    let expected = fs::metadata(dir.join("background-launch.lock"))?;
    let actual = file.metadata()?;
    if (expected.dev(), expected.ino()) != (actual.dev(), actual.ino()) {
        return Err(io::Error::other("A trava da abertura protegida não corresponde à sessão."));
    }
    Ok(file)
}

fn protected_launch_rule(dir: &Path, workspace: &Workspace) -> Result<String, String> {
    let workspace = serde_json::to_string(&format!("{} silent", workspace.selector()?))
        .map_err(|error| error.to_string())?;
    let mut random = [0u8; 12];
    File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut random))
        .map_err(|error| error.to_string())?;
    let mut title = String::from("PokeHUB-");
    for byte in random {
        use std::fmt::Write as _;
        write!(title, "{byte:02x}").unwrap();
    }
    let generation_path = dir.join("background-launch.generation");
    let saved = match fs::read_to_string(&generation_path) {
        Ok(value) => value.parse::<u64>().map_err(|error| error.to_string())?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error.to_string()),
    };
    // The Lua number representation is exact only up to this bound.
    let generation = saved.checked_add(1).filter(|value| *value < (1 << 53))
        .ok_or("A geração de abertura protegida excedeu o limite.")?;
    chrome_update::publish(dir, "background-launch.generation", &generation.to_string())
        .map_err(|error| error.to_string())?;
    let command = format!(r#"
        if (pokehub_background_generation or 0) >= {generation} then return end
        pokehub_background_generation = {generation}
        if pokehub_background_launch_v2 then
            pokehub_background_launch_v2.finish()
        end
        local rule = hl.window_rule({{
            name = "pokehub-background-launch-v2",
            match = {{class = "^wlroots$", initial_title = "^{title}$"}},
            workspace = {workspace}, no_initial_focus = true,
            suppress_event = "activate activatefocus",
        }})
        local current = {{title = "{title}"}}
        local subscription
        function current.finish()
            if pokehub_background_launch_v2 ~= current then return end
            rule:set_enabled(false)
            if subscription then subscription:remove() end
            pokehub_background_launch_v2 = nil
        end
        pokehub_background_launch_v2 = current
        subscription = hl.on("window.open", function(window)
            if window.initial_class == "wlroots" and window.initial_title == "{title}" then
                hl.timer(current.finish, {{timeout = 1, type = "oneshot"}})
            end
        end)
    "#);
    if let Err(error) = hypr(&["eval", &command]) {
        release_launch_rule(&title);
        return Err(error);
    }
    let observed = hypr(&["repl", "pokehub_background_launch_v2 and pokehub_background_launch_v2.title"]);
    if !observed.is_ok_and(|value| value.trim().trim_matches('"') == title) {
        release_launch_rule(&title);
        return Err("Não foi possível confirmar a regra temporária de abertura do Hub.".into());
    }
    Ok(title)
}

fn release_launch_rule(title: &str) {
    let command = format!(
        "local current = pokehub_background_launch_v2; if current and current.title == '{title}' then current.finish() end"
    );
    if let Err(error) = hypr(&["eval", &command]) {
        eprintln!("Proteção temporária de abertura do Hub: {error}");
    }
}

fn active_window_address() -> Result<Option<String>, String> {
    #[derive(Deserialize)]
    struct ActiveWindow {
        address: Option<String>,
    }

    serde_json::from_str::<ActiveWindow>(&hypr(&["-j", "activewindow"])?)
        .map(|window| window.address)
        .map_err(|error| format!("Não foi possível identificar a janela em foco: {error}"))
}

fn place_host_on(target: &HostWindow, workspace: &Workspace, focus: bool) -> Result<(), String> {
    for action in host_placement_actions(target, workspace, focus)? {
        host_dispatch(&action)?;
    }
    Ok(())
}

fn host_placement_actions(
    target: &HostWindow,
    workspace: &Workspace,
    focus: bool,
) -> Result<Vec<String>, String> {
    let address = &target.address;
    let mut actions = Vec::with_capacity(2);
    if target.workspace != *workspace {
        let workspace = serde_json::to_string(&workspace.selector()?).map_err(|e| e.to_string())?;
        actions.push(format!(
            "hl.dsp.window.move({{window='address:{address}', workspace={workspace}, follow=false}})"
        ));
    }
    if focus {
        actions.push(format!("hl.dsp.focus({{window='address:{address}'}})"));
    }
    Ok(actions)
}

fn host_window(pid: u32) -> Result<Option<HostWindow>, String> {
    host_window_observed(pid, &mut Diagnostic::category("unknown"))
}

fn host_window_observed(pid: u32, observed: &mut Diagnostic) -> Result<Option<HostWindow>, String> {
    let clients: Vec<HostWindow> = serde_json::from_str(&hypr_observed(&["-j", "clients"], Some(&mut *observed))?)
        .map_err(|e| {
            *observed = Diagnostic::query_ok("invalid_json");
            format!("Hyprland retornou uma lista de janelas inválida: {e}")
        })?;
    let mut matches = clients
        .into_iter()
        .filter(|w| w.pid == pid && w.class == "wlroots" && w.mapped);
    let Some(window) = matches.next() else {
        *observed = Diagnostic::query_ok("window_absent_or_unmapped");
        return Ok(None);
    };
    let address = window.address.strip_prefix("0x").unwrap_or("");
    if matches.next().is_some()
        || address.is_empty()
        || !address.bytes().all(|b| b.is_ascii_hexdigit())
    {
        *observed = Diagnostic::query_ok("window_ambiguous_or_invalid");
        return Err("O Hub esperava uma única janela do compositor interno.".into());
    }
    *observed = Diagnostic::query_ok("window_present");
    Ok(Some(window))
}

fn render_size(size: [i32; 2], scale: f64) -> Option<[i32; 2]> {
    // Round up so Sway's integer logical size retains the full window area.
    let [width, height] = size.map(|length| (f64::from(length) * scale).ceil());
    let allowed = 1.0..=f64::from(i32::MAX);
    (scale > 0.0 && allowed.contains(&width) && allowed.contains(&height))
        .then_some([width as i32, height as i32])
}

fn sync_output(runtime: &Runtime, socket: &Path, host: &HostWindow) -> Result<(), String> {
    if !runtime
        .libs
        .as_ref()
        .is_some_and(|path| path.ends_with("lib-hub-dpi"))
    {
        return Ok(());
    }
    let monitors: Vec<HostMonitor> =
        serde_json::from_str(&hypr(&["-j", "monitors"])?).map_err(|e| e.to_string())?;
    let Some(monitor) = monitors.iter().find(|monitor| monitor.id == host.monitor) else {
        return Ok(());
    };
    let scale = monitor.scale;
    let [width, height] = render_size(host.size, scale).ok_or("Resolução do Hub inválida.")?;
    let outputs: Vec<SwayOutput> = runtime.msg(socket, &["-t", "get_outputs"])?;
    let Some(output) = outputs.iter().find(|output| output.name == "WL-1") else {
        return Ok(());
    };
    // A Wayland configure can replace the mode even with the same host size.
    if (output.scale - scale).abs() < 0.001
        && output
            .current_mode
            .as_ref()
            .is_some_and(|mode| mode.width == width && mode.height == height)
    {
        return Ok(());
    }
    runtime.dispatch(
        socket,
        &format!("output WL-1 mode --custom {width}x{height} scale {scale}"),
    )
}

struct Restart {
    id: String,
    workspace: Workspace,
    was_focused: bool,
    _launch: File,
    _drained: File,
}

impl Restart {
    fn protected_workspace(&self) -> Option<&Workspace> {
        Some(&self.workspace)
    }
}

fn update_event(dir: &Path, level: &str, code: &str, message: &str) {
    chrome_activity::emit(
        dir,
        None,
        level,
        code,
        &format!("{message} Hub {}.", chrome_activity::HUB_VERSION),
    );
}

#[derive(Debug, PartialEq, Eq)]
enum HostWatchStep<T> {
    Window(T),
    Stop,
    ChildExited,
    Retry,
}

#[derive(Debug, PartialEq, Eq)]
enum ChildWatchStep {
    Continue,
    Stop,
    ChildExited,
    Retry,
}

fn child_watch_step(cancelled: bool, child_alive: Option<bool>) -> ChildWatchStep {
    if cancelled {
        return ChildWatchStep::Stop;
    }
    match child_alive {
        Some(true) => ChildWatchStep::Continue,
        Some(false) => ChildWatchStep::ChildExited,
        None => ChildWatchStep::Retry,
    }
}

fn child_is_alive(child: &mut Child) -> (Option<bool>, Diagnostic) {
    match child.try_wait() {
        Ok(None) => (Some(true), Diagnostic::category("alive")),
        Ok(Some(status)) => (Some(false), Diagnostic::exited(status)),
        Err(_) => (None, Diagnostic::category("status_unknown")),
    }
}

fn host_watch_step<T>(
    cancelled: bool,
    child_alive: Option<bool>,
    host: Result<Option<T>, ()>,
) -> HostWatchStep<T> {
    match child_watch_step(cancelled, child_alive) {
        ChildWatchStep::Stop => HostWatchStep::Stop,
        ChildWatchStep::ChildExited => HostWatchStep::ChildExited,
        ChildWatchStep::Retry => HostWatchStep::Retry,
        ChildWatchStep::Continue => match host {
            Ok(Some(host)) => HostWatchStep::Window(host),
            // shortcut: an unmapped window also returns None; revisit with a trusted close signal.
            Ok(None) => HostWatchStep::Stop,
            Err(()) => HostWatchStep::Retry,
        },
    }
}

fn watch_output(
    runtime: &Runtime,
    socket: &Path,
    pid: u32,
    dir: &Path,
    automation: &Path,
    installation: Option<&Installation>,
    sway: &mut Child,
    runtime_status: &mut Option<RuntimeStatus>,
    data: &Path,
    start: Instant,
) -> Result<Option<Restart>, String> {
    let mut watch_diagnostics = WatchDiagnostics::default();
    let mut channel_reported = false;
    let mut previous_error = None;
    let mut host_error = None;
    let mut update_error = None;
    let mut seen = None;
    let mut offered = None;
    let mut releases = chrome_update::release::Checker::new();
    let cancel = dir.join(format!("cancel-{}", std::process::id()));
    loop {
        if cancel.exists() {
            break;
        }
        let (first_child, child_state) = child_is_alive(sway);
        let before_query = start.elapsed();
        watch_diagnostics.child(&mut io::stderr(), before_query, "compositor_before_query", child_state, false, false);
        match child_watch_step(cancel.exists(), first_child) {
            ChildWatchStep::Stop => break,
            ChildWatchStep::ChildExited => return Err("O compositor do Hub terminou durante a sessão.".into()),
            ChildWatchStep::Retry => {
                if chrome_activity::error_episode(&mut host_error, Some(())) {
                    eprintln!("Estado do host do Hub temporariamente indisponível.");
                }
                thread::sleep(Duration::from_millis(500));
                continue;
            }
            ChildWatchStep::Continue => {}
        }
        let mut query = Diagnostic::category("unknown");
        let observed = host_window_observed(pid, &mut query).map_err(|_| ());
        let completed = start.elapsed();
        let (child_alive, child_state) = child_is_alive(sway);
        let child_time = start.elapsed();
        let changed = watch_diagnostics.query(&mut io::stderr(), QueryObservation {
            before: before_query, completed, result: query,
        });
        watch_diagnostics.child(&mut io::stderr(), child_time, "compositor_after_query", child_state,
            changed, changed);
        let host = match host_watch_step(cancel.exists(), child_alive, observed) {
            HostWatchStep::Window(host) => host,
            HostWatchStep::Stop => break,
            HostWatchStep::ChildExited => {
                return Err("O compositor do Hub terminou durante a sessão.".into());
            }
            HostWatchStep::Retry => {
                if chrome_activity::error_episode(&mut host_error, Some(())) {
                    eprintln!("Estado do host do Hub temporariamente indisponível.");
                }
                thread::sleep(Duration::from_millis(500));
                continue;
            }
        };
        if runtime_status.as_ref().is_some_and(|status| !status.channel_live()) {
            let channel_time = start.elapsed();
            let (channel_child, child_state) = child_is_alive(sway);
            let child_time = start.elapsed();
            let channel_changed = !channel_reported;
            if channel_changed {
                watch_diagnostics.latest_query(&mut io::stderr());
                diagnostic_at(channel_time, "status_channel", Diagnostic::category("unavailable"));
                channel_reported = true;
            }
            watch_diagnostics.child(&mut io::stderr(), child_time, "compositor_after_channel", child_state,
                channel_changed, channel_changed);
            match child_watch_step(cancel.exists(), channel_child) {
                ChildWatchStep::Stop => break,
                ChildWatchStep::ChildExited => {
                    return Err("O compositor do Hub terminou durante a sessão.".into());
                }
                ChildWatchStep::Retry => {
                    if chrome_activity::error_episode(&mut host_error, Some(())) {
                        eprintln!("Estado do host do Hub temporariamente indisponível.");
                    }
                    thread::sleep(Duration::from_millis(500));
                    continue;
                }
                ChildWatchStep::Continue => {}
            }
            runtime_status.take();
            update_event(automation, "info", "runtime.status.encerrado", "Canal neutro do compositor encerrado.");
        }
        chrome_activity::error_episode(&mut host_error, None);
        if cancel.exists() {
            break;
        }
        if let Some(installation) = installation {
            releases.poll(installation, automation);
            let poll = (|| -> io::Result<Option<Restart>> {
                use chrome_update::{ERROR, OFFER, REQUEST, RESTARTING, clear, publish};
                if chrome_update::is_requested(automation)? {
                    let id = fs::read_to_string(automation.join(REQUEST))?;
                    if Some(&id) != offered.as_ref() {
                        clear(automation, REQUEST)?;
                        return Ok(None);
                    }
                    if let Some(drained) = chrome_update::drained(automation)?
                        && let Ok(launch) = file_lock(&dir.join("launch.lock"))
                    {
                        let candidate = installation.runtime_for(&id)
                            .map_err(|error| error.to_string())
                            .and_then(|bundled| Runtime::installed(data, bundled))
                            .and_then(|next| next.supports_background_title())
                            .and_then(|()| runtime.supports_background_title());
                        if let Err(error) = candidate {
                            update_event(
                                automation,
                                "erro",
                                "atualizador.validacao",
                                "Pacote de atualização inválido.",
                            );
                            clear(automation, OFFER)?;
                            clear(automation, REQUEST)?;
                            offered = None;
                            publish(
                                automation,
                                ERROR,
                                &format!("A atualização foi recusada: {error}"),
                            )?;
                            return Ok(None);
                        }
                        let was_focused = active_window_address()
                            .inspect_err(|error| eprintln!("Foco do Hub antes de atualizar: {error}"))
                            .ok()
                            .flatten()
                            .as_deref()
                            == Some(host.address.as_str());
                        publish(automation, RESTARTING, "")?;
                        update_event(
                            automation,
                            "info",
                            "atualizador.aplicacao_autorizada",
                            "Pedido confirmado. Operações em andamento encerradas.",
                        );
                        watch_diagnostics.latest_query(&mut io::stderr());
                        return Ok(Some(Restart {
                            id,
                            workspace: host.workspace.clone(),
                            was_focused,
                            _launch: launch,
                            _drained: drained,
                        }));
                    }
                } else if let Some(_publication) = installation.try_publication()? {
                    let candidate = installation.candidate();
                    if candidate != seen {
                        clear(automation, OFFER)?;
                        offered = None;
                        if let Some(ref id) = candidate {
                            match installation.verify(id) {
                                Ok(()) => {
                                    publish(automation, OFFER, id)?;
                                    offered = Some(id.clone());
                                    update_event(
                                        automation,
                                        "info",
                                        "atualizador.oferta",
                                        "Pacote verificado e disponível para confirmação.",
                                    );
                                }
                                Err(error) => {
                                    eprintln!("Pacote ignorado: {error}");
                                    update_event(
                                        automation,
                                        "erro",
                                        "atualizador.pacote_ignorado",
                                        "Pacote ignorado por falha de verificação.",
                                    );
                                }
                            }
                        }
                        seen = candidate;
                    }
                }
                Ok(None)
            })();
            if chrome_activity::error_episode(
                &mut update_error,
                poll.as_ref().err().map(io::Error::kind),
            ) {
                update_event(
                    automation,
                    "erro",
                    "atualizador.preparacao",
                    "Falha ao preparar a atualização.",
                );
            }
            match poll {
                Ok(Some(restart)) => return Ok(Some(restart)),
                Ok(None) => {}
                Err(error) => {
                    eprintln!("Falha no atualizador: {error}");
                    let _ = chrome_update::clear(automation, chrome_update::REQUEST);
                    let _ = chrome_update::publish(
                        automation,
                        chrome_update::ERROR,
                        "Falha ao preparar a atualização.",
                    );
                }
            }
        }
        let error = sync_output(runtime, socket, &host).err();
        if error != previous_error
            && let Some(message) = &error
        {
            eprintln!("Resolução do Hub: {message}");
        }
        previous_error = error;
        thread::sleep(Duration::from_millis(500));
    }
    watch_diagnostics.latest_query(&mut io::stderr());
    Ok(None)
}

fn wait_for<T>(
    description: &str,
    seconds: u64,
    mut check: impl FnMut() -> Result<Option<T>, String>,
) -> Result<T, String> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(value) = check()? {
            return Ok(value);
        }
        if Instant::now() >= deadline {
            return Err(format!("Tempo esgotado aguardando {description}."));
        }
        thread::sleep(Duration::from_millis(120));
    }
}

fn profile_pid(profile: &Path) -> Result<Option<u32>, String> {
    match fs::read_link(profile.join("SingletonLock")) {
        Ok(link) => Ok(link
            .to_str()
            .and_then(|s| s.rsplit_once('-')?.1.parse().ok())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!(
            "Não foi possível acessar {}: {e}",
            profile.display()
        )),
    }
}

fn private_dir(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

fn file_lock(path: &Path) -> Result<File, String> {
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|e| e.to_string())?;
    file.try_lock()
        .map_err(|e| format!("O Hub já está abrindo ou fechando: {e}"))?;
    Ok(file)
}

fn find_socket(dir: &Path, predicate: impl Fn(&str) -> bool) -> Result<Option<PathBuf>, String> {
    let mut found = None;
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_name().to_str().is_some_and(&predicate)
            && entry.file_type().map_err(|e| e.to_string())?.is_socket()
        {
            if found.replace(entry.path()).is_some() {
                return Err("Mais de um socket Wayland corresponde à sessão do Hub.".into());
            }
        }
    }
    Ok(found)
}

fn layout_is_grid([a, b, c, d]: [Rect; 4]) -> bool {
    a.x == c.x
        && b.x == d.x
        && a.y == b.y
        && c.y == d.y
        && a.width > 0
        && a.height > 0
        && a.x + a.width < b.x
        && a.y + a.height < c.y
        && (a.width - b.width).abs() <= 1
        && (a.height - c.height).abs() <= 1
        && a.width == c.width
        && b.width == d.width
        && a.height == b.height
        && c.height == d.height
}

fn open_chrome_grid(
    runtime: &Runtime,
    socket: &Path,
    display: &Path,
    profiles: &Path,
    log: &File,
    children: &mut Vec<Child>,
) -> Result<(), String> {
    let mut ids = [0; 4];
    for index in 0..4 {
        if index >= 2 {
            runtime.dispatch(
                socket,
                &format!("[con_id={}] focus; split v", ids[index - 2]),
            )?;
        }
        let profile = profiles.join(format!("conta-{}", index + 1));
        private_dir(&profile).map_err(|e| e.to_string())?;
        let output_log = log.try_clone().map_err(|e| e.to_string())?;
        let chrome = Command::new(CHROME)
            .arg(format!("--user-data-dir={}", profile.display()))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--profile-directory=Default",
                "--ozone-platform=wayland",
            ])
            .arg(format!("--app={GAME}"))
            .env("WAYLAND_DISPLAY", display)
            .env_remove("WAYLAND_SOCKET")
            .env_remove("DISPLAY")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(output_log))
            .spawn()
            .map_err(|e| format!("Falha ao abrir a Conta {}: {e}", index + 1))?;
        children.push(chrome);
        let chrome = &mut children[index];
        ids[index] = wait_for(&format!("a Conta {}", index + 1), 15, || {
            if let Some(status) = chrome.try_wait().map_err(|e| e.to_string())? {
                return Err(format!(
                    "O Chrome da Conta {} terminou com {status}.",
                    index + 1
                ));
            }
            let tree: Node = runtime.msg(socket, &["-t", "get_tree"])?;
            let owner = profile_pid(&profile)?;
            Ok(tree
                .chrome()
                .find(|node| owner.is_some() && node.pid == owner)
                .map(|node| node.id))
        })?;
    }
    wait_for("o layout de quatro quadrantes", 4, || {
        let tree: Node = runtime.msg(socket, &["-t", "get_tree"])?;
        let mut rects = [Rect::default(); 4];
        for node in tree.chrome() {
            if let Some(index) = ids.iter().position(|id| *id == node.id) {
                rects[index] = node.rect;
            }
        }
        Ok(layout_is_grid(rects).then_some(()))
    })
}

fn write_status(dir: &Path, status: Result<Ready, String>) -> Result<(), String> {
    let payload = serde_json::to_vec(&status).map_err(|e| e.to_string())?;
    fs::write(dir.join("status.tmp"), payload)
        .and_then(|()| fs::rename(dir.join("status.tmp"), dir.join("status.json")))
        .map_err(|e| e.to_string())
}

fn read_status(dir: &Path) -> Result<Option<Result<Ready, String>>, String> {
    match fs::read(dir.join("status.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn signal_term(child: &mut Child) {
    if matches!(child.try_wait(), Ok(None)) {
        let _ = Command::new("/usr/bin/kill")
            .args(["-TERM", &child.id().to_string()])
            .status();
    }
}

fn stop_sway(runtime: &Runtime, socket: &Path, sway: &mut Child, browsers: &mut [Child]) {
    // Close the Chrome windows through Wayland first so profiles can flush their session data.
    let _ = runtime.dispatch(socket, "[app_id=\"^chrome-pokeafk[.]io__-Default$\"] kill");
    let _ = wait_for("o fechamento das janelas do Chrome", 1, || {
        let mut finished = true;
        for browser in browsers.iter_mut() {
            finished &= browser.try_wait().map_err(|e| e.to_string())?.is_some();
        }
        Ok(finished.then_some(()))
    });
    for child in browsers.iter_mut().chain(std::iter::once(&mut *sway)) {
        signal_term(child);
    }
    if wait_for("o Hub encerrar", 3, || {
        let mut finished = true;
        for child in browsers.iter_mut().chain(std::iter::once(&mut *sway)) {
            finished &= child.try_wait().map_err(|e| e.to_string())?.is_some();
        }
        Ok(finished.then_some(()))
    })
    .is_err()
    {
        for child in browsers.iter_mut().chain(std::iter::once(sway)) {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

// This channel reports only the compositor's neutral protocol version.
struct RuntimeStatus {
    channel: std::os::unix::net::UnixStream,
    #[cfg(test)]
    child_fd: i32,
}

unsafe extern "C" {
    fn socketpair(domain: i32, kind: i32, protocol: i32, sockets: *mut i32) -> i32;
    fn fcntl(fd: i32, command: i32, ...) -> i32;
    fn prctl(option: i32, ...) -> i32;
    fn getppid() -> i32;
    fn recv(fd: i32, buffer: *mut std::ffi::c_void, len: usize, flags: i32) -> isize;
}

impl RuntimeStatus {
    fn live(&mut self, child: &mut Child) -> bool {
        if !matches!(child.try_wait(), Ok(None)) { return false; }
        self.channel_live()
    }

    fn channel_live(&self) -> bool {
        use std::os::fd::AsRawFd;
        let mut byte = [0u8];
        // MSG_PEEK | MSG_DONTWAIT: any data or EOF invalidates this one-event protocol.
        let n = unsafe { recv(self.channel.as_raw_fd(), byte.as_mut_ptr().cast(), 1, 2 | 0x40) };
        n < 0 && io::Error::last_os_error().kind() == io::ErrorKind::WouldBlock
    }
}

fn status_pair() -> io::Result<(std::os::unix::net::UnixStream, std::os::unix::net::UnixStream)> {
    use std::os::fd::FromRawFd;
    use std::os::unix::net::UnixStream;
    let mut fds = [-1; 2];
    if unsafe { socketpair(1, 5 | 0x80000, 0, fds.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { (UnixStream::from_raw_fd(fds[0]), UnixStream::from_raw_fd(fds[1])) })
}

fn inherit_status_fd(command: &mut Command, fd: i32) {
    command.env("POKEHUB_STATUS_FD_V1", fd.to_string());
    unsafe {
        command.pre_exec(move || {
            if fcntl(fd, 2, 0) == -1 { return Err(io::Error::last_os_error()); }
            Ok(())
        });
    }
}

fn status_version_probe(mut command: Command) -> bool {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    let Ok((mut parent, inherited)) = status_pair() else { return false; };
    inherit_status_fd(&mut command, inherited.as_raw_fd());
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else { return false; };
    drop(inherited);
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut bytes = [0u8; 128];
    let valid = parent.set_read_timeout(Some(Duration::from_secs(2))).is_ok()
        && parent.read(&mut bytes).is_ok_and(|n| &bytes[..n] == b"POKEHUB_STATUS_PROBE_V1");
    let exit = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            _ => { let _ = child.kill(); let _ = child.wait(); break false; }
        }
    };
    valid && exit && probe_ended(&mut parent, deadline)
}

fn probe_ended(parent: &mut std::os::unix::net::UnixStream, deadline: Instant) -> bool {
    use std::io::Read;
    // A concurrent fork may retain a duplicate until exec. Require EOF within
    // the original deadline, rejecting even one extra byte.
    deadline.checked_duration_since(Instant::now()).is_some_and(|left| {
        parent.set_read_timeout(Some(left)).is_ok() && matches!(parent.read(&mut [0u8]), Ok(0))
    })
}

fn spawn_supervised(mut command: Command, verified_bundle: bool) -> io::Result<(Child, Option<RuntimeStatus>)> {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    command.env_remove("POKEHUB_STATUS_FD_V1");
    // Legacy runtimes receive no endpoint in the compositor process.
    if !verified_bundle { return command.spawn().map(|child| (child, None)); }
    let Ok((mut parent, inherited)) = status_pair() else {
        return command.spawn().map(|child| (child, None));
    };
    let fd = inherited.as_raw_fd();
    inherit_status_fd(&mut command, fd);
    let mut child = command.spawn()?;
    drop(inherited);
    let mut buf = [0u8; 128];
    let accepted = parent.set_read_timeout(Some(Duration::from_secs(2))).is_ok()
        && matches!(child.try_wait(), Ok(None))
        && parent.read(&mut buf).is_ok_and(|n| &buf[..n] == b"POKEHUB_STATUS_READY_V1")
        && matches!(child.try_wait(), Ok(None));
    let status = if accepted {
        let mut status = RuntimeStatus {
            channel: parent,
            #[cfg(test)]
            child_fd: fd,
        };
        status.live(&mut child).then_some(status)
    } else {
        None
    };
    Ok((child, status))
}

// The update format only carries the stock WebKit libraries. Pass the embedded
// plugin to bwrap on an anonymous file, mounted read-only in the toolbar alone.
#[cfg(hub_vulkan)]
fn embedded_decoder(session: &Path) -> io::Result<File> {
    use std::io::Seek;
    let path = session.join("gst-decoder");
    let mut file = File::options().read(true).write(true).create_new(true).open(&path)?;
    fs::remove_file(path)?;
    file.write_all(include_bytes!(concat!(env!("OUT_DIR"), "/libgsthubvk.so")))?;
    file.rewind()?;
    Ok(file)
}

fn serve(
    dir: &Path,
    data: &Path,
    parent_display: &Path,
    profiles: &Path,
    installation: Option<&Installation>,
) -> Result<Option<Restart>, String> {
    let _owner = file_lock(&dir.join("compositor.lock"))?;
    let start = Instant::now();
    diagnostic(start, "serve_begin", Diagnostic::category("start"));
    for index in 1..=4 {
        let profile = profiles.join(format!("conta-{index}"));
        if profile_pid(&profile)?.is_some_and(|pid| {
            fs::read_link(format!("/proc/{pid}/exe"))
                .is_ok_and(|path| path.ends_with("google/chrome/chrome"))
        }) {
            return Err(format!(
                "O perfil da Conta {index} já está aberto em outro lugar."
            ));
        }
    }
    let (bundled, bundled_webkit) = if let Some(installation) = installation {
        installation.verified_runtime(profiles).map_err(|error| error.to_string())?
    } else {
        (None, None)
    };
    let verified_bundle = bundled.is_some();
    #[cfg(feature = "toolbar")]
    let bundled_webkit = bundled_webkit.or_else(|| {
        let path = env::current_exe().ok()?.parent()?.join(chrome_update::WEBKIT_RUNTIME);
        (installation.is_none() && path.join("COPYRIGHT").is_file()).then_some(path)
    });
    #[cfg(not(feature = "toolbar"))]
    let _ = bundled_webkit;
    let runtime = Runtime::installed(data, bundled)?;
    let background_lock = if env::var_os(BACKGROUND_TITLE_ENV).is_some() {
        runtime.supports_background_title()?;
        Some(background_lock_from_launcher(dir).map_err(|error| error.to_string())?)
    } else {
        None
    };
    let automation = profiles.with_file_name("automacao");
    chrome_restock::prepare(&automation).map_err(|e| e.to_string())?;
    for marker in [
        chrome_update::OFFER,
        chrome_update::REQUEST,
        chrome_update::RESTARTING,
    ] {
        chrome_update::clear(&automation, marker).map_err(|e| e.to_string())?;
    }
    chrome_activity::emit(&automation, None, "info", "Hub", "Sessão iniciada.");
    let executable = match installation {
        Some(installation) => installation.executable(),
        None => env::current_exe().map_err(|e| e.to_string())?,
    };
    let legacy = installation.and_then(|_| env::var_os("POKEAFK_HUB_LEGACY_EXECUTABLE"));
    chrome_restock::register_hosts(&executable, legacy.as_deref().map(Path::new), profiles)?;
    let session = dir.join(format!("sway-{}", std::process::id()));
    private_dir(&session).map_err(|e| e.to_string())?;
    let config = dir.join("sway.conf");
    fs::write(&config, SWAY_CONFIG).map_err(|e| e.to_string())?;
    let log = File::create(dir.join("sway.log")).map_err(|e| e.to_string())?;
    let supported = verified_bundle && status_version_probe({
        let mut command = runtime.command(&runtime.sway);
        command.arg("--version").env_remove("POKEHUB_STATUS_FD_V1");
        command
    });
    let fallback_log = if supported { log.try_clone().ok() } else { None };
    let supported = supported && fallback_log.is_some();
    let sway_command = |log| {
        let mut command = runtime.sway_command(&config, &session, parent_display, log);
        if let Some(lock) = &background_lock {
            inherit_background_lock(&mut command, lock, Some(std::process::id()));
        }
        command
    };
    let launch = spawn_supervised(sway_command(log), supported);
    let (mut sway, mut runtime_status) = match launch {
        Err(_) if supported => spawn_supervised(sway_command(fallback_log.unwrap()), false),
        result => result,
    }.map_err(|e| format!("Falha ao iniciar o Sway: {e}"))?;
    if verified_bundle {
        let (code, message) = if runtime_status.is_some() {
            ("runtime.status.neutro", "Protocolo neutro do compositor identificado.")
        } else {
            ("runtime.status.indisponivel", "Protocolo neutro do compositor indisponível.")
        };
        update_event(&automation, "info", code, message);
    }
    let pid = sway.id();
    let socket = match wait_for("o socket do Sway", 8, || {
        if let Some(status) = sway.try_wait().map_err(|e| {
            diagnostic(start, "compositor_wait_socket", Diagnostic::category("status_unknown"));
            e.to_string()
        })? {
            diagnostic(start, "compositor_wait_socket", Diagnostic::exited(status));
            return Err(format!(
                "Sway terminou com {status}. Consulte {}.",
                dir.join("sway.log").display()
            ));
        }
        find_socket(&session, |name| {
            name.starts_with("sway-ipc.") && name.ends_with(&format!(".{pid}.sock"))
        })
    }) {
        Ok(socket) => socket,
        Err(error) => {
            diagnostic(start, "cleanup_begin", Diagnostic::category("socket_wait_error"));
            let _ = sway.kill();
            let _ = sway.wait();
            let _ = fs::remove_dir_all(&session);
            return Err(error);
        }
    };
    let mut browsers = Vec::with_capacity(4);
    let mut toolbar: Option<Child> = None;
    let result = (|| {
        let host = wait_for("a janela do Hub", 8, || host_window(pid))?;
        if let Err(error) = sync_output(&runtime, &socket, &host) {
            eprintln!("Resolução do Hub: {error}");
        }
        let display = wait_for("o socket Wayland interno", 5, || {
            find_socket(&session, |name| {
                name.strip_prefix("wayland-").is_some_and(|suffix| {
                    !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit())
                })
            })
        })?;
        chrome_restock::register_desktop(&automation, &runtime, &socket, pid)
            .map_err(|e| e.to_string())?;
        #[cfg(feature = "toolbar")]
        let mapped = session.join("toolbar-mapped");
        #[cfg(feature = "toolbar")]
        {
            let log = File::create(dir.join("barra.log")).map_err(|e| e.to_string())?;
            let executable = env::current_exe().map_err(|e| e.to_string())?;
            let local = data.join("pokeafk-hub-build/webkit/usr/lib");
            let mount = bundled_webkit.as_deref().map(|runtime| {
                (runtime.to_owned(), "/usr/lib/pokehub-webkit", PathBuf::from("/usr/lib/pokehub-webkit/lib"))
            }).or_else(|| {
                let helpers = local.join("webkitgtk-6.0");
                (!Path::new("/usr/lib/webkitgtk-6.0").is_dir() && helpers.is_dir())
                    .then_some((helpers, "/usr/lib/webkitgtk-6.0", local))
            });
            let mut command = if let Some((source, target, webkit)) = mount {
                let mut wrapped = Command::new("/usr/bin/bwrap");
                wrapped.args(["--ro-bind", "/", "/", "--bind", "/proc", "/proc", "--dev-bind", "/dev", "/dev",
                    "--overlay-src", "/usr/lib", "--tmp-overlay", "/usr/lib", "--ro-bind"])
                    .arg(&source).arg(target)
                    .args(["--tmpfs", "/tmp"])
                    .arg("--bind").arg(&session).arg(&session)
                    .arg("--bind").arg(automation.parent().unwrap_or(&automation)).arg(automation.parent().unwrap_or(&automation))
                    .arg("--setenv").arg("LD_LIBRARY_PATH").arg(&webkit);
                wrapped.args(["--setenv", "GSK_RENDERER", "cairo",
                    "--setenv", "WEBKIT_DISABLE_DMABUF_RENDERER", "1",
                    "--setenv", "GSETTINGS_BACKEND", "memory"]);
                let plugins = webkit.join("gstreamer-1.0");
                wrapped.stdin(Stdio::null());
                if bundled_webkit.is_some() || plugins.is_dir() {
                    #[cfg(hub_vulkan)]
                    let decoder = bundled_webkit.as_ref().and_then(|runtime| {
                        // The GPU adapter needs avdec_h264 for its software fallback.
                        if runtime.join("COPYRIGHT").is_file()
                            && !chrome_update::webkit_loadable(runtime, "lib/gstreamer-1.0/libgstlibav.so")
                        {
                            return None;
                        }
                        embedded_decoder(&session).map_err(|error| {
                            eprintln!("Decodificador por GPU indisponível: {error}");
                        }).ok()
                    });
                    #[cfg(not(hub_vulkan))]
                    let decoder: Option<File> = None;
                    if let Some(file) = decoder {
                        wrapped.stdin(Stdio::from(file))
                            .args(["--perms", "0555", "--ro-bind-data", "0", "/usr/lib/pokehub-gst/libgsthubvk.so",
                                "--setenv", "GST_PLUGIN_PATH", "/usr/lib/pokehub-gst:/usr/lib/pokehub-webkit/lib/gstreamer-1.0",
                                "--setenv", "GST_PLUGIN_FEATURE_RANK", "nvh264dec:NONE,vulkanh264dec:NONE,hubvkdec:MAX,avdec_h264:PRIMARY"]);
                    } else {
                        wrapped.arg("--setenv").arg("GST_PLUGIN_PATH").arg(plugins)
                            .args(["--setenv", "GST_PLUGIN_FEATURE_RANK", "nvh264dec:NONE,vulkanh264dec:NONE,avdec_h264:MAX,openh264dec:PRIMARY"]);
                    }
                }
                if bundled_webkit.is_some() {
                    wrapped.args(["--unsetenv", "WEBKIT_EXEC_PATH", "--unsetenv", "WEBKIT_INJECTED_BUNDLE_PATH"]);
                    // Release builds of WebKit use the distro's compiled helper path.
                    if source.join("COPYRIGHT").is_file() {
                        wrapped.arg("--ro-bind").arg(source.join("libexec/webkitgtk-6.0"))
                            .arg("/usr/lib/x86_64-linux-gnu/webkitgtk-6.0")
                            .args(["--setenv", "WEBKIT_INJECTED_BUNDLE_PATH",
                                "/usr/lib/pokehub-webkit/lib/webkitgtk-6.0/injected-bundle"]);
                    }
                }
                wrapped.arg("--").arg(&executable);
                wrapped
            } else {
                let mut native = Command::new(executable);
                native.stdin(Stdio::null());
                native
            };
            let fonts = automation.with_file_name("visor").join("fonts.conf");
            if fonts.is_file() {
                command.env("FONTCONFIG_FILE", fonts);
            }
            route_toolbar_to_outer_display(
                &mut command,
                parent_display,
                env::var_os("XDG_RUNTIME_DIR"),
                &session,
            );
            toolbar = Some(
                command
                    .arg("--toolbar")
                    .arg(&automation)
                    .arg(&mapped)
                    .env("WAYLAND_DISPLAY", &display)
                    .env("GDK_BACKEND", "wayland")
                    .env_remove("WAYLAND_SOCKET")
                    .env_remove("DISPLAY")
                    .stdout(Stdio::null())
                    .stderr(Stdio::from(log))
                    .spawn()
                    .map_err(|e| format!("Falha ao iniciar a barra do Hub: {e}"))?,
            );
        }
        let chrome_log = File::create(dir.join("chrome.log")).map_err(|e| e.to_string())?;
        open_chrome_grid(
            &runtime,
            &socket,
            &display,
            profiles,
            &chrome_log,
            &mut browsers,
        )?;
        #[cfg(feature = "toolbar")]
        wait_for("a barra do Hub aparecer", 8, || {
            if let Some(ref mut toolbar) = toolbar
                && let Some(status) = toolbar.try_wait().map_err(|e| e.to_string())?
            {
                return Err(format!(
                    "A barra do Hub terminou com {status}. Consulte {}.",
                    dir.join("barra.log").display()
                ));
            }
            Ok(mapped.is_file().then_some(()))
        })?;
        if dir.join(format!("cancel-{}", std::process::id())).exists()
            || host_window(pid)?.is_none()
        {
            return Err("A abertura do Hub foi interrompida.".into());
        }
        write_status(
            dir,
            Ok(Ready {
                pid,
                profiles: profiles.to_owned(),
                server: std::process::id(),
                build: installation.map(|installation| installation.id.clone()),
            }),
        )?;
        watch_output(&runtime, &socket, pid, dir, &automation, installation, &mut sway, &mut runtime_status, data, start)
    })();
    diagnostic(start, "cleanup_begin", Diagnostic::category(if result.is_err() { "error" } else { "normal_or_restart" }));
    stop_sway(&runtime, &socket, &mut sway, &mut browsers);
    let _ = fs::remove_file(automation.join("desktop.json"));
    if let Some(ref mut toolbar) = toolbar {
        signal_term(toolbar);
        if wait_for("a barra encerrar", 2, || {
            toolbar.try_wait().map_err(|e| e.to_string())
        })
        .is_err()
        {
            let _ = toolbar.kill();
            let _ = toolbar.wait();
        }
    }
    let _ = fs::remove_dir_all(&session);
    if result.is_ok() {
        let _ = fs::remove_file(dir.join("status.json"));
    }
    result
}

#[cfg(feature = "toolbar")]
fn route_toolbar_to_outer_display(
    command: &mut Command,
    parent_display: &Path,
    runtime_dir: Option<std::ffi::OsString>,
    session: &Path,
) {
    // WebKitGTK 2.52 can suspend muted video when the channel layout changes.
    #[cfg(feature = "lives-media")]
    command.env("WEBKIT_GST_ALLOW_PLAYBACK_OF_INVISIBLE_VIDEOS", "1");
    command
        .env("XDG_RUNTIME_DIR", session)
        .env(chrome_toolbar::OUTER_WAYLAND_DISPLAY_ENV, parent_display)
        .env_remove(chrome_toolbar::OUTER_XDG_RUNTIME_DIR_ENV);
    if let Some(runtime_dir) = runtime_dir {
        command.env(chrome_toolbar::OUTER_XDG_RUNTIME_DIR_ENV, runtime_dir);
    }
}

fn shell_arg(path: &Path) -> Result<String, String> {
    let text = path
        .to_str()
        .filter(|s| s.starts_with('/') && !s.chars().any(char::is_control))
        .ok_or("Caminho do Hub inválido. Use um caminho absoluto em UTF-8.")?;
    Ok(format!("'{}'", text.replace('\'', "'\\''")))
}

fn launch(
    dir: &Path,
    profiles: &Path,
    executable: &Path,
    build: Option<&str>,
    background_workspace: Option<&Workspace>,
) -> Result<Ready, String> {
    drop(file_lock(&dir.join("compositor.lock"))?);
    chrome_update::clear(dir, "status.json").map_err(|e| e.to_string())?;
    let log = File::options()
        .create(true)
        .append(true)
        .open(dir.join("hub.log"))
        .map_err(|e| e.to_string())?;
    let mut command = Command::new(executable);
    command.env_remove(BACKGROUND_TITLE_ENV).env_remove(BACKGROUND_LOCK_ENV);
    let opening_lock = background_workspace.map(|_| file_lock(&dir.join("background-launch.lock"))).transpose()?;
    if let Some(lock) = &opening_lock {
        inherit_background_lock(&mut command, lock, None);
    }
    let title = background_workspace.map(|workspace| protected_launch_rule(dir, workspace)).transpose()?;
    if let Some(title) = &title {
        command.env(BACKGROUND_TITLE_ENV, title);
    }
    let mut child = command
        .arg("--serve")
        .arg(profiles)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log))
        .spawn()
        .map_err(|error| {
            if let Some(title) = &title {
                release_launch_rule(title);
            }
            error.to_string()
        })?;
    let result = wait_for("a versão do Hub iniciar", 100, || {
        match read_status(dir)? {
            Some(Ok(ready)) if ready.server == child.id() && ready.build.as_deref() == build => {
                if let Some(host) = host_window(ready.pid)? {
                    if let Some(workspace) = background_workspace
                        && (host.workspace.id != workspace.id || host.initial_title.as_ref() != title.as_ref())
                    {
                        return Err("O compositor não confirmou a abertura protegida do Hub.".into());
                    }
                    return Ok(Some(ready));
                }
            }
            Some(Err(error)) => return Err(error),
            _ => {}
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Err(format!("O processo do Hub terminou com {status}."));
        }
        Ok(None)
    });
    if result.is_err() && child.try_wait().map_err(|e| e.to_string())?.is_none() {
        let cancel = format!("cancel-{}", child.id());
        chrome_update::publish(dir, &cancel, "").map_err(|e| e.to_string())?;
        wait_for("a tentativa de abertura encerrar", 20, || {
            child.try_wait().map_err(|e| e.to_string())
        })?;
        chrome_update::clear(dir, &cancel).map_err(|e| e.to_string())?;
    }
    // A reaped supervisor can leave a compositor waiting to exit.
    drop(opening_lock);
    if let Some(title) = &title {
        if result.is_ok() {
            release_launch_rule(title);
        } else if let Ok(_reclaimed) = file_lock(&dir.join("background-launch.lock")) {
            release_launch_rule(title);
        }
    }
    result
}

fn restart(
    dir: &Path,
    profiles: &Path,
    installation: &Installation,
    restart: Restart,
) -> Result<(), String> {
    let automation = profiles.with_file_name("automacao");
    update_event(
        &automation,
        "info",
        "atualizador.aplicacao",
        "Aplicando o pacote confirmado.",
    );
    let background_workspace = restart.protected_workspace();
    let applied = (|| {
        installation
            .activate(&restart.id)
            .map_err(|e| e.to_string())?;
        update_event(
            &automation,
            "info",
            "atualizador.reinicio",
            "Abrindo a versão aplicada.",
        );
        launch(dir, profiles, &installation.executable(), Some(&restart.id), background_workspace)
    })();
    let ready = match applied {
        Ok(ready) => {
            installation.commit().map_err(|error| {
                update_event(
                    &automation,
                    "erro",
                    "atualizador.confirmacao",
                    "Falha ao confirmar a atualização.",
                );
                error.to_string()
            })?;
            chrome_update::clear(&automation, chrome_update::ERROR).map_err(|e| e.to_string())?;
            update_event(
                &automation,
                "sucesso",
                "atualizador.aplicado",
                "Atualização iniciada e confirmada.",
            );
            ready
        }
        Err(error) => {
            update_event(
                &automation,
                "erro",
                "atualizador.aplicacao_falhou",
                "A atualização falhou durante a aplicação ou o reinício.",
            );
            // Do not redirect Native Messaging while a failed attempt still owns the compositor.
            drop(file_lock(&dir.join("compositor.lock"))?);
            eprintln!("Falha na atualização: {error}");
            let previous = installation.recover().map_err(|error| {
                update_event(
                    &automation,
                    "erro",
                    "atualizador.reversao_falhou",
                    "Falha ao restaurar a versão anterior.",
                );
                error.to_string()
            })?;
            chrome_update::publish(
                &automation,
                chrome_update::ERROR,
                "A atualização falhou. A versão anterior foi restaurada.",
            )
            .map_err(|e| e.to_string())?;
            let (event, message) = if previous.is_some() {
                ("atualizador.revertido", "A versão anterior foi restaurada.")
            } else {
                (
                    "atualizador.reversao_sem_pacote",
                    "Nenhum pacote anterior foi selecionado para a reversão.",
                )
            };
            update_event(&automation, "aviso", event, message);
            launch(
                dir,
                profiles,
                &installation.executable(),
                Some(previous.as_deref().unwrap_or(&installation.id)),
                background_workspace,
            )
            .inspect_err(|_| {
                update_event(
                    &automation,
                    "erro",
                    "atualizador.reinicio_anterior",
                    "Falha ao abrir a versão restaurada.",
                );
            })?
        }
    };
    if let Some(target) = host_window(ready.pid)? {
        place_host_on(&target, &restart.workspace, false)?;
        if restart.was_focused {
            // Check and restore within one compositor command.
            let command = format!(
                "local ws = hl.get_active_special_workspace() or hl.get_active_workspace();                  if ws and ws.id == {} and not hl.get_active_window() then                  hl.dispatch(hl.dsp.focus({{window='address:{}'}})) end",
                restart.workspace.id, target.address
            );
            if let Err(error) = hypr(&["eval", &command]) {
                eprintln!("Foco do Hub após atualizar: {error}");
            }
        }
    }
    Ok(())
}

fn open(
    dir: &Path,
    data: &Path,
    profiles: &Path,
    background: bool,
    background_workspace: Option<Workspace>,
) -> Result<(), String> {
    let workspace = if background { None } else { Some(active_workspace()?) };
    let _launch = file_lock(&dir.join("launch.lock"))?;
    let existing = match read_status(dir)? {
        Some(Ok(ready)) if host_window(ready.pid)?.is_some() => Some(ready),
        _ => None,
    };
    let ready = match existing {
        Some(ready) => ready,
        None => {
            drop(file_lock(&dir.join("compositor.lock"))?);
            if let Some(installation) = Installation::running(profiles) {
                let recovered = installation.recover().map_err(|e| e.to_string())?;
                if recovered.is_some() {
                    let automation = profiles.with_file_name("automacao");
                    private_dir(&automation).map_err(|e| e.to_string())?;
                    chrome_update::publish(
                        &automation,
                        chrome_update::ERROR,
                        "Uma atualização interrompida foi revertida.",
                    )
                    .map_err(|e| e.to_string())?;
                    update_event(
                        &automation,
                        "aviso",
                        "atualizador.revertido",
                        "Uma atualização interrompida foi revertida.",
                    );
                }
                let id = recovered.as_deref().unwrap_or(&installation.id);
                if background_workspace.is_some() {
                    let bundled = installation.runtime_for(id).map_err(|error| error.to_string())?;
                    Runtime::installed(data, bundled)?.supports_background_title()?;
                }
                launch(dir, profiles, &installation.executable(), Some(id), background_workspace.as_ref())?
            } else {
                if background_workspace.is_some() {
                    Runtime::installed(data, None)?.supports_background_title()?;
                }
                launch(
                    dir,
                    profiles,
                    &env::current_exe().map_err(|e| e.to_string())?,
                    None,
                    background_workspace.as_ref(),
                )?
            }
        }
    };
    if ready.profiles != profiles {
        return Err("O Hub já está aberto com outra pasta de perfis.".into());
    }
    let target =
        host_window(ready.pid)?.ok_or("A janela do Hub foi fechada durante a abertura.")?;
    if let Some(workspace) = workspace {
        place_host_on(&target, &workspace, true)?;
    }
    if let Some(workspace) = background_workspace
        && target.workspace.id != workspace.id
    {
        return Err("O Hub está aberto em outra área de trabalho.".into());
    }
    println!("PokéHUB · uma janela com quatro perfis.");
    Ok(())
}

fn migrate_closed_installation(
    dir: &Path,
    data: &Path,
    profiles: &Path,
    legacy: &str,
    candidate: &str,
    recover: bool,
) -> Result<(), String> {
    let automation = profiles.with_file_name("automacao");
    private_dir(&automation).map_err(|error| error.to_string())?;
    let _work = chrome_update::drained(&automation)
        .map_err(|error| error.to_string())?
        .ok_or("Ainda há uma operação do Hub em andamento.")?;
    let _launch = file_lock(&dir.join("launch.lock"))?;
    let compositor = file_lock(&dir.join("compositor.lock"))?;
    let opening = file_lock(&dir.join("background-launch.lock"))?;
    for entry in fs::read_dir(dir).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        if entry.file_name().to_str().is_some_and(|name| {
            name.strip_prefix("sway-").is_some_and(|pid| pid.parse::<u32>().is_ok())
        }) {
            return Err("Há uma sessão Sway do Hub sem confirmação de encerramento.".into());
        }
    }
    for slot in 1..=4 {
        let profile = profiles.join(format!("conta-{slot}"));
        if let Some(pid) = profile_pid(&profile)?
            && Path::new("/proc").join(pid.to_string()).try_exists().map_err(|e| e.to_string())?
        {
            return Err(format!("O perfil da Conta {slot} está em uso."));
        }
    }
    let installation = Installation {
        root: profiles.with_file_name("hub-update"),
        id: legacy.into(),
    };
    if installation.runtime_for(legacy).map_err(|error| error.to_string())?.is_some() {
        return Err("A migração exige um pacote anterior sem Sway empacotado.".into());
    }
    let pending = installation.cold_migration_pending(candidate).map_err(|error| error.to_string())?;
    if recover {
        if pending {
            installation.recover().map_err(|error| error.to_string())?;
        }
        installation.verified_runtime(profiles).map_err(|error| error.to_string())?;
        return Ok(());
    }
    if pending {
        return Err("Há uma migração pendente. Use --recover-local-migration com os mesmos pacotes.".into());
    }
    installation.verified_runtime(profiles).map_err(|error| error.to_string())?;
    if installation.candidate().as_deref() != Some(candidate) {
        return Err("O pacote candidato não é a oferta local disponível.".into());
    }
    let runtime = installation.runtime_for(candidate).map_err(|error| error.to_string())?;
    if runtime.is_none() && !installation.root.join("packages").join(candidate)
        .join(chrome_update::WEBKIT_RUNTIME).is_dir()
    {
        return Err("O pacote candidato precisa incluir o Sway protegido ou o WebKit.".into());
    }
    Runtime::installed(data, runtime)?.supports_background_title()?;
    let workspace = Workspace { id: 3, name: "3".into() };
    let activated = installation.activate(candidate).map_err(|error| error.to_string());
    drop(opening);
    drop(compositor);
    match activated.and_then(|()| {
        launch(dir, profiles, &installation.executable(), Some(candidate), Some(&workspace))
    }) {
        Ok(_) => installation.commit().map_err(|error| {
            format!("A confirmação da migração falhou: {error}. Encerre o Hub antes de recuperar.")
        }),
        Err(error) => {
            let rollback = (|| {
                let _compositor = file_lock(&dir.join("compositor.lock"))?;
                let _opening = file_lock(&dir.join("background-launch.lock"))?;
                installation.recover().map_err(|error| error.to_string())?;
                installation.verified_runtime(profiles).map_err(|error| error.to_string())?;
                Ok::<_, String>(())
            })();
            match rollback {
                Ok(()) => Err(format!("A migração falhou: {error}. O pacote anterior foi restaurado.")),
                Err(rollback) => Err(format!("A migração falhou: {error}. Recuperação pendente: {rollback}")),
            }
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if let Some(origin) = args.first().and_then(|arg| arg.to_str())
        && origin.starts_with("chrome-extension://")
    {
        return chrome_restock::native_main(origin);
    }
    if let [mode, state, extension, webkit] = args.as_slice()
        && mode == "--stage-linux"
    {
        return chrome_update::stage(
            &std::path::absolute(state).map_err(|error| error.to_string())?,
            Path::new(extension), None, Some(Path::new(webkit)),
        );
    }
    if let [mode, state, extension, runtime @ ..] = args.as_slice()
        && mode == "--stage-local"
        && runtime.len() <= 2
    {
        return chrome_update::stage(
            Path::new(state),
            Path::new(extension),
            runtime.first().map(Path::new),
            runtime.get(1).map(Path::new),
        );
    }
    #[cfg(feature = "toolbar")]
    if let [mode, automation, mapped @ ..] = args.as_slice()
        && mode == "--toolbar"
    {
        return chrome_toolbar::run(Path::new(automation), mapped.first().map(PathBuf::from));
    }
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .ok_or("Pasta de dados do usuário indisponível.")?;
    let state = env::var_os("POKEAFK_HUB_STATE")
        .map(PathBuf::from)
        .unwrap_or_else(|| data.join("pokeafk-hub"));
    #[cfg(not(feature = "dev-logs"))]
    if args.first().is_some_and(|mode| mode == "--capture-windows") {
        return Err("A captura de janelas exige a edição dev.".into());
    }
    #[cfg(feature = "dev-logs")]
    if let [mode, action, account] = args.as_slice()
        && mode == "--capture-windows"
    {
        let action = action.to_str().filter(|action| matches!(*action, "start" | "status" | "stop" | "photos"))
            .ok_or("Use start, status, stop ou photos.")?;
        let account = account.to_str().and_then(|account| account.parse::<u8>().ok())
            .ok_or("Informe o número da conta.")?;
        let result = chrome_window_capture::control(&state.join("automacao"), account, action)
            .map_err(|error| error.to_string())?;
        println!("{}", serde_json::to_string(&result).map_err(|error| error.to_string())?);
        return Ok(());
    }
    if let [mode, choice] = args.as_slice()
        && mode == "--telemetria"
    {
        return chrome_telemetry::configure(&state, choice);
    }
    let runtime = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or("Sessão Linux sem XDG_RUNTIME_DIR.")?;
    let display = env::var_os("WAYLAND_DISPLAY")
        .map(|display| runtime.join(display))
        .ok_or("Sessão Linux sem Wayland.")?;
    if !fs::metadata(&display).is_ok_and(|meta| meta.file_type().is_socket()) {
        return Err("Socket Wayland do desktop indisponível.".into());
    }
    let dir = runtime.join("pokeafk-hub");
    private_dir(&dir).map_err(|e| e.to_string())?;
    if let [mode, profiles] = args.as_slice()
        && mode == "--serve"
    {
        let profiles = Path::new(profiles);
        let installation = Installation::running(profiles);
        if chrome_telemetry::resume(&state).is_err() {
            eprintln!("O Hub não conseguiu retomar a fila opcional de erros.");
        }
        let result = serve(&dir, &data, &display, profiles, installation.as_ref());
        {
            let automation = profiles.with_file_name("automacao");
            if automation.is_dir() {
                let (level, message) = match &result {
                    Ok(_) => ("info", "Sessão encerrada."),
                    Err(_) => ("erro", "Falha durante a sessão do Hub."),
                };
                chrome_activity::emit(&automation, None, level, "Hub", message);
            }
        }
        return match result {
            Ok(Some(update)) => restart(&dir, profiles, installation.as_ref().unwrap(), update),
            Ok(None) => Ok(()),
            Err(error) => {
                write_status(&dir, Err(error.clone()))?;
                Err(error)
            }
        };
    }
    let profiles = state.join("chrome-app");
    let profiles = std::path::absolute(profiles).map_err(|e| e.to_string())?;
    if let [mode, legacy, candidate] = args.as_slice()
        && (mode == "--migrate-local" || mode == "--recover-local-migration")
    {
        let (Some(legacy), Some(candidate)) = (legacy.to_str(), candidate.to_str()) else {
            return Err("Identificadores de pacote inválidos.".into());
        };
        return migrate_closed_installation(
            &dir, &data, &profiles, legacy, candidate, mode == "--recover-local-migration",
        );
    }
    let test_item = match args.first().and_then(|mode| mode.to_str()) {
        Some("--testar-bola") => Some(chrome_restock::TestItem::Ball),
        Some("--testar-pocao") => Some(chrome_restock::TestItem::Potion),
        Some("--testar-reviver") => Some(chrome_restock::TestItem::Reviver),
        _ => None,
    };
    let test_account = |arg: &std::ffi::OsStr| {
        arg.to_str().and_then(|arg| arg.parse::<u8>().ok()).ok_or("Conta inválida.")
    };
    #[cfg(feature = "dev-logs")]
    if let [_, account] = args.as_slice()
        && let Some(item) = test_item
    {
        return chrome_restock::queue_test_quote(
            &profiles.with_file_name("automacao"), test_account(account)?, item,
        );
    }
    #[cfg(feature = "dev-logs")]
    if let [mode, account, cap] = args.as_slice()
        && mode == "--testar-loot"
    {
        let cap = cap.to_str().and_then(|arg| arg.parse().ok()).ok_or("Limite de loot inválido.")?;
        return chrome_restock::queue_test_loot(
            &profiles.with_file_name("automacao"), test_account(account)?, cap,
        );
    }
    if let [_, account, stock, total] = args.as_slice()
        && let Some(item) = test_item
    {
        let account = test_account(account)?;
        let stock = stock
            .to_str()
            .and_then(|arg| arg.parse().ok())
            .ok_or("Estoque inválido.")?;
        let total = total
            .to_str()
            .and_then(|arg| arg.parse().ok())
            .ok_or("Teto inválido.")?;
        return chrome_restock::queue_test_purchase(
            &profiles.with_file_name("automacao"),
            account,
            item,
            stock,
            total,
        );
    }
    let (background, background_workspace) = match args.as_slice() {
        [] => (false, None),
        [arg] if arg == "--background" => (true, None),
        [arg, workspace] if arg == "--background" => {
            let id = workspace.to_str().and_then(|value| value.parse::<i32>().ok())
                .filter(|id| *id > 0)
                .ok_or("Informe um número de área de trabalho válido.")?;
            (true, Some(Workspace { id, name: id.to_string() }))
        }
        _ => {
            return Err("Uso: pokeafk-hub [--background [ÁREA] | --migrate-local ANTERIOR CANDIDATO | --recover-local-migration ANTERIOR CANDIDATO | --telemetria {ativar,desativar,status} | --testar-{bola,pocao,reviver} CONTA ESTOQUE TETO]".into());
        }
    };
    open(&dir, &data, &profiles, background, background_workspace)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("PokéHUB: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(hub_vulkan)]
    #[test]
    fn embedded_decoder_is_anonymous_and_rewound_for_the_toolbar() {
        let dir = std::env::temp_dir().join(format!("pokehub-gst-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut file = embedded_decoder(&dir).unwrap();
        fs::remove_dir(&dir).unwrap();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, include_bytes!(concat!(env!("OUT_DIR"), "/libgsthubvk.so")).as_slice());
    }

    #[test]
    fn restart_protects_its_source_workspace_independent_of_prior_focus() {
        let workspace = Workspace { id: 3, name: "3".into() };
        for was_focused in [false, true] {
            let restart = Restart {
                id: "fixture".into(),
                workspace: workspace.clone(),
                was_focused,
                _launch: File::open("/dev/null").unwrap(),
                _drained: File::open("/dev/null").unwrap(),
            };
            assert_eq!(restart.protected_workspace(), Some(&workspace));
        }
    }

    #[test]
    fn compositor_command_keeps_the_real_nested_route() {
        let runtime = Runtime { sway: "/fixture/sway".into(), swaymsg: "/fixture/swaymsg".into(), libs: Some("/fixture/lib".into()) };
        let log = File::open("/dev/null").unwrap();
        let command = runtime.sway_command(Path::new("/fixture/sway.conf"), Path::new("/fixture/session"), Path::new("/fixture/outer"), log);
        assert_eq!(command.get_program(), std::ffi::OsStr::new("/fixture/sway"));
        let env = |key: &str| command.get_envs().find(|(k,_)| *k == std::ffi::OsStr::new(key)).and_then(|(_, v)| v.map(std::ffi::OsStr::to_os_string));
        assert_eq!(env("WAYLAND_DISPLAY").as_deref(), Some(std::ffi::OsStr::new("/fixture/outer")));
        assert_eq!(env("XDG_RUNTIME_DIR").as_deref(), Some(std::ffi::OsStr::new("/fixture/session")));
        assert_eq!(env("WLR_BACKENDS").as_deref(), Some(std::ffi::OsStr::new("wayland")));
        assert_eq!(env("WLR_WL_OUTPUTS").as_deref(), Some(std::ffi::OsStr::new("1")));
        assert_eq!(env("WLR_SCENE_DISABLE_VISIBILITY").as_deref(), Some(std::ffi::OsStr::new("1")));
        assert_eq!(env("WLR_NO_HARDWARE_CURSORS").as_deref(), Some(std::ffi::OsStr::new("1")));
        assert_eq!(env("LD_LIBRARY_PATH").as_deref(), Some(std::ffi::OsStr::new("/fixture/lib")));
        assert_eq!(command.get_args().collect::<Vec<_>>(), [std::ffi::OsStr::new("--config"), std::ffi::OsStr::new("/fixture/sway.conf")]);
        for removed in ["WAYLAND_SOCKET", "SWAYSOCK", "DISPLAY"] {
            assert!(command.get_envs().any(|(key, value)| key == std::ffi::OsStr::new(removed) && value.is_none()));
        }
    }

    #[test]
    fn shows_the_hub_in_the_requested_workspace() {
        let target: HostWindow = serde_json::from_value(serde_json::json!({
            "address": "0xabcd", "pid": 21, "class": "wlroots", "mapped": true,
            "at": [0, 0], "size": [1920, 1080], "monitor": 0,
            "workspace": {"id": 4, "name": "4"}
        })).unwrap();
        let current = Workspace { id: 2, name: "2".into() };
        let actions = host_placement_actions(&target, &current, true).unwrap();
        assert_eq!(actions, [
            "hl.dsp.window.move({window='address:0xabcd', workspace=\"2\", follow=false})",
            "hl.dsp.focus({window='address:0xabcd'})",
        ]);
        assert_eq!(host_placement_actions(&target, &target.workspace, true).unwrap(), &actions[1..]);
        assert_eq!(host_placement_actions(&target, &current, false).unwrap(), &actions[..1]);
        assert!(host_placement_actions(&target, &target.workspace, false).unwrap().is_empty());
        let named = Workspace { id: -1337, name: "Estudos \"PK\"".into() };
        assert!(host_placement_actions(&target, &named, true).unwrap()[0].contains(r#"workspace="name:Estudos \"PK\"""#));
    }

    #[test]
    fn renders_at_physical_resolution_for_the_host_window() {
        assert_eq!(render_size([2376, 1287], 1.6), Some([3802, 2060]));
        assert_eq!(render_size([1800, 1000], 1.6), Some([2880, 1600]));
        assert_eq!(render_size([1800, 1000], 1.0), Some([1800, 1000]));
        assert_eq!(render_size([0, 1000], 1.6), None);
        assert_eq!(render_size([1800, 1000], f64::NAN), None);
    }

    #[test]
    fn accepts_only_the_expected_two_by_two_arrangement() {
        let rect = |x, y, height| Rect {
            x,
            y,
            width: 888,
            height,
        };
        let mut grid = [
            rect(8, 8, 488),
            rect(904, 8, 488),
            rect(8, 504, 487),
            rect(904, 504, 487),
        ];
        assert!(layout_is_grid(grid));
        grid.swap(1, 2);
        assert!(!layout_is_grid(grid));
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn toolbar_gets_the_outer_wayland_display_without_changing_nested_route() {
        let mut command = Command::new("fixture");
        command.env("WAYLAND_DISPLAY", "wayland-nested");
        route_toolbar_to_outer_display(
            &mut command,
            Path::new("/run/user/1000/wayland-outer"),
            Some("/run/user/1000".into()),
            Path::new("/run/user/1000/pokeafk-hub/sway-test"),
        );
        let value = |name: &str| {
            command
                .get_envs()
                .find(|(key, _)| *key == std::ffi::OsStr::new(name))
                .and_then(|(_, value)| value.map(std::ffi::OsStr::to_os_string))
        };
        #[cfg(feature = "lives-media")]
        assert_eq!(
            value("WEBKIT_GST_ALLOW_PLAYBACK_OF_INVISIBLE_VIDEOS").as_deref(),
            Some(std::ffi::OsStr::new("1"))
        );
        assert_eq!(
            value("WAYLAND_DISPLAY").as_deref(),
            Some(std::ffi::OsStr::new("wayland-nested"))
        );
        assert_eq!(
            value("XDG_RUNTIME_DIR").as_deref(),
            Some(std::ffi::OsStr::new("/run/user/1000/pokeafk-hub/sway-test"))
        );
        assert_eq!(
            value(chrome_toolbar::OUTER_WAYLAND_DISPLAY_ENV).as_deref(),
            Some(std::ffi::OsStr::new("/run/user/1000/wayland-outer"))
        );
        assert_eq!(
            value(chrome_toolbar::OUTER_XDG_RUNTIME_DIR_ENV).as_deref(),
            Some(std::ffi::OsStr::new("/run/user/1000"))
        );
    }
}

#[cfg(test)]
mod status_protocol_tests {
    use super::*;
    fn run(script: &str, enabled: bool) -> (Child, Option<RuntimeStatus>) {
        let mut cmd = Command::new("/usr/bin/python3");
        cmd.args(["-c", script]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        spawn_supervised(cmd, enabled).unwrap()
    }
    #[test]
    fn probe_allows_late_eof_but_never_late_data_or_an_open_endpoint() {
        use std::io::Write;
        for extra in [false, true] {
            let (mut parent, mut inherited) = status_pair().unwrap();
            let release = thread::spawn(move || {
                thread::sleep(Duration::from_millis(40));
                if extra { inherited.write_all(b"x").unwrap(); }
            });
            assert_eq!(probe_ended(&mut parent, Instant::now()+Duration::from_secs(2)), !extra);
            release.join().unwrap();
        }
        let (mut parent, _open) = status_pair().unwrap();
        assert!(!probe_ended(&mut parent, Instant::now()+Duration::from_millis(30)));
    }
    #[test]
    fn rejects_fixture_bad_eof_and_tracks_new_child() {
        let prefix = "import os,time; f=int(os.environ['POKEHUB_STATUS_FD_V1']); ";
        for (event, accepted) in [("POKEHUB_STATUS_PROBE_V1", true), ("POKEHUB_STATUS_PROBE_V2", false), ("POKEHUB_FIXTURE_CAP_V1", false)] {
            let mut command = Command::new("/usr/bin/python3");
            command.args(["-c", &format!("{prefix}os.write(f,b'{event}')")]);
            assert_eq!(status_version_probe(command), accepted);
        }
        let mut extra_probe = Command::new("/usr/bin/python3");
        extra_probe.args(["-c", &format!("{prefix}os.write(f,b'POKEHUB_STATUS_PROBE_V1'); os.write(f,b'x')")]);
        assert!(!status_version_probe(extra_probe));
        for bytes in ["POKEHUB_FIXTURE_CAP_V1", "POKEHUB_STATUS_READY_V2", "POKEHUB_STATUS_READY_V1extra"] {
            let (mut child, status) = run(&format!("{prefix}os.write(f,b'{bytes}'); time.sleep(3)"), true);
            assert!(status.is_none()); child.kill().unwrap(); child.wait().unwrap();
        }
        let (mut child, status) = run(&format!("{prefix}os.close(f); time.sleep(3)"), true);
        assert!(status.is_none()); child.kill().unwrap(); child.wait().unwrap();
        let (mut child, mut status) = run(&format!("{prefix}os.write(f,b'POKEHUB_STATUS_READY_V1'); time.sleep(3)"), true);
        assert!(status.as_mut().unwrap().live(&mut child));
        child.kill().unwrap(); child.wait().unwrap();
        assert!(!status.as_mut().unwrap().live(&mut child));
        let (mut fresh, mut current) = run(&format!("{prefix}os.write(f,b'POKEHUB_STATUS_READY_V1'); time.sleep(3)"), true);
        assert!(!status.as_mut().unwrap().live(&mut child));
        assert!(current.as_mut().unwrap().live(&mut fresh));
        current.take(); fresh.kill().unwrap(); fresh.wait().unwrap();
        let (mut child, status) = run("import time; time.sleep(3)", false);
        assert!(status.is_none()); child.kill().unwrap(); child.wait().unwrap();
        let (mut dead, status) = run("raise SystemExit(0)", true);
        assert!(status.is_none()); let _ = dead.wait();
        let (mut closes, mut status) = run(&format!("{prefix}os.write(f,b'POKEHUB_STATUS_READY_V1'); time.sleep(.2); os.close(f); time.sleep(3)"), true);
        thread::sleep(Duration::from_millis(350));
        assert!(!status.as_mut().unwrap().live(&mut closes));
        closes.kill().unwrap(); closes.wait().unwrap();
    }

    #[test]
    #[ignore = "requires isolated headless Sway runtimes"]
    fn real_sway_status_and_legacy_fallback() {
        let root = env::temp_dir().join(format!("sway-status-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let config = root.join("sway.conf");
        fs::write(&config, "output * enable\nxwayland disable\n").unwrap();
        let libs = PathBuf::from(env::var_os("TEST_SWAY_LIBS").unwrap());
        let installed = Installation { root: PathBuf::from(env::var_os("TEST_PACKAGE_ROOT").unwrap()), id: env::var("TEST_PACKAGE_ID").unwrap() };
        let verified = installed.verified_runtime(&root.join("empty-profiles")).unwrap().0.expect("verified format-2 runtime");
        let actual = verified.join("sway").into_os_string();
        let legacy_installation = Installation { root: PathBuf::from(env::var_os("TEST_LEGACY_ROOT").unwrap()), id: env::var("TEST_LEGACY_ID").unwrap() };
        let legacy = legacy_installation.verified_runtime(&root.join("empty-profiles")).unwrap().0.expect("verified legacy format-2 runtime");
        let paths = [actual.clone(), legacy.join("sway").into_os_string(), env::var_os("TEST_SWAY_STOCK").unwrap(), actual];
        for (index, executable) in paths.into_iter().enumerate() {
            let dir = root.join(format!("s{index}")); fs::create_dir(&dir).unwrap();
            let runtime = Runtime { sway: executable.into(), swaymsg: "/unused".into(), libs: Some(libs.clone()) };
            let mut cmd = runtime.sway_command(&config, &dir, Path::new("/unused"), File::create(root.join(format!("s{index}.log"))).unwrap());
            cmd.env_remove("WAYLAND_DISPLAY").env_remove("DBUS_SESSION_BUS_ADDRESS")
                .env("WLR_BACKENDS", "headless").env("WLR_HEADLESS_OUTPUTS", "1").env("WLR_RENDERER", "pixman");
            let mut preflight = runtime.command(&runtime.sway);
            preflight.arg("--version");
            let supported = index != 2 && status_version_probe(preflight);
            assert_eq!(supported, index == 0 || index == 3, "incorrect preflight for runtime {index}");
            let sockets = |pid: u32| -> std::collections::HashSet<_> {
                fs::read_dir(format!("/proc/{pid}/fd")).unwrap().flatten()
                    .filter_map(|entry| fs::read_link(entry.path()).ok())
                    .filter(|path| path.to_string_lossy().starts_with("socket:[")).collect()
            };
            let supervisor_sockets = sockets(std::process::id());
            let (mut child, mut status) = spawn_supervised(cmd, supported).unwrap();
            assert!(matches!(child.try_wait(), Ok(None)), "compositor failed to start");
            assert_eq!(status.is_some(), supported, "incorrect status for runtime {index}");
            if !supported {
                let environ = fs::read(format!("/proc/{}/environ", child.id())).unwrap();
                assert!(!environ.split(|byte| *byte == 0).any(|entry| entry.starts_with(b"POKEHUB_STATUS_FD_V1=")));
                assert!(supervisor_sockets.is_disjoint(&sockets(child.id())));
                eprintln!("legacy runtime {index}: no status variable or inherited supervisor socket");
            }
            if let Some(status) = status.as_mut() {
                assert!(status.live(&mut child));
                let fd = status.child_fd;
                let info = fs::read_to_string(format!("/proc/{}/fdinfo/{fd}", child.id())).unwrap();
                let flags = info.lines().find_map(|line| line.strip_prefix("flags:\t")).unwrap();
                assert_ne!(u64::from_str_radix(flags, 8).unwrap() & 0o2000000, 0, "child endpoint must be close-on-exec");
            }
            if index == 3 {
                let fd = status.as_ref().unwrap().child_fd;
                let path = PathBuf::from(format!("/proc/{}/fd/{fd}", child.id()));
                let original = fs::read_link(&path).unwrap();
                status.take();
                wait_for("neutral endpoint closes", 4, || Ok((fs::read_link(&path).map(|p| p != original).unwrap_or(true)).then_some(()))).unwrap();
                assert!(matches!(child.try_wait(), Ok(None)));
                eprintln!("neutral endpoint closed without terminating compositor");
            }
            child.kill().unwrap(); child.wait().unwrap();
            if let Some(status) = status.as_mut() { assert!(!status.live(&mut child)); }
            eprintln!("runtime {index}: expected status and child cleanup passed");
        }
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod host_watch_policy {
    use super::*;
    #[test]
    fn cancellation_after_first_child_read_wins_over_exit() {
        assert_eq!(child_watch_step(true,Some(false)),ChildWatchStep::Stop);
        assert_eq!(child_watch_step(true,None),ChildWatchStep::Stop);
        assert_eq!(child_watch_step(false,Some(false)),ChildWatchStep::ChildExited);
    }
    #[test]
    fn observed_child_exit_prevents_processing_a_valid_host() {
        assert_eq!(host_watch_step(false,Some(false),Ok(Some(7))),HostWatchStep::ChildExited);
        assert_eq!(host_watch_step(false,None,Ok(Some(7))),HostWatchStep::Retry);
        assert_eq!(host_watch_step(false,Some(true),Ok(Some(7))),HostWatchStep::Window(7));
        // The channel-only read cannot take or consume a child exit status.
        let _: fn(&RuntimeStatus) -> bool = RuntimeStatus::channel_live;
    }
    #[test]
    fn neutral_channel_loss_requires_an_independent_child_observation() {
        assert_eq!(child_watch_step(false,Some(false)),ChildWatchStep::ChildExited);
        assert_eq!(child_watch_step(false,None),ChildWatchStep::Retry);
        assert_eq!(child_watch_step(false,Some(true)),ChildWatchStep::Continue);
        assert_eq!(child_watch_step(true,Some(false)),ChildWatchStep::Stop);
    }
    #[test]
    fn query_error_retries_and_valid_observation_recovers() {
        assert_eq!(host_watch_step(false,Some(true),Err::<Option<u8>,_>(())),HostWatchStep::Retry);
        assert_eq!(host_watch_step(false,Some(true),Ok(Some(7))),HostWatchStep::Window(7));
    }
    #[test]
    fn cancellation_and_exit_take_priority_over_query_failure() {
        assert_eq!(host_watch_step(true,Some(true),Err::<Option<u8>,_>(())),HostWatchStep::Stop);
        assert_eq!(host_watch_step(false,Some(false),Err::<Option<u8>,_>(())),HostWatchStep::ChildExited);
        assert_eq!(host_watch_step(true,Some(false),Err::<Option<u8>,_>(())),HostWatchStep::Stop);
    }
    #[test]
    fn unknown_child_status_never_uses_window() {
        assert_eq!(host_watch_step(false,None,Ok(Some(7))),HostWatchStep::Retry);
        assert_eq!(host_watch_step(false,None,Ok::<Option<u8>,()>(None)),HostWatchStep::Retry);
    }
    #[test]
    fn repeated_query_errors_do_not_hide_cancel_or_exit() {
        for _ in 0..8 {
            assert_eq!(host_watch_step(false,Some(true),Err::<Option<u8>,_>(())),HostWatchStep::Retry);
        }
        assert_eq!(host_watch_step(true,Some(true),Err::<Option<u8>,_>(())),HostWatchStep::Stop);
        assert_eq!(host_watch_step(false,Some(false),Ok(Some(7))),HostWatchStep::ChildExited);
        assert_eq!(host_watch_step(true,Some(true),Ok(Some(7))),HostWatchStep::Stop);
    }
    #[test]
    fn absent_window_keeps_legacy_stop_behavior() {
        assert_eq!(host_watch_step(false,Some(true),Ok::<Option<u8>,()>(None)),HostWatchStep::Stop);
    }
    #[test]
    fn outage_diagnostic_occurs_once_per_episode() {
        let mut last = None;
        assert!(chrome_activity::error_episode(&mut last,Some(())));
        assert!(!chrome_activity::error_episode(&mut last,Some(())));
        assert!(!chrome_activity::error_episode(&mut last,None));
        assert!(chrome_activity::error_episode(&mut last,Some(())));
    }
}

#[cfg(test)]
mod diagnostic_tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    struct BrokenWriter;

    impl Write for BrokenWriter {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> { Err(io::ErrorKind::BrokenPipe.into()) }
        fn flush(&mut self) -> io::Result<()> { Err(io::ErrorKind::BrokenPipe.into()) }
    }

    #[test]
    fn failed_diagnostic_write_does_not_panic_or_interrupt_caller() {
        write_diagnostic(&mut BrokenWriter, Duration::ZERO, "cleanup_begin", Diagnostic::category("error"));
        let mut next = Vec::new();
        write_diagnostic(&mut next, Duration::ZERO, "next", Diagnostic::category("ok"));
        assert!(!next.is_empty());
    }

    #[test]
    fn repeated_query_is_replayed_before_child_exit_without_flood() {
        let mut watch = WatchDiagnostics::default();
        let mut log = Vec::new();
        let result = Diagnostic::exited(std::process::ExitStatus::from_raw(124 << 8));
        assert!(watch.query(&mut log, QueryObservation {
            before: Duration::from_micros(10), completed: Duration::from_micros(20), result,
        }));
        let initial_size = log.len();
        assert!(!watch.query(&mut log, QueryObservation {
            before: Duration::from_micros(30), completed: Duration::from_micros(40), result,
        }));
        assert_eq!(log.len(), initial_size);
        watch.child(&mut log, Duration::from_micros(50), "compositor_after_query",
            Diagnostic::exited(std::process::ExitStatus::from_raw(9)), false, false);
        let text = std::str::from_utf8(&log).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 5);
        assert!(lines[2].contains("t_us=30 etapa=compositor_before_query"));
        assert!(lines[3].contains("t_us=40 etapa=host_query categoria=process_exit codigo=Some(124)"));
        assert!(lines[4].contains("t_us=50 etapa=compositor_after_query categoria=process_exit codigo=None sinal=Some(9)"));
        let terminal_size = log.len();
        watch.latest_query(&mut log);
        assert_eq!(log.len(), terminal_size);
    }

    #[test]
    fn exit_status_preserves_code_and_signal_without_guessing_timeout() {
        assert_eq!(Diagnostic::exited(std::process::ExitStatus::from_raw(124 << 8)),
            Diagnostic { category: "process_exit", code: Some(124), signal: None });
        assert_eq!(Diagnostic::exited(std::process::ExitStatus::from_raw(9)),
            Diagnostic { category: "process_exit", code: None, signal: Some(9) });
        assert_eq!(Diagnostic::query_ok("invalid_json").code, Some(0));
        assert_ne!(Diagnostic::query_ok("window_absent_or_unmapped"),
            Diagnostic::query_ok("window_ambiguous_or_invalid"));
    }
}
