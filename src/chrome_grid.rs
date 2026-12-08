mod chrome_activity;
mod chrome_dashboard;
#[cfg(all(feature = "toolbar", feature = "dev-logs"))]
mod chrome_log;
#[cfg(feature = "toolbar")]
mod chrome_pages;
mod chrome_restock;
mod chrome_telemetry;
#[cfg(feature = "toolbar")]
mod chrome_summary;
#[cfg(feature = "toolbar")]
mod chrome_toolbar;
mod chrome_update;
use chrome_update::Installation;
use pokeafk_hub::restock;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::env;
use std::fs::{self, DirBuilder, File};
use std::io;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt};
use std::os::unix::process::CommandExt;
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
    #[cfg_attr(not(feature = "dev-logs"), allow(dead_code))]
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
    fn installed(data: &Path) -> Result<Self, String> {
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
        if let Some(libs) = &self.libs {
            command.env("LD_LIBRARY_PATH", libs);
        }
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

fn output(command: &mut Command) -> Result<String, String> {
    let out = command
        .output()
        .map_err(|e| format!("{:?}: {e}", command.get_program()))?;
    if !out.status.success() {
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
    String::from_utf8(out.stdout).map_err(|e| e.to_string())
}

fn hypr(args: &[&str]) -> Result<String, String> {
    output(
        Command::new("/usr/bin/timeout")
            .args(["2s", "hyprctl"])
            .args(args),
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

fn show_host_on(target: &HostWindow, workspace: &Workspace) -> Result<(), String> {
    for action in show_host_actions(target, workspace)? {
        host_dispatch(&action)?;
    }
    Ok(())
}

fn show_host_actions(target: &HostWindow, workspace: &Workspace) -> Result<Vec<String>, String> {
    let address = &target.address;
    let mut actions = Vec::with_capacity(2);
    if target.workspace != *workspace {
        let workspace = serde_json::to_string(&workspace.selector()?).map_err(|e| e.to_string())?;
        actions.push(format!(
            "hl.dsp.window.move({{window='address:{address}', workspace={workspace}, follow=false}})"
        ));
    }
    actions.push(format!("hl.dsp.focus({{window='address:{address}'}})"));
    Ok(actions)
}

fn host_window(pid: u32) -> Result<Option<HostWindow>, String> {
    let clients: Vec<HostWindow> = serde_json::from_str(&hypr(&["-j", "clients"])?)
        .map_err(|e| format!("Hyprland retornou uma lista de janelas inválida: {e}"))?;
    let mut matches = clients
        .into_iter()
        .filter(|w| w.pid == pid && w.class == "wlroots" && w.mapped);
    let Some(window) = matches.next() else {
        return Ok(None);
    };
    let address = window.address.strip_prefix("0x").unwrap_or("");
    if matches.next().is_some()
        || address.is_empty()
        || !address.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("O Hub esperava uma única janela do compositor interno.".into());
    }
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
    _launch: File,
    _drained: File,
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

fn watch_output(
    runtime: &Runtime,
    socket: &Path,
    pid: u32,
    dir: &Path,
    automation: &Path,
    installation: Option<&Installation>,
) -> Result<Option<Restart>, String> {
    let mut previous_error = None;
    let mut update_error = None;
    let mut seen = None;
    let mut offered = None;
    let mut releases = chrome_update::release::Checker::new();
    let cancel = dir.join(format!("cancel-{}", std::process::id()));
    while let Some(host) = host_window(pid)? {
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
                        if let Err(error) = installation.verify(&id) {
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
                                &format!("Pacote de atualização inválido: {error}"),
                            )?;
                            return Ok(None);
                        }
                        publish(automation, RESTARTING, "")?;
                        update_event(
                            automation,
                            "info",
                            "atualizador.aplicacao_autorizada",
                            "Pedido confirmado. Operações em andamento encerradas.",
                        );
                        return Ok(Some(Restart {
                            id,
                            workspace: host.workspace.clone(),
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

fn serve(
    dir: &Path,
    data: &Path,
    parent_display: &Path,
    profiles: &Path,
    installation: Option<&Installation>,
) -> Result<Option<Restart>, String> {
    let _owner = file_lock(&dir.join("compositor.lock"))?;
    let runtime = Runtime::installed(data)?;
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
    if let Some(installation) = installation {
        installation
            .verify_running_extension(profiles)
            .map_err(|error| error.to_string())?;
    }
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
    let mut sway = runtime
        .command(&runtime.sway)
        .args(["--config"])
        .arg(&config)
        .env("XDG_RUNTIME_DIR", &session)
        .env("WAYLAND_DISPLAY", parent_display)
        .env("WLR_BACKENDS", "wayland")
        .env("WLR_WL_OUTPUTS", "1")
        // Draw the pointer in the Hub frame instead of passing its image to the outer compositor.
        .env("WLR_NO_HARDWARE_CURSORS", "1")
        .env_remove("SWAYSOCK")
        .env_remove("WAYLAND_SOCKET")
        .env_remove("DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log))
        .spawn()
        .map_err(|e| format!("Falha ao iniciar o Sway: {e}"))?;
    let pid = sway.id();
    let socket = match wait_for("o socket do Sway", 8, || {
        if let Some(status) = sway.try_wait().map_err(|e| e.to_string())? {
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
            let mut command = Command::new(env::current_exe().map_err(|e| e.to_string())?);
            let fonts = automation.with_file_name("visor").join("fonts.conf");
            if fonts.is_file() {
                command.env("FONTCONFIG_FILE", fonts);
            }
            route_toolbar_to_outer_display(
                &mut command,
                parent_display,
                env::var_os("XDG_RUNTIME_DIR"),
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
                    .stdin(Stdio::null())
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
        watch_output(&runtime, &socket, pid, dir, &automation, installation)
    })();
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
) {
    command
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
) -> Result<Ready, String> {
    drop(file_lock(&dir.join("compositor.lock"))?);
    chrome_update::clear(dir, "status.json").map_err(|e| e.to_string())?;
    let log = File::options()
        .create(true)
        .append(true)
        .open(dir.join("hub.log"))
        .map_err(|e| e.to_string())?;
    let mut child = Command::new(executable)
        .arg("--serve")
        .arg(profiles)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log))
        .spawn()
        .map_err(|e| e.to_string())?;
    let result = wait_for("a versão do Hub iniciar", 100, || {
        match read_status(dir)? {
            Some(Ok(ready)) if ready.server == child.id() && ready.build.as_deref() == build => {
                if host_window(ready.pid)?.is_some() {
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
        launch(dir, profiles, &installation.executable(), Some(&restart.id))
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
        show_host_on(&target, &restart.workspace)?;
    }
    Ok(())
}

fn open(dir: &Path, profiles: &Path, background: bool) -> Result<(), String> {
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
                launch(
                    dir,
                    profiles,
                    &installation.executable(),
                    Some(recovered.as_deref().unwrap_or(&installation.id)),
                )?
            } else {
                launch(
                    dir,
                    profiles,
                    &env::current_exe().map_err(|e| e.to_string())?,
                    None,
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
        show_host_on(&target, &workspace)?;
    }
    println!("PokéHUB · uma janela com quatro perfis.");
    Ok(())
}

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if let Some(origin) = args.first().and_then(|arg| arg.to_str())
        && origin.starts_with("chrome-extension://")
    {
        return chrome_restock::native_main(origin);
    }
    if let [mode, state, extension] = args.as_slice()
        && mode == "--stage-local"
    {
        return chrome_update::stage(Path::new(state), Path::new(extension));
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
    let test_item = match args.first().and_then(|mode| mode.to_str()) {
        Some("--testar-bola") => Some(chrome_restock::TestItem::Ball),
        Some("--testar-pocao") => Some(chrome_restock::TestItem::Potion),
        Some("--testar-reviver") => Some(chrome_restock::TestItem::Reviver),
        _ => None,
    };
    if let [_, account, stock, total] = args.as_slice()
        && let Some(item) = test_item
    {
        let account = account
            .to_str()
            .and_then(|arg| arg.parse().ok())
            .ok_or("Conta inválida.")?;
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
    let background = match args.as_slice() {
        [] => false,
        [arg] if arg == "--background" => true,
        _ => {
            return Err("Uso: pokeafk-hub [--background | --telemetria {ativar,desativar,status} | --testar-{bola,pocao,reviver} CONTA ESTOQUE TETO]".into());
        }
    };
    open(&dir, &profiles, background)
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

    #[test]
    fn shows_the_hub_in_the_requested_workspace() {
        let target: HostWindow = serde_json::from_value(serde_json::json!({
            "address": "0xabcd", "pid": 21, "class": "wlroots", "mapped": true,
            "at": [0, 0], "size": [1920, 1080], "monitor": 0,
            "workspace": {"id": 4, "name": "4"}
        })).unwrap();
        let current = Workspace { id: 2, name: "2".into() };
        let actions = show_host_actions(&target, &current).unwrap();
        assert_eq!(actions, [
            "hl.dsp.window.move({window='address:0xabcd', workspace=\"2\", follow=false})",
            "hl.dsp.focus({window='address:0xabcd'})",
        ]);
        assert_eq!(show_host_actions(&target, &target.workspace).unwrap(), &actions[1..]);
        let named = Workspace { id: -1337, name: "Estudos \"PK\"".into() };
        assert!(show_host_actions(&target, &named).unwrap()[0].contains(r#"workspace="name:Estudos \"PK\"""#));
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
        );
        let value = |name: &str| {
            command
                .get_envs()
                .find(|(key, _)| *key == std::ffi::OsStr::new(name))
                .and_then(|(_, value)| value.map(std::ffi::OsStr::to_os_string))
        };
        assert_eq!(
            value("WAYLAND_DISPLAY").as_deref(),
            Some(std::ffi::OsStr::new("wayland-nested"))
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
