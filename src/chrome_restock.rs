use crate::restock::{BALLS, ItemStock, POTIONS, Preferences, REVIVER, order};
use crate::{APP_ID, HostWindow, Node, Runtime};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
#[cfg(feature = "toolbar")]
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs, thread};

pub const EXTENSION_ORIGIN: &str = "chrome-extension://nfhekdjmacjhgnpdjmafikijidkkamhp/";
const HOST: &str = "io.pokeafk.hub";
const GAME: &str = "https://pokeafk.io";
const IDENTITY_TYPE: &str = "pokeafk.hub.account.identity";
const CONTROL_TYPE: &str = "pokeafk.hub.control";
const MAX_FRAME: usize = 256 * 1024;
const REPLY_TIMEOUT: Duration = Duration::from_secs(35);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Control {
    pub prefs: Preferences,
    pub enabled: bool,
    pub inspect: u64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    pub connected: bool,
    pub busy: bool,
    pub paused: bool,
    pub message: String,
    pub next: Option<u64>,
    pub character: Option<String>,
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub quotes: BTreeMap<String, ItemStock>,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            connected: false,
            busy: false,
            paused: false,
            message: "Extensão desconectada".into(),
            next: None,
            character: None,
            email: None,
            avatar: None,
            quotes: BTreeMap::new(),
        }
    }
}

fn read<T: DeserializeOwned + Default>(path: &Path) -> T {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn atomic_write(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let temporary = path.with_extension(format!("{}.new", std::process::id()));
    fs::write(&temporary, serde_json::to_vec_pretty(value)?)?;
    fs::rename(temporary, path)
}

fn control_file(dir: &Path, account: u8) -> PathBuf {
    dir.join(format!("conta-{account}.json"))
}

fn lock_control(dir: &Path, account: u8) -> io::Result<fs::File> {
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(format!("conta-{account}-controle.lock")))?;
    lock.lock()?;
    Ok(lock)
}

fn status_file(dir: &Path, account: u8) -> PathBuf {
    dir.join(format!("conta-{account}-status.json"))
}

fn test_file(dir: &Path, account: u8) -> PathBuf {
    dir.join(format!("conta-{account}-compra-de-teste.json"))
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum TestItem {
    Ball,
    Potion,
    Reviver,
}

impl TestItem {
    fn name(self) -> &'static str {
        match self {
            Self::Ball => BALLS[0],
            Self::Potion => POTIONS[0],
            Self::Reviver => REVIVER,
        }
    }

    fn set_target(self, prefs: &mut Preferences, target: u32) {
        match self {
            Self::Ball => {
                prefs.ball_kind = 0;
                prefs.ball_target = target;
            }
            Self::Potion => {
                prefs.potion_kind = 0;
                prefs.potion_target = target;
            }
            Self::Reviver => prefs.revive_target = target,
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct TestPurchase {
    item: TestItem,
    stock: u32,
    max_total: u64,
    expires: u64,
}

impl TestPurchase {
    fn allowed(self, control: Control) -> bool {
        let (kind, target) = match self.item {
            TestItem::Ball => (control.prefs.ball_kind, control.prefs.ball_target),
            TestItem::Potion => (control.prefs.potion_kind, control.prefs.potion_target),
            TestItem::Reviver => (0, control.prefs.revive_target),
        };
        !control.enabled
            && kind == 0
            && self.stock.checked_add(1) == Some(target)
            && UNIX_EPOCH
                .elapsed()
                .is_ok_and(|now| now.as_secs() <= self.expires)
    }
}

pub fn queue_test_purchase(
    dir: &Path,
    account: u8,
    item: TestItem,
    stock: u32,
    max_total: u64,
) -> Result<(), String> {
    if !(1..=4).contains(&account) || stock >= 100_000 || max_total == 0 {
        return Err("Conta, estoque ou teto da compra de teste inválido.".into());
    }
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(format!("conta-{account}-pedido.lock")))
        .map_err(|e| e.to_string())?;
    lock.try_lock()
        .map_err(|_| "Já há um pedido de teste em preparação.")?;
    let _control_lock = lock_control(dir, account).map_err(|e| e.to_string())?;
    let status = load_status(dir, account);
    let mut control = load_control(dir, account);
    let path = test_file(dir, account);
    if !status.connected || status.busy || status.paused || control.enabled || path.exists() {
        return Err("A conta precisa estar conectada, livre e com Auto desligado.".into());
    }
    let test = TestPurchase {
        item,
        stock,
        max_total,
        expires: UNIX_EPOCH.elapsed().map_err(|e| e.to_string())?.as_secs() + 90,
    };
    item.set_target(&mut control.prefs, stock + 1);
    save_control(dir, account, control).map_err(|e| e.to_string())?;
    atomic_write(&path, &test).map_err(|e| e.to_string())?;
    println!(
        "Conta {account} · teste de uma {}, meta {} e teto ₽{max_total}.",
        item.name(),
        stock + 1
    );
    Ok(())
}

fn claim_test(dir: &Path, account: u8) -> io::Result<Option<TestPurchase>> {
    let path = test_file(dir, account);
    match fs::read(&path) {
        Ok(bytes) => {
            // Consume the request before sending any browser action, including after a reconnect.
            fs::remove_file(&path)?;
            Ok(Some(serde_json::from_slice(&bytes)?))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn load_control(dir: &Path, account: u8) -> Control {
    let mut control: Control = read(&control_file(dir, account));
    control.prefs = control.prefs.normalized();
    control
}

pub fn save_control(dir: &Path, account: u8, control: Control) -> io::Result<()> {
    atomic_write(&control_file(dir, account), &control)
}

pub fn load_status(dir: &Path, account: u8) -> Status {
    read(&status_file(dir, account))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum DrawerRequest {
    State {},
    Set { field: DrawerField, value: Value },
    Inspect {},
    Asset { name: DrawerAsset },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DrawerField {
    Hours,
    BallKind,
    BallTarget,
    PotionKind,
    PotionTarget,
    ReviveTarget,
    Enabled,
}

impl DrawerField {
    fn set(self, control: &mut Control, value: Value) -> Result<(), &'static str> {
        let number = |min, max| {
            value
                .as_u64()
                .filter(|number| (min..=max).contains(number))
                .map(|number| number as u32)
                .ok_or("O valor informado está fora do intervalo permitido.")
        };
        match self {
            Self::Hours => control.prefs.hours = number(1, 168)?,
            Self::BallKind => control.prefs.ball_kind = number(0, BALLS.len() as u64 - 1)?,
            Self::BallTarget => control.prefs.ball_target = number(0, 100_000)?,
            Self::PotionKind => control.prefs.potion_kind = number(0, POTIONS.len() as u64 - 1)?,
            Self::PotionTarget => control.prefs.potion_target = number(0, 100_000)?,
            Self::ReviveTarget => control.prefs.revive_target = number(0, 100_000)?,
            Self::Enabled => {
                control.enabled = value.as_bool().ok_or("Estado de Auto inválido.")?;
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum DrawerAsset {
    Images,
    Sans,
    Mono,
}

impl DrawerAsset {
    fn read(self, root: &Path) -> io::Result<Value> {
        // Keep each serialized byte array below the native messaging envelope limit.
        const LIMIT: u64 = 200_000;
        let read = |file| -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            fs::File::open(root.join(file))?
                .take(LIMIT + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() as u64 > LIMIT {
                return Err(io::Error::other("Arquivo visual maior que o limite."));
            }
            Ok(bytes)
        };
        match self {
            Self::Sans => Ok(json!(read("fonts/tektur.ttf")?)),
            Self::Mono => Ok(json!(read("fonts/ibm-plex-mono.ttf")?)),
            Self::Images => {
                let mut entries = BTreeMap::new();
                for (file, key) in [
                    ("poke-ball.png", "poke-ball"),
                    ("great-ball.png", "great-ball"),
                    ("net-ball.png", "net-ball"),
                    ("ultra-ball.png", "ultra-ball"),
                    ("afk-ball.png", "afk-ball"),
                    ("potion.png", "potion"),
                    ("super-potion.png", "super-potion"),
                    ("hyper-potion.png", "hyper-potion"),
                    ("revive.png", "revive"),
                    ("stopwatch.svg", "stopwatch"),
                ] {
                    match read(file) {
                        Ok(bytes) => {
                            entries.insert(key, bytes);
                        }
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error),
                    }
                }
                Ok(json!(entries))
            }
        }
    }
}

fn drawer_request(dir: &Path, account: u8, request: DrawerRequest) -> Result<Value, String> {
    match request {
        DrawerRequest::State {} => {}
        DrawerRequest::Set { field, value } => {
            let _lock = lock_control(dir, account).map_err(|error| error.to_string())?;
            let mut control = load_control(dir, account);
            field.set(&mut control, value)?;
            save_control(dir, account, control).map_err(|error| error.to_string())?;
        }
        DrawerRequest::Inspect {} => {
            let _lock = lock_control(dir, account).map_err(|error| error.to_string())?;
            let mut control = load_control(dir, account);
            control.inspect = control.inspect.saturating_add(1);
            save_control(dir, account, control).map_err(|error| error.to_string())?;
        }
        DrawerRequest::Asset { name } => {
            return name
                .read(&dir.with_file_name("visor"))
                .map_err(|_| "Recurso visual indisponível.".into());
        }
    }
    let control = load_control(dir, account);
    let status = load_status(dir, account);
    Ok(json!({
        "account": account, "prefs": control.prefs, "enabled": control.enabled,
        "connected": status.connected, "busy": status.busy, "paused": status.paused,
        "message": status.message, "next": status.next
    }))
}

#[cfg(feature = "toolbar")]
pub fn open_extension_settings(dir: &Path, account: u8) -> io::Result<()> {
    let profile = dir
        .with_file_name("chrome-app")
        .join(format!("conta-{account}"));
    let owner = fs::read_link(profile.join("SingletonLock"))?;
    let pid = owner
        .to_str()
        .and_then(|name| name.rsplit_once('-')?.1.parse::<u32>().ok())
        .ok_or_else(|| io::Error::other("Perfil do Chrome não identificado."))?;
    if !fs::read_link(format!("/proc/{pid}/exe"))?.ends_with("google/chrome/chrome") {
        return Err(io::Error::other("O Chrome desta conta está fechado."));
    }
    let mut child = Command::new("/usr/bin/google-chrome-stable")
        .arg(format!("--user-data-dir={}", profile.display()))
        .args(["--new-window", "chrome://extensions/"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

pub fn prepare(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(dir)?;
    for account in 1..=4 {
        match fs::remove_file(test_file(dir, account)) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
        let mut control = load_control(dir, account);
        control.enabled = false;
        save_control(dir, account, control)?;
        atomic_write(&status_file(dir, account), &Status::default())?;
    }
    match fs::remove_file(dir.join("desktop.json")) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    Ok(())
}

pub fn register_desktop(dir: &Path, runtime: &Runtime, socket: &Path, pid: u32) -> io::Result<()> {
    atomic_write(
        &dir.join("desktop.json"),
        &json!({"runtime": runtime, "socket": socket, "pid": pid}),
    )
}

#[derive(Deserialize)]
struct Desktop {
    runtime: Runtime,
    socket: PathBuf,
    pid: u32,
}

#[derive(Deserialize)]
struct Pointer {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

fn click_inside_hub(dir: &Path, account: u8, point: Value) -> Result<(), String> {
    let desktop: Desktop =
        serde_json::from_slice(&fs::read(dir.join("desktop.json")).map_err(|e| e.to_string())?)
            .map_err(|_| "A sessão gráfica do Hub não está disponível.")?;
    let point: Pointer =
        serde_json::from_value(point).map_err(|_| "O painel retornou uma posição inválida.")?;
    if !(0.0..point.width).contains(&point.x) || !(0.0..point.height).contains(&point.y) {
        return Err("O controle está fora do painel da conta.".into());
    }
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("ponteiro.lock"))
        .map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    let profile = dir
        .with_file_name("chrome-app")
        .join(format!("conta-{account}"));
    let pid = crate::profile_pid(&profile)?.ok_or("O Chrome da conta foi fechado.")?;
    let tree: Node = desktop.runtime.msg(&desktop.socket, &["-t", "get_tree"])?;
    if tree
        .descendants()
        .any(|n| n.app_id.as_deref().is_some_and(|id| id != APP_ID))
    {
        return Err("Feche a janela auxiliar do Chrome para continuar a consulta.".into());
    }
    let mut matches = tree.chrome().filter(|node| node.pid == Some(pid));
    let window = matches
        .next()
        .ok_or("Não encontrei o painel desta conta.")?;
    if matches.next().is_some() {
        return Err("Há mais de um painel para esta conta.".into());
    }
    let scale_x = f64::from(window.rect.width) / point.width;
    let scale_y = f64::from(window.rect.height) / point.height;
    if !(0.25..=5.0).contains(&scale_x)
        || !(0.25..=5.0).contains(&scale_y)
        || (scale_x - scale_y).abs() > 0.035
    {
        return Err("O tamanho do painel mudou. Tente consultar novamente.".into());
    }
    let x = window.rect.x + (point.x * scale_x).floor() as i32;
    let y = window.rect.y + (point.y * scale_y).floor() as i32;
    let mut commands = format!(
        "seat seat0 cursor set {x} {y}; seat seat0 cursor press button1; seat seat0 cursor release button1"
    );
    if let Some(previous) = tree.chrome().find(|node| node.focused)
        && previous.id != window.id
    {
        commands.push_str(&format!("; [con_id={}] focus", previous.id));
    }
    if let Some((old_x, old_y)) = cursor_inside_host(desktop.pid) {
        commands.push_str(&format!("; seat seat0 cursor set {old_x} {old_y}"));
    }
    desktop.runtime.dispatch(&desktop.socket, &commands)
}

fn cursor_inside_host(pid: u32) -> Option<(i32, i32)> {
    let windows: Vec<HostWindow> =
        serde_json::from_str(&crate::hypr(&["-j", "clients"]).ok()?).ok()?;
    let host = windows
        .into_iter()
        .find(|window| window.pid == pid && window.class == "wlroots" && window.mapped)?;
    let pointer: Value = serde_json::from_str(&crate::hypr(&["-j", "cursorpos"]).ok()?).ok()?;
    let x = i32::try_from(pointer["x"].as_i64()?).ok()? - host.at[0];
    let y = i32::try_from(pointer["y"].as_i64()?).ok()? - host.at[1];
    ((0..host.size[0]).contains(&x) && (0..host.size[1]).contains(&y)).then_some((x, y))
}

pub fn register_hosts(executable: &Path, profiles: &Path) -> Result<(), String> {
    for account in 1..=4 {
        let profile = profiles.join(format!("conta-{account}"));
        register_host(executable, profiles, &profile, account)?;
    }
    Ok(())
}

fn register_host(
    executable: &Path,
    profiles: &Path,
    profile: &Path,
    account: u8,
) -> Result<(), String> {
    let dir = profile.join("NativeMessagingHosts");
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&dir)
        .map_err(|e| e.to_string())?;
    let path = dir.join(format!("{HOST}.json"));
    let bootstrap = dir.join("pokeafk-hub");
    let executable = crate::shell_arg(executable)?;
    let automation = crate::shell_arg(&profiles.with_file_name("automacao"))?;
    let script = format!(
        "#!/bin/sh\nPOKEAFK_HUB_ACCOUNT={account} POKEAFK_HUB_AUTOMATION_DIR={automation} exec {executable} \"$@\"\n"
    );
    match fs::read_to_string(&bootstrap) {
        Ok(existing) if existing == script => (),
        Ok(_) => {
            return Err(format!(
                "O Chrome já tem um inicializador diferente em {}.",
                bootstrap.display()
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let mut file = fs::File::options()
                .write(true)
                .create_new(true)
                .mode(0o700)
                .open(&bootstrap)
                .map_err(|e| e.to_string())?;
            file.write_all(script.as_bytes())
                .map_err(|e| e.to_string())?;
        }
        Err(e) => return Err(e.to_string()),
    }
    let manifest = json!({
        "name": HOST,
        "description": "Reposição por conta no PokéAFK Hub",
        "type": "stdio",
        "path": bootstrap,
        "allowed_origins": [EXTENSION_ORIGIN]
    });
    match fs::read(&path) {
        Ok(data) if serde_json::from_slice::<Value>(&data).ok().as_ref() == Some(&manifest) => {
            Ok(())
        }
        Ok(_) => Err(format!(
            "O Chrome já tem outro registro em {}.",
            path.display()
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            atomic_write(&path, &manifest).map_err(|e| e.to_string())
        }
        Err(e) => Err(e.to_string()),
    }
}

#[derive(Deserialize)]
struct Reply {
    id: u64,
    ok: Option<Value>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct AccountIdentity {
    character: Option<String>,
    email: Option<String>,
    avatar: Option<String>,
}

pub fn valid_avatar(value: &str) -> bool {
    // The prefix includes the PNG signature, IHDR and the 32×32 dimensions.
    const HEADER: &str = "iVBORw0KGgoAAAANSUhEUgAAACAAAAAg";
    let body = value.trim_end_matches('=');
    value.len() <= 8192
        && value.len().is_multiple_of(4)
        && value.len() - body.len() <= 2
        && body.starts_with(HEADER)
        && body
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
}

impl AccountIdentity {
    fn from_frame(frame: Value) -> Option<Self> {
        let fields = frame.as_object()?;
        if fields.len() != 3 + usize::from(fields.contains_key("avatar"))
            || !fields.contains_key("character")
            || !fields.contains_key("email")
        {
            return None;
        }
        let identity: Self = serde_json::from_value(frame).ok()?;
        let valid_text = |text: &str, max_len| {
            !text.is_empty()
                && text == text.trim()
                && text.chars().count() <= max_len
                && !text.chars().any(char::is_control)
        };
        let valid_email = identity.email.as_deref().is_none_or(|email| {
            valid_text(email, 254)
                && identity.character.is_some()
                && !email.chars().any(char::is_whitespace)
                && email.split_once('@').is_some_and(|(user, domain)| {
                    !user.is_empty() && !domain.contains('@') && domain.contains('.')
                })
        });
        (identity
            .character
            .as_deref()
            .is_none_or(|name| valid_text(name, 80))
            && valid_email
            && identity
                .avatar
                .as_deref()
                .is_none_or(|avatar| identity.character.is_some() && valid_avatar(avatar)))
        .then_some(identity)
    }
}

fn read_frame(input: &mut impl Read) -> io::Result<Value> {
    let mut size = [0; 4];
    input.read_exact(&mut size)?;
    let size = u32::from_ne_bytes(size) as usize;
    if size == 0 || size > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Tamanho inválido de mensagem do Chrome.",
        ));
    }
    let mut frame = vec![0; size];
    input.read_exact(&mut frame)?;
    Ok(serde_json::from_slice(&frame)?)
}

fn write_frame(output: &mut impl Write, value: &Value) -> io::Result<()> {
    let mut frame = vec![0; 4];
    serde_json::to_writer(&mut frame, value)?;
    let length = frame.len() - 4;
    if length > 1024 * 1024 {
        return Err(io::Error::other("Resposta maior que o limite da extensão."));
    }
    frame[..4].copy_from_slice(&(length as u32).to_ne_bytes());
    // One write holds the stdout lock across the frame, even if the reader is answering the drawer.
    output.write_all(&frame)?;
    output.flush()
}

struct Bridge<W> {
    output: W,
    replies: Receiver<Reply>,
    sequence: u64,
}

impl<W: Write> Bridge<W> {
    fn send(&mut self, mut request: Value) -> Result<Value, String> {
        self.sequence += 1;
        request["origin"] = json!(GAME);
        let id = self.sequence;
        write_frame(&mut self.output, &json!({"id": id, "request": request}))
            .map_err(|_| "A extensão foi desconectada.".to_owned())?;
        let deadline = Instant::now() + REPLY_TIMEOUT;
        loop {
            let response = self
                .replies
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(
                    |_| "O painel não respondeu. Consulte o estoque antes de reativar a reposição.",
                )?;
            if response.id == id {
                return response.ok.ok_or_else(|| {
                    response
                        .error
                        .unwrap_or_else(|| "A loja não retornou um resultado.".into())
                });
            }
        }
    }
}

fn shop_action(
    bridge: &mut Bridge<impl Write>,
    dir: &Path,
    account: u8,
    resume: &mut Value,
    can_buy: &impl Fn() -> bool,
    mut request: Value,
) -> Result<Value, String> {
    let buy = request["action"] == "buy";
    let phases: &[&str] = match request["action"].as_str() {
        Some("open") => &["locate", "wait"],
        Some("leave") => {
            request["resume"] = resume.clone();
            &["locate", "after_close", "verify"]
        }
        Some("buy") => &["item", "cart", "confirm", "receipt"],
        _ => return Err("Ação da loja desconhecida.".into()),
    };
    for (index, phase) in phases.iter().enumerate() {
        request["desktop"] = json!(phase);
        let mut reply = bridge.send(request.clone())?;
        if let Some(pointer) = reply
            .as_object_mut()
            .and_then(|data| data.remove("pointer"))
        {
            if index + 1 == phases.len() {
                return Err("O painel pediu um clique fora da etapa esperada.".into());
            }
            if request["action"] == "open" {
                *resume = reply
                    .as_object_mut()
                    .and_then(|data| data.remove("resume"))
                    .unwrap_or(Value::Null);
            }
            if buy && !can_buy() {
                return Err(
                    "A reposição foi interrompida por uma alteração na configuração.".into(),
                );
            }
            click_inside_hub(dir, account, pointer)?;
        } else if !phases
            .get(index + 1)
            .is_some_and(|next| reply["advance"].as_str() == Some(*next))
        {
            return Ok(reply);
        }
    }
    Err("A loja não confirmou o resultado da operação.".into())
}

#[derive(Deserialize)]
struct Mart {
    opened: bool,
    return_to: Option<Value>,
    stock: BTreeMap<String, ItemStock>,
}

#[derive(Deserialize)]
struct Purchase {
    stock: u32,
}

fn run_cycle(
    prefs: Preferences,
    refill: bool,
    mut ask: impl FnMut(Value) -> Result<Value, String>,
    can_buy: impl Fn() -> bool,
) -> Result<String, String> {
    let items: Vec<_> = prefs
        .items()
        .filter(|(_, target)| !refill || *target > 0)
        .collect();
    if items.is_empty() {
        return Err("Defina a meta de pelo menos um item.".into());
    }
    let names: Vec<_> = items.iter().map(|(name, _)| *name).collect();
    let mart: Mart = serde_json::from_value(ask(json!({"action": "open", "items": names}))?)
        .map_err(|_| "A leitura do estoque não pôde ser validada.")?;
    let mut results = Vec::new();
    for (name, target) in items {
        let item = mart
            .stock
            .get(name)
            .ok_or_else(|| format!("Estoque de {name} ausente."))?;
        if refill && let Some(plan) = order(target, item).map_err(|e| format!("{name}: {e}"))? {
            if !can_buy() {
                return Err(
                    "A reposição foi interrompida por uma alteração na configuração.".into(),
                );
            }
            let response = ask(json!({"action": "buy", "name": name, "before": item.stock,
                "quantity": plan.quantity, "total": plan.total}))?;
            let received: Purchase = serde_json::from_value(response)
                .map_err(|_| "O estoque após a compra não pôde ser validado.")?;
            if received.stock != target {
                return Err(format!(
                    "Estoque de {name} após a compra está diferente da meta."
                ));
            }
            results.push(format!(
                "{name}: +{} → {}",
                localized(plan.quantity),
                localized(received.stock)
            ));
        } else {
            results.push(format!("{name}: {}", localized(item.stock)));
        }
    }
    if mart.opened
        && let Err(error) = ask(json!({"action": "leave", "return_to": mart.return_to}))
    {
        return Err(format!("{} · {error}", results.join(" · ")));
    }
    Ok(results.join(" · "))
}

fn localized(number: u32) -> String {
    let value = number.to_string();
    let mut result = String::new();
    for (idx, ch) in value.chars().enumerate() {
        if idx != 0 && (value.len() - idx).is_multiple_of(3) {
            result.push('.');
        }
        result.push(ch);
    }
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    Inspect,
    Refill,
    TestPurchase,
}

struct Schedule {
    previous: Control,
    due: Option<Instant>,
    paused: bool,
}

impl Schedule {
    fn new(control: Control, paused: bool) -> Self {
        Self {
            previous: Control {
                enabled: false,
                ..control
            },
            due: None,
            paused,
        }
    }

    fn poll(&mut self, now: Instant, control: Control) -> Option<Job> {
        if !control.enabled {
            self.due = None;
            self.paused = false;
        } else if !self.paused && (!self.previous.enabled || self.previous.prefs != control.prefs) {
            self.due = Some(now + control.prefs.interval());
        }
        let inspect = self.previous.inspect != control.inspect;
        self.previous = control;
        if inspect {
            Some(Job::Inspect)
        } else {
            self.due.filter(|due| *due <= now).map(|_| Job::Refill)
        }
    }

    fn finished(&mut self, now: Instant, job: Job, failed: bool) {
        if job == Job::Refill {
            self.paused = failed;
            self.due = (!failed).then_some(now + self.previous.prefs.interval());
        }
    }

    fn next_time(&self) -> Option<u64> {
        let duration = self.due?.saturating_duration_since(Instant::now());
        Some(
            (SystemTime::now() + duration)
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_secs(),
        )
    }
}

fn serve_bridge(
    dir: &Path,
    account: u8,
    bridge: &mut Bridge<impl Write>,
    identity: &Mutex<Option<AccountIdentity>>,
) -> Result<(), String> {
    let path = status_file(dir, account);
    let previous = load_status(dir, account);
    let control = load_control(dir, account);
    let mut schedule = Schedule::new(
        control,
        control.enabled && (previous.paused || previous.busy),
    );
    let mut status = Status {
        connected: true,
        paused: schedule.paused,
        message: if schedule.paused {
            "Confira o estoque antes de reativar.".into()
        } else {
            "Pronto para consultar".into()
        },
        ..Status::default()
    };
    atomic_write(&path, &status).map_err(|e| e.to_string())?;
    loop {
        let identity_update = identity.lock().map_err(|e| e.to_string())?.take();
        if let Some(next) = identity_update {
            status.character = next.character;
            status.email = next.email;
            status.avatar = next.avatar;
            atomic_write(&path, &status).map_err(|e| e.to_string())?;
        }
        let control = load_control(dir, account);
        let due_before = schedule.due;
        let paused_before = schedule.paused;
        let test = claim_test(dir, account).map_err(|e| e.to_string())?;
        let scheduled = schedule.poll(Instant::now(), control);
        let job = test.map(|_| Job::TestPurchase).or(scheduled);
        if due_before != schedule.due || paused_before != schedule.paused {
            status.next = schedule.next_time();
            status.paused = schedule.paused;
            atomic_write(&path, &status).map_err(|e| e.to_string())?;
        }
        if let Some(job) = job {
            status.busy = true;
            status.quotes.clear();
            status.message = match job {
                Job::Inspect => "Consultando estoque…",
                Job::Refill => "Verificando reposição…",
                Job::TestPurchase => "Testando a compra de uma unidade…",
            }
            .into();
            atomic_write(&path, &status).map_err(|e| e.to_string())?;
            let mut resume = Value::Null;
            let can_buy = || {
                let current = load_control(dir, account);
                match test {
                    Some(test) => test.allowed(current),
                    None => current.enabled && current.prefs == control.prefs,
                }
            };
            let mut prefs = control.prefs;
            if let Some(test) = test {
                prefs.ball_target = 0;
                prefs.potion_target = 0;
                prefs.revive_target = 0;
                test.item.set_target(&mut prefs, test.stock + 1);
            }
            let mut spent = None;
            let answer = run_cycle(
                prefs,
                job != Job::Inspect,
                |request| {
                    let quoted = if let Some(test) = test
                        && request["action"] == "buy"
                    {
                        let total = request["total"]
                            .as_u64()
                            .filter(|&price| price > 0 && price <= test.max_total);
                        if request["name"] != test.item.name()
                            || request["quantity"] != 1
                            || request["before"] != test.stock
                            || total.is_none()
                        {
                            return Err(
                                "O estoque ou preço mudou. A compra de teste foi interrompida."
                                    .into(),
                            );
                        }
                        total
                    } else {
                        None
                    };
                    let quoting = job == Job::Inspect && request["action"] == "open";
                    let result = shop_action(bridge, dir, account, &mut resume, &can_buy, request)?;
                    if quoting && let Some(stock) = result.get("stock") {
                        status.quotes = serde_json::from_value(stock.clone())
                            .map_err(|_| "A cotação do estoque não pôde ser validada.")?;
                    }
                    if quoted.is_some() {
                        spent = quoted;
                    }
                    Ok(result)
                },
                &can_buy,
            );
            schedule.finished(Instant::now(), job, answer.is_err());
            status.busy = false;
            status.paused = schedule.paused;
            status.next = schedule.next_time();
            if answer.is_err() {
                status.quotes.clear();
            }
            status.message = answer.unwrap_or_else(|error| error);
            if let Some(total) = spent {
                status.message.push_str(&format!(" · ₽{total}"));
            }
            atomic_write(&path, &status).map_err(|e| e.to_string())?;
        }
        if let Err(RecvTimeoutError::Disconnected) =
            bridge.replies.recv_timeout(Duration::from_millis(400))
        {
            status.connected = false;
            status.next = None;
            status.character = None;
            status.email = None;
            status.avatar = None;
            if !status.paused {
                status.message = "Extensão desconectada".into();
            }
            return atomic_write(&path, &status).map_err(|e| e.to_string());
        }
    }
}

pub fn native_main(origin: &str) -> Result<(), String> {
    if origin != EXTENSION_ORIGIN {
        return Err("Origem da extensão inesperada.".into());
    }
    let account = env::var("POKEAFK_HUB_ACCOUNT")
        .ok()
        .and_then(|id| id.parse::<u8>().ok())
        .filter(|id| (1..=4).contains(id))
        .ok_or("Este Chrome não está aberto pelo Hub.")?;
    let dir = env::var_os("POKEAFK_HUB_AUTOMATION_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute() && dir.is_dir())
        .ok_or("Pasta da automação indisponível.")?;
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(format!("conta-{account}.lock")))
        .map_err(|e| e.to_string())?;
    lock.try_lock()
        .map_err(|_| "A extensão desta conta já está conectada.")?;
    let (send, replies) = mpsc::channel();
    let identity = Arc::new(Mutex::new(None));
    let reader_identity = Arc::clone(&identity);
    let reader_dir = dir.clone();
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(frame) = read_frame(&mut input) {
            if frame["type"] == CONTROL_TYPE {
                let Some(id) = frame["id"].as_str().filter(|id| {
                    id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
                }) else {
                    continue;
                };
                let answer = if frame.as_object().is_some_and(|fields| fields.len() == 3) {
                    serde_json::from_value(frame["request"].clone())
                        .map_err(|_| "Pedido da gaveta inválido.".to_owned())
                        .and_then(|request| drawer_request(&reader_dir, account, request))
                } else {
                    Err("Pedido da gaveta inválido.".into())
                };
                let response = match answer {
                    Ok(value) => json!({"type": CONTROL_TYPE, "id": id, "ok": value}),
                    Err(error) => json!({"type": CONTROL_TYPE, "id": id, "error": error}),
                };
                if write_frame(&mut io::stdout(), &response).is_err() {
                    break;
                }
                continue;
            }
            if frame["type"] == IDENTITY_TYPE {
                if let Some(update) = AccountIdentity::from_frame(frame)
                    && let Ok(mut current) = reader_identity.lock()
                {
                    *current = Some(update);
                }
                continue;
            }
            let Ok(reply) = serde_json::from_value(frame) else {
                break;
            };
            if send.send(reply).is_err() {
                break;
            }
        }
    });
    serve_bridge(
        &dir,
        account,
        &mut Bridge {
            output: io::stdout(),
            replies,
            sequence: 0,
        },
        &identity,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawer_updates_only_the_selected_field_with_a_valid_value() {
        let mut control = Control::default();
        assert!(DrawerField::Hours.set(&mut control, json!(0)).is_err());
        assert!(DrawerField::Enabled.set(&mut control, json!(1)).is_err());
        assert!(
            DrawerField::PotionKind
                .set(&mut control, json!(POTIONS.len()))
                .is_err()
        );
        assert_eq!(control, Control::default());
        DrawerField::BallTarget
            .set(&mut control, json!(100_000))
            .unwrap();
        assert_eq!(control.prefs.ball_target, 100_000);
        assert_eq!(control.prefs.potion_target, 0);
        assert!(!control.enabled);
        assert!(
            serde_json::from_value::<DrawerRequest>(json!({
                "action": "inspect", "account": 2
            }))
            .is_err()
        );
    }

    #[test]
    fn identity_accepts_optional_portrait_only_for_a_named_character() {
        let frame = |character, avatar| {
            json!({
                "type": IDENTITY_TYPE,
                "character": character,
                "email": null,
                "avatar": avatar,
            })
        };
        let portrait = "iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAYAAABzenr0";
        assert!(AccountIdentity::from_frame(frame(Some("Treinador"), Some(portrait))).is_some());
        assert!(AccountIdentity::from_frame(frame(None, None)).is_some());
        assert!(AccountIdentity::from_frame(frame(None, Some(portrait))).is_none());
        assert!(AccountIdentity::from_frame(frame(Some("Treinador"), Some("img.png"))).is_none());
        assert!(
            AccountIdentity::from_frame(json!({
                "type": IDENTITY_TYPE, "character": "Treinador", "email": null
            }))
            .is_some()
        );
    }

    #[test]
    fn test_purchase_requires_the_same_poke_ball_target_and_auto_off() {
        let expires = UNIX_EPOCH.elapsed().unwrap().as_secs() + 90;
        let test = TestPurchase {
            item: TestItem::Ball,
            stock: 12,
            max_total: 5,
            expires,
        };
        let mut control = Control::default();
        control.prefs.ball_target = 13;
        assert!(test.allowed(control));
        control.prefs.ball_kind = 3;
        assert!(!test.allowed(control));
        control.prefs.ball_kind = 0;
        control.enabled = true;
        assert!(!test.allowed(control));
        control.enabled = false;
        assert!(!TestPurchase { expires: 0, ..test }.allowed(control));
    }

    #[test]
    fn potion_test_keeps_the_ball_target() {
        let mut control = Control::default();
        control.prefs.ball_target = 1;
        let test = TestPurchase {
            item: TestItem::Potion,
            stock: 12,
            max_total: 100,
            expires: UNIX_EPOCH.elapsed().unwrap().as_secs() + 30,
        };
        assert!(!test.allowed(control));
        test.item.set_target(&mut control.prefs, 13);
        assert!(test.allowed(control));
        assert_eq!(control.prefs.ball_target, 1);
        assert_eq!(test.item.name(), "Poção");
    }

    #[test]
    fn reviver_test_requires_a_one_unit_target_and_auto_off() {
        let mut control = Control::default();
        control.prefs.ball_target = 50;
        control.prefs.potion_target = 100;
        let test = TestPurchase {
            item: TestItem::Reviver,
            stock: 200,
            max_total: 2500,
            expires: UNIX_EPOCH.elapsed().unwrap().as_secs() + 30,
        };
        assert!(!test.allowed(control));
        test.item.set_target(&mut control.prefs, 201);
        assert!(test.allowed(control));
        assert_eq!(control.prefs.ball_target, 50);
        assert_eq!(control.prefs.potion_target, 100);
        control.enabled = true;
        assert!(!test.allowed(control));
    }

    #[test]
    fn checks_only_after_the_interval_and_pauses_on_failure() {
        let now = Instant::now();
        let mut control = Control::default();
        let mut schedule = Schedule::new(control, false);
        assert_eq!(schedule.poll(now, control), None);
        control.enabled = true;
        assert_eq!(schedule.poll(now, control), None);
        let due = now + control.prefs.interval();
        assert_eq!(schedule.poll(due - Duration::from_secs(1), control), None);
        assert_eq!(schedule.poll(due, control), Some(Job::Refill));
        schedule.finished(due, Job::Refill, true);
        assert_eq!(schedule.poll(due + control.prefs.interval(), control), None);
        control.inspect += 1;
        assert_eq!(
            schedule.poll(due + control.prefs.interval(), control),
            Some(Job::Inspect)
        );
    }

    #[test]
    fn scheduled_refill_replenishes_both_items_once_at_the_due_time() {
        let now = Instant::now();
        let mut control = Control::default();
        let mut schedule = Schedule::new(control, false);
        control.enabled = true;
        control.prefs.ball_target = 2;
        control.prefs.potion_target = 613;

        assert_eq!(schedule.poll(now, control), None);
        let due = now + control.prefs.interval();
        assert_eq!(schedule.poll(due - Duration::from_secs(1), control), None);
        assert_eq!(schedule.poll(due, control), Some(Job::Refill));

        let mut purchases = Vec::new();
        let result = run_cycle(
            control.prefs,
            true,
            |request| match request["action"].as_str().unwrap() {
                "open" => {
                    assert_eq!(request["items"], json!(["Poké Ball", "Poção"]));
                    Ok(json!({"opened": false, "stock": {
                        "Poké Ball": {"stock": 1, "price": 5, "available": true},
                        "Poção": {"stock": 612, "price": 30, "available": true}
                    }}))
                }
                "buy" => {
                    assert_eq!(request["quantity"], 1);
                    let (total, stock) = match request["name"].as_str().unwrap() {
                        "Poké Ball" => (5, 2),
                        "Poção" => (30, 613),
                        name => panic!("Compra inesperada: {name}"),
                    };
                    assert_eq!(request["total"], total);
                    purchases.push(request["name"].clone());
                    Ok(json!({"stock": stock}))
                }
                action => panic!("Ação inesperada: {action}"),
            },
            || true,
        )
        .unwrap();
        assert_eq!(purchases, [json!("Poké Ball"), json!("Poção")]);
        assert_eq!(result, "Poké Ball: +1 → 2 · Poção: +1 → 613");
        schedule.finished(due, Job::Refill, false);
        assert_eq!(schedule.poll(due + Duration::from_secs(1), control), None);
    }

    #[test]
    fn scheduled_refill_accepts_reviver_as_the_only_target() {
        let mut control = Control::default();
        assert!(DrawerField::ReviveTarget.set(&mut control, json!(100_001)).is_err());
        DrawerField::ReviveTarget.set(&mut control, json!(201)).unwrap();
        let result = run_cycle(
            control.prefs,
            true,
            |request| match request["action"].as_str().unwrap() {
                "open" => {
                    assert_eq!(request["items"], json!(["Reviver"]));
                    Ok(json!({"opened": false, "stock": {
                        "Reviver": {"stock": 200, "price": 2500, "available": true}
                    }}))
                }
                "buy" => {
                    assert_eq!(request, json!({"action": "buy", "name": "Reviver",
                        "before": 200, "quantity": 1, "total": 2500}));
                    Ok(json!({"stock": 201}))
                }
                action => panic!("Ação inesperada: {action}"),
            },
            || true,
        );
        assert_eq!(result.as_deref(), Ok("Reviver: +1 → 201"));
    }

    #[test]
    fn replenishes_only_the_deficit_and_never_buys_when_checking() {
        let mut prefs = Preferences {
            ball_target: 4000,
            potion_target: 500,
            ..Preferences::default()
        };
        let stocks = || {
            json!({"opened": true, "return_to": null, "stock": {
                "Poké Ball": {"stock": 3200, "price": 60, "available": true},
                "Poção": {"stock": 620, "price": 100, "available": true}
            }})
        };
        for refill in [true, false] {
            let mut purchases = 0;
            let result = run_cycle(
                prefs,
                refill,
                |request| match request["action"].as_str().unwrap() {
                    "open" => Ok(stocks()),
                    "buy" => {
                        purchases += 1;
                        assert!(refill);
                        assert_eq!(request["quantity"], 800);
                        assert_eq!(request["total"], 48_000);
                        assert_eq!(request["name"], "Poké Ball");
                        Ok(json!({"stock": 4000}))
                    }
                    "leave" => Ok(json!({})),
                    _ => unreachable!(),
                },
                || true,
            )
            .unwrap();
            assert_eq!(purchases, u32::from(refill));
            assert!(result.contains("Poção: 620"));
        }
        prefs.ball_target = 3200;
        run_cycle(
            prefs,
            true,
            |request| {
                assert_ne!(request["action"], "buy");
                Ok(stocks())
            },
            || true,
        )
        .unwrap();
    }
}
