use crate::chrome_dashboard::{self, OrderEntry, PokemonSale, Telemetry};
use crate::restock::{BALLS, ItemStock, POTIONS, Preferences, REVIVER, order};
use crate::{APP_ID, HostWindow, Node, Runtime, chrome_update};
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
const SUMMARY_TYPE: &str = "pokeafk.hub.account.summary";
const CONTROL_TYPE: &str = "pokeafk.hub.control";
const MAX_FRAME: usize = 256 * 1024;
const REPLY_TIMEOUT: Duration = Duration::from_secs(35);

#[cfg(feature = "dev-logs")]
fn activity(dir: &Path, account: u8, level: &str, event: &str, message: &str) {
    if let Err(error) = crate::chrome_activity::record(dir, Some(account), level, event, message) {
        eprintln!("Conta {account}: não foi possível gravar o log: {error}");
    }
}

#[cfg(not(feature = "dev-logs"))]
fn activity(_: &Path, _: u8, _: &str, _: &str, _: &str) {}

fn save_order(dir: &Path, account: u8, entry: OrderEntry) {
    if let Err(error) = chrome_dashboard::record(dir, account, entry) {
        activity(
            dir,
            account,
            "erro",
            "Resumo",
            &format!("Falha ao guardar a operação: {error}"),
        );
    }
}

fn save_sale(dir: &Path, account: u8, phase: &str, result: &Value) {
    let (kind, rows) = match phase {
        "protect" => ("favorito", "favorites"),
        "pokemon_result" if result["pokemon"].is_array() => ("venda", "pokemon"),
        "pokemon_result" => ("venda", "tier_one"),
        "loot_result" => ("venda", ""),
        _ => return,
    };
    let mut orders = Vec::new();
    if kind == "venda"
        && let Some(quantity) = result["quantity"]
            .as_u64()
            .and_then(|count| u32::try_from(count).ok())
            .filter(|count| *count > 0)
    {
        orders.push(OrderEntry {
            ts: 0,
            kind: kind.into(),
            name: if phase == "loot_result" {
                "Loot"
            } else {
                "Pokémon"
            }
            .into(),
            quantity,
            amount: result["amount"].as_u64(),
            iv: None,
            minimum_iv: None,
            pokemon: None,
        });
    }
    let bounded_text = |value: &Value, max| {
        value
            .as_str()
            .filter(|text| {
                !text.is_empty() && text.len() <= max && !text.chars().any(char::is_control)
            })
            .map(str::to_owned)
    };
    if let Some(entries) = result.get(rows).and_then(Value::as_array) {
        for entry in entries {
            let Some(name) = bounded_text(&entry["name"], 96) else {
                continue;
            };
            let Some(iv) = entry["iv"].as_u64().filter(|iv| *iv <= 100) else {
                continue;
            };
            let pokemon = if rows == "pokemon" {
                let Some(tier) = entry["tier"].as_u64().filter(|tier| (1..=5).contains(tier))
                else {
                    continue;
                };
                let Some(shiny) = entry["shiny"].as_bool() else {
                    continue;
                };
                Some(PokemonSale {
                    tier: tier as u8,
                    shiny,
                    nature: bounded_text(&entry["nature"], 64),
                    sprite: entry["sprite"]
                        .as_str()
                        .filter(|path| chrome_dashboard::sprite_path(path))
                        .map(str::to_owned),
                    price: entry["price"].as_u64(),
                })
            } else {
                None
            };
            orders.push(OrderEntry {
                ts: 0,
                kind: kind.into(),
                name,
                quantity: 1,
                amount: None,
                iv: Some(iv as u8),
                minimum_iv: entry["minimum_iv"]
                    .as_u64()
                    .filter(|iv| *iv <= 100)
                    .map(|iv| iv as u8),
                pokemon,
            });
        }
    }
    if let Err(error) = chrome_dashboard::record_orders(dir, account, orders) {
        activity(
            dir,
            account,
            "erro",
            "Resumo",
            &format!("Falha ao guardar a venda: {error}"),
        );
    }
    if let Ok(counts) = serde_json::from_value::<[u64; 2]>(result["in_pc"].clone())
        && let Err(error) = chrome_dashboard::record_collection(dir, account, counts)
    {
        activity(
            dir,
            account,
            "erro",
            "Resumo",
            &format!("Falha ao guardar a coleção: {error}"),
        );
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Control {
    pub prefs: Preferences,
    pub enabled: bool,
    drawer_left: bool,
    pub inspect: u64,
    sales: Sales,
    #[serde(skip_serializing_if = "Option::is_none")]
    sales_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sales_hours: Option<u32>,
    sale_preview: u64,
    vote: u64,
}

impl Control {
    fn sales_enabled(self) -> bool {
        self.sales_enabled.unwrap_or(self.sales.active())
    }

    pub(crate) fn runs_sales(self) -> bool {
        self.sales_enabled() && self.sales.active()
    }

    fn sales_hours(self) -> u32 {
        self.sales_hours.unwrap_or(self.prefs.hours).clamp(1, 168)
    }

    fn sales_interval(self) -> Duration {
        Duration::from_secs(u64::from(self.sales_hours()) * 3600)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sales {
    pokemon: bool,
    loot: bool,
    shiny: bool,
    minimum_iv: [Option<u8>; 5],
}

impl Default for Sales {
    fn default() -> Self {
        Self {
            pokemon: false,
            loot: false,
            shiny: true,
            minimum_iv: [None; 5],
        }
    }
}

impl Sales {
    fn active(self) -> bool {
        self.pokemon || self.loot
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    pub connected: bool,
    pub busy: bool,
    pub paused: bool,
    pub failed: bool,
    pub message: String,
    pub next: Option<u64>,
    pub purchase_next: Option<u64>,
    pub sale_next: Option<u64>,
    pub character: Option<String>,
    pub email: Option<String>,
    pub level: Option<u32>,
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
            failed: false,
            message: "Extensão desconectada".into(),
            next: None,
            purchase_next: None,
            sale_next: None,
            character: None,
            email: None,
            level: None,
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
    let _admission = chrome_update::admit(dir).map_err(|e| e.to_string())?;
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
    control.sales.minimum_iv[2..].fill(None);
    control.sales_enabled = Some(control.sales_enabled());
    control.sales_hours = Some(control.sales_hours());
    control
}

pub fn save_control(dir: &Path, account: u8, control: Control) -> io::Result<()> {
    atomic_write(&control_file(dir, account), &control)
}

pub fn load_status(dir: &Path, account: u8) -> Status {
    read(&status_file(dir, account))
}

#[cfg(feature = "toolbar")]
pub(crate) fn open_topidle(dir: &Path, account: u8) -> io::Result<()> {
    let _admission = chrome_update::admit(dir)?;
    let status = load_status(dir, account);
    if !status.connected || status.character.is_none() || status.busy {
        return Err(io::Error::other(
            "A conta precisa estar no jogo e disponível para votar.",
        ));
    }
    let _lock = lock_control(dir, account)?;
    let mut control = load_control(dir, account);
    control.vote = control.vote.saturating_add(1);
    save_control(dir, account, control)
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum DrawerRequest {
    State {},
    Set { field: DrawerField, value: Value },
    Inspect {},
    Sales { settings: Sales },
    SalePreview {},
    Asset { name: DrawerAsset },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DrawerField {
    Hours,
    SalesHours,
    BallKind,
    BallTarget,
    PotionKind,
    PotionTarget,
    ReviveTarget,
    Enabled,
    SalesEnabled,
    DrawerLeft,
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
            Self::SalesHours => control.sales_hours = Some(number(1, 168)?),
            Self::BallKind => control.prefs.ball_kind = number(0, BALLS.len() as u64 - 1)?,
            Self::BallTarget => control.prefs.ball_target = number(0, 100_000)?,
            Self::PotionKind => control.prefs.potion_kind = number(0, POTIONS.len() as u64 - 1)?,
            Self::PotionTarget => control.prefs.potion_target = number(0, 100_000)?,
            Self::ReviveTarget => control.prefs.revive_target = number(0, 100_000)?,
            Self::Enabled => {
                control.enabled = value.as_bool().ok_or("Estado de Auto inválido.")?;
            }
            Self::SalesEnabled => {
                control.sales_enabled = Some(value.as_bool().ok_or("Estado de Auto inválido.")?);
            }
            Self::DrawerLeft => {
                control.drawer_left = value.as_bool().ok_or("Lado da gaveta inválido.")?;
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
                    ("shiny.png", "shiny"),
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
    let _admission = match request {
        DrawerRequest::State {} | DrawerRequest::Asset { .. } => None,
        _ => Some(chrome_update::admit(dir).map_err(|e| e.to_string())?),
    };
    match request {
        DrawerRequest::State {} => {}
        DrawerRequest::Set { field, value } => {
            let _lock = lock_control(dir, account).map_err(|error| error.to_string())?;
            let mut control = load_control(dir, account);
            let previous = control;
            field.set(&mut control, value)?;
            save_control(dir, account, control).map_err(|error| error.to_string())?;
            if previous != control {
                let message = if matches!(field, DrawerField::DrawerLeft) {
                    format!(
                        "Gaveta movida para a {}.",
                        if control.drawer_left {
                            "esquerda"
                        } else {
                            "direita"
                        }
                    )
                } else {
                    let switch = |enabled| if enabled { "ligado" } else { "desligado" };
                    let goals = control
                        .prefs
                        .items()
                        .map(|(name, quantity)| format!("{name} até {}", localized(quantity)))
                        .collect::<Vec<_>>()
                        .join(" · ");
                    format!(
                        "Auto de Compras {} ({} h) · {goals} · Auto de Vendas {} ({} h)",
                        switch(control.enabled),
                        control.prefs.hours,
                        switch(control.runs_sales()),
                        control.sales_hours()
                    )
                };
                activity(dir, account, "info", "Configuração", &message);
            }
        }
        DrawerRequest::Inspect {} => {
            let _lock = lock_control(dir, account).map_err(|error| error.to_string())?;
            let mut control = load_control(dir, account);
            control.inspect = control.inspect.saturating_add(1);
            save_control(dir, account, control).map_err(|error| error.to_string())?;
        }
        DrawerRequest::Sales { settings } => {
            if settings
                .minimum_iv
                .iter()
                .flatten()
                .any(|&value| value > 100)
            {
                return Err("O IV mínimo deve estar entre 0 e 100.".into());
            }
            if settings.minimum_iv[2..].iter().any(Option::is_some) {
                return Err("Escolha um IV mínimo para T1 ou T2.".into());
            }
            let _lock = lock_control(dir, account).map_err(|error| error.to_string())?;
            let mut control = load_control(dir, account);
            if control.sales != settings {
                control.sales = settings;
                save_control(dir, account, control).map_err(|error| error.to_string())?;
                activity(
                    dir,
                    account,
                    "info",
                    "Configuração",
                    "Regras de proteção e vendas atualizadas.",
                );
            }
        }
        DrawerRequest::SalePreview {} => {
            let _lock = lock_control(dir, account).map_err(|error| error.to_string())?;
            let mut control = load_control(dir, account);
            control.sale_preview = control.sale_preview.saturating_add(1);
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
        "account": account, "prefs": control.prefs, "enabled": control.enabled, "sales": control.sales,
        "sales_enabled": control.sales_enabled(),
        "sales_hours": control.sales_hours(),
        "drawer_left": control.drawer_left,
        "connected": status.connected, "busy": status.busy, "paused": status.paused, "failed": status.failed,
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
        control.sales_enabled = Some(false);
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
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("ponteiro.lock"))
        .map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    let access = chrome_dashboard::overlay_access(dir).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(3);
    while access.try_lock().is_err() {
        if Instant::now() >= deadline {
            #[cfg(feature = "dev-logs")]
            return Err("O Resumo ou o Log está cobrindo os controles do jogo.".into());
            #[cfg(not(feature = "dev-logs"))]
            return Err("O Resumo está cobrindo os controles do jogo.".into());
        }
        thread::sleep(Duration::from_millis(40));
    }
    let desktop: Desktop =
        serde_json::from_slice(&fs::read(dir.join("desktop.json")).map_err(|e| e.to_string())?)
            .map_err(|_| "A sessão gráfica do Hub não está disponível.")?;
    let point: Pointer =
        serde_json::from_value(point).map_err(|_| "O painel retornou uma posição inválida.")?;
    if !(0.0..point.width).contains(&point.x) || !(0.0..point.height).contains(&point.y) {
        return Err("O controle está fora do painel da conta.".into());
    }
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

pub fn register_hosts(
    executable: &Path,
    legacy: Option<&Path>,
    profiles: &Path,
) -> Result<(), String> {
    for account in 1..=4 {
        let profile = profiles.join(format!("conta-{account}"));
        register_host(executable, legacy, profiles, &profile, account)?;
    }
    Ok(())
}

fn register_host(
    executable: &Path,
    legacy: Option<&Path>,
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
    let automation = crate::shell_arg(&profiles.with_file_name("automacao"))?;
    let script_for = |executable: &Path| -> Result<String, String> {
        let executable = crate::shell_arg(executable)?;
        Ok(format!(
            "#!/bin/sh\nPOKEAFK_HUB_ACCOUNT={account} POKEAFK_HUB_AUTOMATION_DIR={automation} exec {executable} \"$@\"\n"
        ))
    };
    let script = script_for(executable)?;
    let manifest = json!({
        "name": HOST,
        "description": "Reposição por conta no PokéAFK Hub",
        "type": "stdio",
        "path": bootstrap,
        "allowed_origins": [EXTENSION_ORIGIN]
    });
    let new_manifest = match fs::read(&path) {
        Ok(data) if serde_json::from_slice::<Value>(&data).ok().as_ref() == Some(&manifest) => {
            false
        }
        Ok(_) => {
            return Err(format!(
                "O Chrome já tem outro registro em {}.",
                path.display()
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => true,
        Err(e) => return Err(e.to_string()),
    };
    let target = match fs::read_to_string(&bootstrap) {
        Ok(existing) if existing == script => None,
        Ok(existing)
            if legacy.is_some_and(|path| script_for(path).is_ok_and(|old| old == existing)) =>
        {
            Some(dir.join(format!(".pokeafk-hub-{}", std::process::id())))
        }
        Ok(_) => {
            return Err(format!(
                "O Chrome já tem um inicializador diferente em {}.",
                bootstrap.display()
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Some(bootstrap.clone()),
        Err(e) => return Err(e.to_string()),
    };
    if let Some(target) = target {
        let result = (|| -> io::Result<()> {
            let mut file = fs::File::options()
                .write(true)
                .create_new(true)
                .mode(0o700)
                .open(&target)?;
            file.write_all(script.as_bytes())?;
            if target != bootstrap {
                fs::rename(&target, &bootstrap)?;
            }
            Ok(())
        })();
        result.map_err(|e| e.to_string())?;
    }
    if new_manifest {
        atomic_write(&path, &manifest).map_err(|e| e.to_string())?;
    }
    Ok(())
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
    level: Option<u32>,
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
        if !fields.contains_key("character")
            || !fields.contains_key("email")
            || fields.get("type").and_then(Value::as_str) != Some(IDENTITY_TYPE)
            || fields.keys().any(|key| {
                !matches!(
                    key.as_str(),
                    "type" | "character" | "email" | "avatar" | "level"
                )
            })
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
                .level
                .is_none_or(|level| identity.character.is_some() && level > 0)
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
        let timeout = if request["action"] == "sale" {
            Duration::from_secs(90)
        } else {
            REPLY_TIMEOUT
        };
        let deadline = Instant::now() + timeout;
        loop {
            let response = self
                .replies
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(
                    |_| "O painel não respondeu. Confira o resultado no jogo antes de repetir.",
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
    if request["action"] == "open" {
        return open_shop(
            request,
            resume,
            |request| bridge.send(request),
            |pointer| click_inside_hub(dir, account, pointer),
        );
    }
    if request["action"] == "leave" {
        request["desktop"] = json!("locate");
        request["resume"] = resume.clone();
        leave_shop(
            request,
            |request| bridge.send(request),
            |pointer| click_inside_hub(dir, account, pointer),
        )?;
        return Ok(json!({}));
    }
    if request["action"] != "buy" {
        return Err("Ação da loja desconhecida.".into());
    }
    let phases = ["item", "cart", "confirm", "receipt"];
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
            if !can_buy() {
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

fn open_shop(
    mut request: Value,
    resume: &mut Value,
    mut send: impl FnMut(Value) -> Result<Value, String>,
    mut click: impl FnMut(Value) -> Result<(), String>,
) -> Result<Value, String> {
    *resume = Value::Null;
    request["desktop"] = json!("locate");
    let located = send(request.clone())?;
    let opened = if let Some(pointer) = located.get("pointer") {
        click(pointer.clone())?;
        *resume = located["resume"].clone();
        true
    } else if located["opened"] == false {
        false
    } else {
        return Err("O painel não localizou o Poké Mart.".into());
    };
    request["desktop"] = json!("wait");
    let observed = send(request.clone())?;
    let return_to = if opened {
        observed["return_to"].clone()
    } else {
        Value::Null
    };
    if request["items"].as_array().is_some_and(Vec::is_empty) {
        return Ok(json!({"opened": opened, "return_to": return_to, "stock": {}}));
    }
    let stock = (|| {
        request["desktop"] = json!("buy_tab");
        let tab = send(request.clone())?;
        if let Some(pointer) = tab.get("pointer") {
            click(pointer.clone())?;
        } else if tab["selected"] != true {
            return Err("O painel não localizou a aba Comprar.".into());
        }
        request["desktop"] = json!("stock");
        let mut response = send(request)?;
        let fields = response
            .as_object_mut()
            .ok_or("A leitura do estoque não pôde ser validada.")?;
        fields.insert("opened".into(), json!(opened));
        fields.insert("return_to".into(), return_to.clone());
        serde_json::from_value::<Mart>(response.clone())
            .map_err(|_| "A leitura do estoque não pôde ser validada.")?;
        Ok(response)
    })();
    match stock {
        Err(error) if opened => {
            let close = json!({
                "action": "leave", "desktop": "locate", "return_to": return_to, "resume": resume,
            });
            match leave_shop(close, send, click) {
                Ok(()) => Err(error),
                Err(restore) => Err(format!("{error} · Falha ao voltar ao jogo: {restore}")),
            }
        }
        result => result,
    }
}

fn leave_shop(
    mut request: Value,
    mut send: impl FnMut(Value) -> Result<Value, String>,
    mut click: impl FnMut(Value) -> Result<(), String>,
) -> Result<(), String> {
    let close = send(request.clone())?;
    if let Some(pointer) = close.get("pointer") {
        click(pointer.clone())?;
    } else if close["advance"] != "after_close" {
        return Err("O painel não localizou o botão de fechar.".into());
    }
    request["desktop"] = json!("after_close");
    let back = send(request.clone())?;
    if let Some(pointer) = back.get("pointer") {
        click(pointer.clone())?;
        request["desktop"] = json!("verify");
        send(request)?;
    } else if !request["resume"].is_null() {
        return Err("O painel não localizou o botão de retorno à atividade.".into());
    }
    Ok(())
}

#[derive(Deserialize)]
struct Mart {
    opened: bool,
    return_to: Option<Value>,
    stock: BTreeMap<String, ItemStock>,
    balance: Option<u64>,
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
    mut record_purchase: impl FnMut(OrderEntry),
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
    let mut plans = Vec::with_capacity(items.len());
    let mut total_requested = 0;
    for (name, target) in items {
        let item = mart
            .stock
            .get(name)
            .ok_or_else(|| format!("Estoque de {name} ausente."))?;
        let plan = if refill {
            order(target, item).map_err(|e| format!("{name}: {e}"))?
        } else {
            None
        };
        let quantity = plan.map_or(0, |plan| {
            total_requested += plan.total;
            plan.quantity
        });
        plans.push((name, target, item, quantity));
    }
    let balance = if total_requested > 0 {
        mart.balance
            .ok_or("O Poké Mart não mostrou o saldo disponível.")?
    } else {
        0
    };
    let partial = balance < total_requested;
    if partial {
        let mut remaining = balance;
        // Give every item the same fraction of its deficit before spending the remainder.
        for (_, _, item, quantity) in &mut plans {
            *quantity =
                (u128::from(*quantity) * u128::from(balance) / u128::from(total_requested)) as u32;
            remaining -= u64::from(*quantity) * u64::from(item.price);
        }
        for (_, target, item, quantity) in &mut plans {
            let deficit = target.saturating_sub(item.stock + *quantity);
            if deficit > 0 {
                let extra = u64::from(deficit).min(remaining / u64::from(item.price));
                *quantity += extra as u32;
                remaining -= extra * u64::from(item.price);
            }
        }
    }
    let mut results = Vec::new();
    if partial {
        results.push(format!(
            "Saldo insuficiente · ₽{balance} disponíveis para ₽{total_requested} em metas"
        ));
    } else if !refill && let Some(balance) = mart.balance {
        results.push(format!("Saldo: ₽{balance}"));
    }
    for (name, target, item, quantity) in plans {
        if quantity > 0 {
            let failure = |error| {
                let detail = format!("{name}: {error}");
                if results.is_empty() {
                    detail
                } else {
                    format!("{} · {detail}", results.join(" · "))
                }
            };
            if !can_buy() {
                return Err(failure(
                    "A reposição foi interrompida por uma alteração na configuração.".into(),
                ));
            }
            let total = u64::from(item.price) * u64::from(quantity);
            let response = ask(json!({"action": "buy", "name": name, "before": item.stock,
                "quantity": quantity, "total": total}))
            .map_err(failure)?;
            let received: Purchase = serde_json::from_value(response)
                .map_err(|_| failure("O estoque após a compra não pôde ser validado.".into()))?;
            if received.stock != item.stock + quantity {
                return Err(failure(
                    "O estoque após a compra não corresponde ao recibo.".into(),
                ));
            }
            record_purchase(OrderEntry {
                ts: 0,
                kind: "compra".into(),
                name: name.into(),
                quantity,
                amount: Some(total),
                iv: None,
                minimum_iv: None,
                pokemon: None,
            });
            results.push(format!(
                "{name}: +{} → {} (meta {}, ₽{total})",
                localized(quantity),
                localized(received.stock),
                localized(target),
            ));
        } else if partial && item.stock < target {
            results.push(format!(
                "{name}: {} (meta {}, sem saldo)",
                localized(item.stock),
                localized(target)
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

fn run_sales(
    sales: Sales,
    preview: bool,
    mut ask: impl FnMut(Value) -> Result<Value, String>,
) -> Result<String, String> {
    let keep_mart_open = if preview {
        ask(json!({"action":"sale", "phase":"preview_close_mart"}))?["opened"]
            .as_bool()
            .ok_or("Não foi possível verificar se o Poké Mart estava aberto.")?
    } else {
        false
    };
    let pokemon = preview || sales.pokemon;
    let protection = if pokemon {
        let phase = if keep_mart_open {
            "preview_pc_locate"
        } else {
            "pc_locate"
        };
        ask(json!({"action":"sale", "phase":phase}))?;
        let result = ask(json!({"action":"sale", "phase":"protect", "settings":sales}))?;
        ask(json!({"action":"sale", "phase":"pc_closed"}))?;
        result["message"]
            .as_str()
            .ok_or("A proteção não foi confirmada.")?
            .to_owned()
    } else {
        String::new()
    };
    let mart = ask(json!({"action":"open", "items":[]}))?;
    ask(json!({"action":"sale", "phase":"sell_tab"}))?;
    let mut messages = Vec::new();
    if pokemon {
        ask(json!({"action":"sale", "phase":"pokemon_tab"}))?;
        let phase = if preview {
            "pokemon_preview"
        } else {
            "pokemon_prepare"
        };
        let selected = ask(json!({"action":"sale", "phase":phase}))?;
        let count = selected["count"]
            .as_u64()
            .ok_or("A seleção de Pokémon não foi confirmada.")?;
        messages.push(protection);
        if count > 0 {
            ask(json!({"action":"sale", "phase":"pokemon_checked"}))?;
        }
        if preview || count == 0 {
            if count > 0 {
                ask(json!({"action":"sale", "phase":"pokemon_preview_done"}))?;
            }
            messages.push(format!("{count} Pokémon elegíveis"));
        } else {
            ask(json!({"action":"sale", "phase":"pokemon_confirm"}))?;
            let mut result = ask(json!({"action":"sale", "phase":"pokemon_result"}))?;
            if result["special"] == true {
                ask(json!({"action":"sale", "phase":"pokemon_special"}))?;
                result = ask(json!({"action":"sale", "phase":"pokemon_result"}))?;
            }
            messages.push(
                result["message"]
                    .as_str()
                    .ok_or("Faltou conferir a venda de Pokémon.")?
                    .to_owned(),
            );
        }
    }
    if !preview && sales.loot {
        ask(json!({"action":"sale", "phase":"loot_tab"}))?;
        let offer = ask(json!({"action":"sale", "phase":"loot_prepare"}))?;
        let count = offer["count"]
            .as_u64()
            .ok_or("A cotação do loot não foi confirmada.")?;
        let message = if count == 0 {
            "Sem loot para vender".to_owned()
        } else {
            ask(json!({"action":"sale", "phase":"loot_confirm"}))?;
            let result = ask(json!({"action":"sale", "phase":"loot_result"}))?;
            result["message"]
                .as_str()
                .ok_or("Faltou conferir a venda de loot.")?
                .to_owned()
        };
        messages.push(message);
    }
    if mart["opened"] == true && !keep_mart_open {
        ask(json!({"action":"leave", "return_to":mart["return_to"]}))?;
    }
    Ok(messages.join(" · "))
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
    Sale,
    SaleAndRefill,
    TestPurchase,
    SalePreview,
    Vote,
}

impl Job {
    fn name(self) -> &'static str {
        match self {
            Self::Inspect => "Checar compras",
            Self::Refill => "Reabastecimento",
            Self::Sale => "Vendas",
            Self::SaleAndRefill => "Vendas e reabastecimento",
            Self::TestPurchase => "Compra de teste",
            Self::SalePreview => "Checar vendas",
            Self::Vote => "TopIdle",
        }
    }
}

enum CycleStage {
    Sales,
    Purchase,
}

fn run_job(
    job: Job,
    mut run: impl FnMut(CycleStage) -> Result<String, String>,
) -> Result<String, String> {
    let mut messages = Vec::new();
    if matches!(job, Job::SalePreview | Job::Sale | Job::SaleAndRefill) {
        messages.push(run(CycleStage::Sales)?);
    }
    if matches!(
        job,
        Job::Inspect | Job::TestPurchase | Job::Refill | Job::SaleAndRefill
    ) {
        match run(CycleStage::Purchase) {
            Ok(message) => messages.push(message),
            Err(error) => {
                messages.push(error);
                return Err(messages.join(" · "));
            }
        }
    }
    Ok(messages.join(" · "))
}

struct Schedule {
    previous: Control,
    purchase_due: Option<Instant>,
    sale_due: Option<Instant>,
    paused: bool,
}

impl Schedule {
    fn new(control: Control, paused: bool) -> Self {
        Self {
            previous: control,
            purchase_due: None,
            sale_due: None,
            paused,
        }
    }

    fn poll(&mut self, now: Instant, control: Control) -> Option<Job> {
        let runs_sales = control.runs_sales();
        if !control.enabled && !runs_sales {
            self.paused = false;
        }
        if !control.enabled {
            self.purchase_due = None;
        } else if !self.paused
            && (self.purchase_due.is_none() || self.previous.prefs != control.prefs)
        {
            self.purchase_due = Some(now + control.prefs.interval());
        }
        if !runs_sales {
            self.sale_due = None;
        } else if !self.paused
            && (self.sale_due.is_none()
                || self.previous.sales_hours() != control.sales_hours()
                || self.previous.sales != control.sales)
        {
            self.sale_due = Some(now + control.sales_interval());
        }
        let inspect = self.previous.inspect != control.inspect;
        let sale_preview = self.previous.sale_preview != control.sale_preview;
        let vote = self.previous.vote != control.vote;
        self.previous = control;
        if sale_preview {
            Some(Job::SalePreview)
        } else if inspect {
            Some(Job::Inspect)
        } else if vote {
            Some(Job::Vote)
        } else {
            match (
                self.sale_due.is_some_and(|due| due <= now),
                self.purchase_due.is_some_and(|due| due <= now),
            ) {
                (true, true) => Some(Job::SaleAndRefill),
                (true, false) => Some(Job::Sale),
                (false, true) => Some(Job::Refill),
                (false, false) => None,
            }
        }
    }

    fn finished(&mut self, now: Instant, job: Job, failed: bool) {
        let sales = matches!(job, Job::Sale | Job::SaleAndRefill);
        let purchases = matches!(job, Job::Refill | Job::SaleAndRefill);
        if sales || purchases {
            self.paused = failed;
            if failed {
                self.sale_due = None;
                self.purchase_due = None;
            } else {
                if sales {
                    self.sale_due = Some(now + self.previous.sales_interval());
                }
                if purchases {
                    self.purchase_due = Some(now + self.previous.prefs.interval());
                }
            }
        }
    }

    fn next_due(&self) -> Option<Instant> {
        self.sale_due.into_iter().chain(self.purchase_due).min()
    }

    fn next_time(&self) -> Option<u64> {
        Self::timestamp(self.next_due())
    }

    fn timestamp(due: Option<Instant>) -> Option<u64> {
        let duration = due?.saturating_duration_since(Instant::now());
        Some(
            (SystemTime::now() + duration)
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_secs(),
        )
    }

    fn publish(&self, status: &mut Status) {
        status.next = self.next_time();
        status.sale_next = Self::timestamp(self.sale_due);
        status.purchase_next = Self::timestamp(self.purchase_due);
        status.paused = self.paused;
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
        (control.enabled || control.runs_sales()) && (previous.paused || previous.busy),
    );
    let mut status = Status {
        connected: true,
        paused: schedule.paused,
        message: if schedule.paused {
            "Confira o estoque antes de reativar.".into()
        } else {
            "Aguardando ação".into()
        },
        ..Status::default()
    };
    atomic_write(&path, &status).map_err(|e| e.to_string())?;
    if let Err(error) = chrome_dashboard::begin(dir, account) {
        activity(
            dir,
            account,
            "erro",
            "Resumo",
            &format!("Falha ao iniciar o histórico: {error}"),
        );
    }
    activity(dir, account, "info", "Extensão", "Extensão conectada.");
    if status.paused {
        activity(
            dir,
            account,
            "aviso",
            "Automação",
            "Ciclo anterior interrompido. Automação pausada para conferência.",
        );
    }
    loop {
        let identity_update = identity.lock().map_err(|e| e.to_string())?.take();
        if let Some(next) = identity_update {
            if status.character.is_some() != next.character.is_some() {
                let message = if next.character.is_some() {
                    "Personagem disponível no jogo."
                } else {
                    "Personagem indisponível no jogo."
                };
                activity(dir, account, "info", "Sessão do jogo", message);
            }
            status.character = next.character;
            status.email = next.email;
            status.avatar = next.avatar;
            status.level = next.level;
            atomic_write(&path, &status).map_err(|e| e.to_string())?;
        }
        let control = load_control(dir, account);
        let due_before = (schedule.purchase_due, schedule.sale_due);
        let paused_before = schedule.paused;
        let admission = chrome_update::try_job(dir).map_err(|e| e.to_string())?;
        let (test, job) = if admission.is_some() {
            let test = claim_test(dir, account).map_err(|e| e.to_string())?;
            let scheduled = schedule.poll(Instant::now(), control);
            (test, test.map(|_| Job::TestPurchase).or(scheduled))
        } else {
            (None, None)
        };
        let due_changed = due_before != (schedule.purchase_due, schedule.sale_due);
        if due_changed || paused_before != schedule.paused {
            schedule.publish(&mut status);
            atomic_write(&path, &status).map_err(|e| e.to_string())?;
            if due_changed {
                let message = if status.next.is_some() {
                    format!(
                        "Próxima rodada agendada · compras a cada {} h · vendas a cada {} h.",
                        control.prefs.hours,
                        control.sales_hours()
                    )
                } else {
                    "Sem rodada agendada.".to_owned()
                };
                activity(dir, account, "info", "Agendamento", &message);
            }
        }
        if let Some(job) = job {
            status.busy = true;
            status.failed = false;
            status.quotes.clear();
            status.message = match job {
                Job::Inspect => "Consultando estoque…",
                Job::Sale | Job::SaleAndRefill => "Processando vendas…",
                Job::Refill => "Verificando reposição…",
                Job::TestPurchase => "Testando a compra de uma unidade…",
                Job::SalePreview => "Conferindo proteção e favoritos…",
                Job::Vote => "Abrindo a tela de votação…",
            }
            .into();
            atomic_write(&path, &status).map_err(|e| e.to_string())?;
            activity(dir, account, "info", job.name(), &status.message);
            let mut resume = Value::Null;
            let can_buy = || {
                let current = load_control(dir, account);
                match test {
                    Some(test) => test.allowed(current),
                    None => current.enabled && current.prefs == control.prefs,
                }
            };
            let sales_unchanged = || {
                let current = load_control(dir, account);
                current.sales == control.sales && (job == Job::SalePreview || current.runs_sales())
            };
            let mut prefs = control.prefs;
            if let Some(test) = test {
                prefs.ball_target = 0;
                prefs.potion_target = 0;
                prefs.revive_target = 0;
                test.item.set_target(&mut prefs, test.stock + 1);
            }
            let mut spent = None;
            let mut answer = if job == Job::Vote {
                (|| {
                    let menu = bridge.send(json!({"action":"vote", "desktop":"menu"}))?;
                    if menu["ready"] != true {
                        if !menu["pointer"].is_null() {
                            click_inside_hub(dir, account, menu["pointer"].clone())?;
                        }
                        let entry = bridge.send(json!({"action":"vote", "desktop":"open"}))?;
                        if entry["ready"] != true {
                            click_inside_hub(dir, account, entry["pointer"].clone())?;
                        }
                    }
                    bridge.send(json!({"action":"vote", "desktop":"verify"}))?;
                    Ok("Tela do TopIdle aberta para confirmação no jogo.".to_owned())
                })()
            } else {
                run_job(job, |stage| match stage {
                    CycleStage::Sales => {
                        run_sales(control.sales, job == Job::SalePreview, |request| {
                            if request["action"] == "sale" {
                                if !sales_unchanged() {
                                    return Err(
                                        "A configuração de vendas mudou durante o ciclo.".into()
                                    );
                                }
                                let phase = request["phase"].as_str().unwrap_or_default();
                                let optional_click = matches!(
                                    phase,
                                    "pokemon_preview" | "pokemon_prepare" | "loot_prepare"
                                );
                                let required_click = matches!(
                                    phase,
                                    "pc_locate"
                                        | "preview_pc_locate"
                                        | "protect"
                                        | "sell_tab"
                                        | "pokemon_tab"
                                        | "loot_tab"
                                        | "pokemon_checked"
                                        | "pokemon_confirm"
                                        | "pokemon_special"
                                        | "loot_confirm"
                                );
                                let closing_mart = phase == "preview_close_mart";
                                let result = bridge.send(request.clone())?;
                                save_sale(dir, account, phase, &result);
                                if required_click
                                    || (optional_click && result["count"].as_u64() != Some(0))
                                    || (closing_mart && result["opened"] == true)
                                {
                                    if !sales_unchanged() {
                                        return Err(
                                            "A configuração de vendas mudou durante o ciclo."
                                                .into(),
                                        );
                                    }
                                    let pointer = result
                                        .get("pointer")
                                        .cloned()
                                        .ok_or("O painel não localizou o controle pedido.")?;
                                    click_inside_hub(dir, account, pointer)?;
                                }
                                Ok(result)
                            } else {
                                shop_action(bridge, dir, account, &mut resume, &|| false, request)
                            }
                        })
                    }
                    CycleStage::Purchase => run_cycle(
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
                            let result =
                                shop_action(bridge, dir, account, &mut resume, &can_buy, request)?;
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
                        |entry| save_order(dir, account, entry),
                    ),
                })
            };
            if job == Job::TestPurchase && spent.is_none() && answer.is_ok() {
                answer = Err(format!(
                    "Compra de teste não realizada · {}",
                    answer.unwrap_or_default()
                ));
            }
            status.failed = answer.is_err();
            schedule.finished(Instant::now(), job, status.failed);
            status.busy = false;
            schedule.publish(&mut status);
            if status.failed {
                status.quotes.clear();
            }
            status.message = answer.unwrap_or_else(|error| error);
            if let Some(total) = spent {
                status.message.push_str(&format!(" · ₽{total}"));
            }
            atomic_write(&path, &status).map_err(|e| e.to_string())?;
            let level = if status.failed {
                "erro"
            } else if status.message.contains("Saldo insuficiente") {
                "aviso"
            } else {
                "sucesso"
            };
            activity(dir, account, level, job.name(), &status.message);
            if status.failed && status.paused {
                activity(
                    dir,
                    account,
                    "aviso",
                    "Automação",
                    "Automação pausada para conferir o resultado.",
                );
            }
        }
        drop(admission);
        if let Err(RecvTimeoutError::Disconnected) =
            bridge.replies.recv_timeout(Duration::from_millis(400))
        {
            status.connected = false;
            status.next = None;
            status.purchase_next = None;
            status.sale_next = None;
            status.character = None;
            status.email = None;
            status.avatar = None;
            status.level = None;
            if !status.paused {
                status.message = "Extensão desconectada".into();
            }
            activity(dir, account, "aviso", "Extensão", "Extensão desconectada.");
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
                    Err(error) => {
                        activity(&reader_dir, account, "erro", "Gaveta", &error);
                        json!({"type": CONTROL_TYPE, "id": id, "error": error})
                    }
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
            if frame["type"] == SUMMARY_TYPE {
                match serde_json::from_value::<Telemetry>(frame["summary"].clone()) {
                    Ok(data) if data.valid() => {
                        if let Err(error) = chrome_dashboard::telemetry(&reader_dir, account, data)
                        {
                            activity(
                                &reader_dir,
                                account,
                                "erro",
                                "Resumo",
                                &format!("Falha ao guardar a leitura do jogo: {error}"),
                            );
                        }
                    }
                    _ => activity(
                        &reader_dir,
                        account,
                        "aviso",
                        "Resumo",
                        "Leitura do jogo fora do formato esperado.",
                    ),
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
    let result = serve_bridge(
        &dir,
        account,
        &mut Bridge {
            output: io::stdout(),
            replies,
            sequence: 0,
        },
        &identity,
    );
    if let Err(error) = &result {
        activity(&dir, account, "erro", "Extensão", error);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_only_the_expected_local_native_host() -> Result<(), String> {
        let state =
            env::temp_dir().join(format!("pokeafk-native-migration-{}", std::process::id()));
        fs::create_dir(&state).map_err(|e| e.to_string())?;
        let profiles = state.join("chrome-app");
        let profile = profiles.join("conta-1");
        let old = state.join("checkout/target/debug/pokeafk-hub");
        let active = state.join("hub-update/active/pokeafk-hub");
        let bootstrap = profile.join("NativeMessagingHosts/pokeafk-hub");
        register_host(&old, None, &profiles, &profile, 1)?;
        assert!(register_host(&active, None, &profiles, &profile, 1).is_err());
        register_host(&active, Some(&old), &profiles, &profile, 1)?;
        let script = fs::read_to_string(bootstrap).map_err(|e| e.to_string())?;
        assert!(script.contains(active.to_str().unwrap()));
        assert!(!script.contains(old.to_str().unwrap()));
        fs::remove_dir_all(state).map_err(|e| e.to_string())
    }

    #[test]
    fn reads_buy_tab_even_when_the_shop_started_on_sell() {
        let items = json!(["Ultra Ball", "Poção", "Reviver"]);
        let mut steps = Vec::new();
        let mut clicks = Vec::new();
        let mut resume = json!("hunt");
        let result = open_shop(
            json!({"action": "open", "items": items}),
            &mut resume,
            |request| {
                assert_eq!(request["items"], items);
                let phase = request["desktop"].as_str().unwrap();
                steps.push(phase.to_owned());
                match phase {
                    "locate" => Ok(json!({"opened": false})),
                    "wait" => Ok(json!({"return_to": null})),
                    "buy_tab" => Ok(json!({"pointer": {"x": 12}})),
                    "stock" => Ok(json!({"balance": 2100, "stock": {
                        "Ultra Ball": {"stock": 1, "price": 50, "available": true},
                        "Poção": {"stock": 2, "price": 35, "available": true},
                        "Reviver": {"stock": 3, "price": 900, "available": true}
                    }})),
                    _ => panic!("Fase inesperada: {phase}"),
                }
            },
            |pointer| {
                clicks.push(pointer);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(steps, ["locate", "wait", "buy_tab", "stock"]);
        assert_eq!(clicks, [json!({"x": 12})]);
        assert_eq!(resume, Value::Null);
        assert_eq!(result["opened"], false);
        assert_eq!(result["stock"]["Reviver"]["stock"], 3);
    }

    #[test]
    fn checks_ownership_before_restoring_after_a_stock_error() {
        for (owned, restore_fails) in [(false, false), (true, false), (true, true)] {
            let mut steps = Vec::new();
            let mut clicks = Vec::new();
            let result = open_shop(
                json!({"action": "open", "items": ["Reviver"]}),
                &mut Value::Null,
                |request| {
                    let phase = request["desktop"].as_str().unwrap();
                    steps.push(phase.to_owned());
                    match (request["action"].as_str().unwrap(), phase) {
                        ("open", "locate") if owned => Ok(json!({"pointer": 1, "resume": "hunt"})),
                        ("open", "locate") => Ok(json!({"opened": false})),
                        ("open", "wait") => Ok(json!({"return_to": null})),
                        ("open", "buy_tab") => Ok(json!({"selected": true})),
                        ("open", "stock") => Err("Reviver (ausente)".into()),
                        ("leave", "locate") => Ok(json!({"pointer": 2})),
                        ("leave", "after_close") => {
                            assert_eq!(request["resume"], "hunt");
                            Ok(json!({"pointer": 3}))
                        }
                        ("leave", "verify") if restore_fails => {
                            Err("Retorno não confirmado".into())
                        }
                        ("leave", "verify") => Ok(json!({})),
                        _ => panic!("Ação inesperada: {request}"),
                    }
                },
                |pointer| {
                    clicks.push(pointer);
                    Ok(())
                },
            );
            let error = result.unwrap_err();
            assert!(error.starts_with("Reviver (ausente)"));
            assert_eq!(error.contains("Retorno não confirmado"), restore_fails);
            assert_eq!(&steps[..4], ["locate", "wait", "buy_tab", "stock"]);
            if owned {
                assert_eq!(&steps[4..], ["locate", "after_close", "verify"]);
                assert_eq!(clicks, [json!(1), json!(2), json!(3)]);
            } else {
                assert_eq!(steps.len(), 4);
                assert!(clicks.is_empty());
            }
        }
    }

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
    fn drawer_side_defaults_to_right_and_round_trips_independently() {
        let mut control: Control = serde_json::from_value(json!({})).unwrap();
        let original = control;
        assert!(!control.drawer_left);
        assert!(
            DrawerField::DrawerLeft
                .set(&mut control, json!("left"))
                .is_err()
        );
        DrawerField::DrawerLeft
            .set(&mut control, json!(true))
            .unwrap();
        let mut saved: Control =
            serde_json::from_value(serde_json::to_value(control).unwrap()).unwrap();
        assert!(saved.drawer_left);
        DrawerField::DrawerLeft
            .set(&mut saved, json!(false))
            .unwrap();
        assert_eq!(saved, original);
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
    fn identity_accepts_level_only_for_a_named_character() {
        let frame = json!({
            "type": IDENTITY_TYPE, "character": "Treinador", "email": null,
            "level": 82,
        });
        let identity = AccountIdentity::from_frame(frame.clone()).unwrap();
        assert_eq!(identity.level, Some(82));
        for (field, value) in [
            ("character", Value::Null),
            ("level", json!(0)),
            ("level", json!(-1)),
        ] {
            let mut invalid = frame.clone();
            invalid[field] = value;
            assert!(AccountIdentity::from_frame(invalid).is_none());
        }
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
    fn purchases_can_run_hourly_and_sales_every_three_hours() {
        let mut control: Control = serde_json::from_value(json!({
            "prefs": {"hours": 3},
            "enabled": true,
            "sales_enabled": true,
            "sales": {"pokemon":false,"loot":true,"shiny":true,"minimum_iv":[null,null,null,null,null]}
        }))
        .unwrap();
        assert_eq!(control.sales_hours(), 3);
        DrawerField::SalesHours.set(&mut control, json!(3)).unwrap();
        DrawerField::Hours.set(&mut control, json!(1)).unwrap();
        assert!(DrawerField::SalesHours.set(&mut control, json!(0)).is_err());
        assert_eq!(control.sales_hours(), 3);

        let now = Instant::now();
        let hour = Duration::from_secs(3600);
        let mut schedule = Schedule::new(control, false);
        assert_eq!(schedule.poll(now, control), None);
        for elapsed in 1..=2 {
            let due = now + hour * elapsed;
            assert_eq!(schedule.poll(due, control), Some(Job::Refill));
            schedule.finished(due, Job::Refill, false);
            assert_eq!(schedule.sale_due, Some(now + hour * 3));
        }
        assert_eq!(
            schedule.poll(now + hour * 3, control),
            Some(Job::SaleAndRefill)
        );
        schedule.finished(now + hour * 3, Job::SaleAndRefill, false);
        assert_eq!(schedule.purchase_due, Some(now + hour * 4));
        assert_eq!(schedule.sale_due, Some(now + hour * 6));

        DrawerField::SalesHours.set(&mut control, json!(4)).unwrap();
        assert_eq!(schedule.poll(now + hour * 3, control), None);
        assert_eq!(schedule.purchase_due, Some(now + hour * 4));
        assert_eq!(schedule.sale_due, Some(now + hour * 7));
    }

    #[test]
    fn scheduled_cycle_protects_and_sells_before_it_buys() {
        let control = Control {
            enabled: true,
            prefs: Preferences {
                ball_target: 2,
                ..Preferences::default()
            },
            sales: Sales {
                loot: true,
                pokemon: true,
                ..Sales::default()
            },
            ..Control::default()
        };
        let mut actions = Vec::new();
        let mut ask = |request: Value| {
            let action = request["phase"]
                .as_str()
                .or_else(|| request["action"].as_str())
                .unwrap();
            actions.push(action.to_owned());
            match action {
                "pc_locate" | "pc_closed" | "sell_tab" | "pokemon_tab" | "pokemon_checked"
                | "pokemon_confirm" | "loot_tab" | "loot_confirm" => Ok(json!({})),
                "protect" => Ok(json!({"message":"Protegido"})),
                "pokemon_prepare" | "loot_prepare" => Ok(json!({"count":1})),
                "pokemon_result" => Ok(json!({"message":"Pokémon vendido"})),
                "loot_result" => Ok(json!({"message":"Loot vendido"})),
                "open" if request["items"] == json!([]) => Ok(json!({"opened":false})),
                "open" => Ok(json!({"opened":false, "balance":100, "stock":{
                    "Poké Ball": {"stock": 1, "price": 5, "available": true}
                }})),
                "buy" => Ok(json!({"stock":2})),
                _ => panic!("Ação inesperada no ciclo: {request}"),
            }
        };
        let result = run_job(Job::SaleAndRefill, |stage| match stage {
            CycleStage::Sales => run_sales(control.sales, false, &mut ask),
            CycleStage::Purchase => run_cycle(control.prefs, true, &mut ask, || true, |_| {}),
        });
        assert_eq!(
            result.as_deref(),
            Ok("Protegido · Pokémon vendido · Loot vendido · Poké Ball: +1 → 2 (meta 2, ₽5)")
        );
        assert_eq!(
            actions,
            [
                "pc_locate",
                "protect",
                "pc_closed",
                "open",
                "sell_tab",
                "pokemon_tab",
                "pokemon_prepare",
                "pokemon_checked",
                "pokemon_confirm",
                "pokemon_result",
                "loot_tab",
                "loot_prepare",
                "loot_confirm",
                "loot_result",
                "open",
                "buy",
            ]
        );

        let result = run_job(Job::SaleAndRefill, |stage| match stage {
            CycleStage::Sales => Err("Venda não confirmada".into()),
            CycleStage::Purchase => panic!("A reposição não pode começar após uma falha na venda."),
        });
        assert_eq!(result.unwrap_err(), "Venda não confirmada");
    }

    #[test]
    fn sales_auto_is_independent_and_keeps_existing_sale_options() {
        let mut control: Control = serde_json::from_value(json!({
            "enabled": true,
            "sales": {"pokemon":false,"loot":true,"shiny":true,"minimum_iv":[null,null,null,null,null]}
        }))
        .unwrap();
        assert!(control.runs_sales());

        DrawerField::SalesEnabled
            .set(&mut control, json!(false))
            .unwrap();
        assert!(control.enabled && control.sales.loot);
        assert_eq!(
            run_job(Job::Refill, |stage| {
                assert!(matches!(stage, CycleStage::Purchase));
                Ok("Compra".into())
            })
            .as_deref(),
            Ok("Compra")
        );

        DrawerField::Enabled
            .set(&mut control, json!(false))
            .unwrap();
        let now = Instant::now();
        let mut schedule = Schedule::new(control, false);
        assert_eq!(schedule.poll(now, control), None);
        assert!(schedule.next_due().is_none());

        DrawerField::SalesEnabled
            .set(&mut control, json!(true))
            .unwrap();
        assert!(!control.enabled);
        assert_eq!(schedule.poll(now, control), None);
        assert_eq!(
            schedule.poll(now + control.prefs.interval(), control),
            Some(Job::Sale)
        );
        assert_eq!(
            run_job(Job::Sale, |stage| {
                assert!(matches!(stage, CycleStage::Sales));
                Ok("Venda".into())
            })
            .as_deref(),
            Ok("Venda")
        );
    }

    #[test]
    fn manual_checks_and_previews_run_only_the_requested_stage() {
        for job in [Job::Inspect, Job::TestPurchase, Job::SalePreview] {
            let result = run_job(job, |stage| {
                assert_eq!(matches!(stage, CycleStage::Sales), job == Job::SalePreview);
                Ok("Uma etapa".into())
            });
            assert_eq!(result.as_deref(), Ok("Uma etapa"));
        }
    }

    #[test]
    fn sale_preview_protects_without_confirming_either_kind_of_sale() {
        let mut sales = Sales {
            pokemon: true,
            loot: true,
            ..Sales::default()
        };
        sales.minimum_iv[0] = Some(90);
        sales.minimum_iv[1] = Some(87);
        for mart_was_open in [false, true] {
            let mut requests = Vec::new();
            let result = run_sales(sales, true, |request| {
                requests.push(request.clone());
                match request["phase"].as_str() {
                    Some("preview_close_mart") => Ok(json!({"opened":mart_was_open})),
                    Some(
                        "pc_locate" | "preview_pc_locate" | "pc_closed" | "sell_tab"
                        | "pokemon_tab",
                    ) => Ok(json!({})),
                    Some("protect") => Ok(json!({"message":"Abra T1 94% protegido"})),
                    Some("pokemon_preview") => Ok(json!({"count":12})),
                    Some("pokemon_checked" | "pokemon_preview_done") => Ok(json!({})),
                    None if request["action"] == "open" => {
                        assert_eq!(request["items"], json!([]));
                        Ok(json!({"opened":true,"return_to":null}))
                    }
                    None if request["action"] == "leave" && !mart_was_open => Ok(json!({})),
                    _ => panic!("A prévia gerou uma ação inesperada: {request}"),
                }
            })
            .unwrap();
            assert_eq!(requests.len(), if mart_was_open { 10 } else { 11 });
            assert_eq!(requests[0]["phase"], "preview_close_mart");
            assert_eq!(
                requests[1]["phase"],
                if mart_was_open {
                    "preview_pc_locate"
                } else {
                    "pc_locate"
                },
            );
            assert_eq!(
                requests[2]["settings"]["minimum_iv"],
                json!([90, 87, null, null, null])
            );
            assert_eq!(requests[4]["action"], "open");
            assert_eq!(result, "Abra T1 94% protegido · 12 Pokémon elegíveis");
        }
    }

    #[test]
    fn loot_can_run_on_the_timer_with_restock_and_pokemon_sales_off() {
        let now = Instant::now();
        let mut control = Control::default();
        let mut schedule = Schedule::new(control, false);
        control.sales.loot = true;
        assert_eq!(schedule.poll(now, control), None);
        assert_eq!(
            schedule.poll(now + control.prefs.interval(), control),
            Some(Job::Sale)
        );
        let result = run_sales(control.sales, false, |request| {
            match request["phase"].as_str() {
                Some("sell_tab" | "loot_tab") => Ok(json!({})),
                Some("loot_prepare") => Ok(json!({"count":4})),
                Some("loot_confirm") => Ok(json!({})),
                Some("loot_result") => Ok(json!({"message":"4 itens de loot vendidos"})),
                None if request["action"] == "open" => Ok(json!({"opened":false})),
                _ => panic!("A venda de loot gerou uma ação inesperada: {request}"),
            }
        });
        assert_eq!(result.as_deref(), Ok("4 itens de loot vendidos"));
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
                    Ok(json!({"opened": false, "balance": 40, "stock": {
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
            |_| {},
        )
        .unwrap();
        assert_eq!(purchases, [json!("Poké Ball"), json!("Poção")]);
        assert_eq!(
            result,
            "Poké Ball: +1 → 2 (meta 2, ₽5) · Poção: +1 → 613 (meta 613, ₽30)"
        );
        schedule.finished(due, Job::Refill, false);
        assert_eq!(schedule.poll(due + Duration::from_secs(1), control), None);
    }

    #[test]
    fn scheduled_refill_accepts_reviver_as_the_only_target() {
        let mut control = Control::default();
        assert!(
            DrawerField::ReviveTarget
                .set(&mut control, json!(100_001))
                .is_err()
        );
        DrawerField::ReviveTarget
            .set(&mut control, json!(201))
            .unwrap();
        let result = run_cycle(
            control.prefs,
            true,
            |request| match request["action"].as_str().unwrap() {
                "open" => {
                    assert_eq!(request["items"], json!(["Reviver"]));
                    Ok(json!({"opened": false, "balance": 2500, "stock": {
                        "Reviver": {"stock": 200, "price": 2500, "available": true}
                    }}))
                }
                "buy" => {
                    assert_eq!(
                        request,
                        json!({"action": "buy", "name": "Reviver",
                        "before": 200, "quantity": 1, "total": 2500})
                    );
                    Ok(json!({"stock": 201}))
                }
                action => panic!("Ação inesperada: {action}"),
            },
            || true,
            |_| {},
        );
        assert_eq!(result.as_deref(), Ok("Reviver: +1 → 201 (meta 201, ₽2500)"));
    }

    #[test]
    fn replenishes_only_the_deficit_and_never_buys_when_checking() {
        let mut prefs = Preferences {
            ball_target: 4000,
            potion_target: 500,
            ..Preferences::default()
        };
        let stocks = || {
            json!({"opened": true, "return_to": null, "balance": 48_000, "stock": {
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
                |_| {},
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
            |_| {},
        )
        .unwrap();
    }

    #[test]
    fn insufficient_balance_shares_the_budget_and_leaves_the_shop() {
        let prefs = Preferences {
            ball_target: 8,
            potion_target: 4,
            revive_target: 2,
            ..Preferences::default()
        };
        for (balance, expected) in [(139, vec![5, 2, 1]), (0, vec![])] {
            let mut quantities = Vec::new();
            let mut recorded = Vec::new();
            let mut spent = 0;
            let mut left = false;
            let result = run_cycle(
                prefs,
                true,
                |request| match request["action"].as_str().unwrap() {
                    "open" => Ok(json!({"opened": true, "balance": balance, "stock": {
                        "Poké Ball": {"stock": 0, "price": 10, "available": true},
                        "Poção": {"stock": 0, "price": 20, "available": true},
                        "Reviver": {"stock": 0, "price": 40, "available": true}
                    }})),
                    "buy" => {
                        let quantity = request["quantity"].as_u64().unwrap();
                        quantities.push(quantity);
                        spent += request["total"].as_u64().unwrap();
                        Ok(json!({"stock": quantity}))
                    }
                    "leave" => {
                        left = true;
                        Ok(json!({}))
                    }
                    _ => unreachable!(),
                },
                || true,
                |entry| recorded.push(entry),
            )
            .unwrap();
            assert_eq!(quantities, expected);
            assert_eq!(
                recorded
                    .iter()
                    .map(|entry| u64::from(entry.quantity))
                    .collect::<Vec<_>>(),
                expected,
            );
            assert_eq!(
                recorded
                    .iter()
                    .filter_map(|entry| entry.amount)
                    .sum::<u64>(),
                spent,
            );
            assert!(balance - spent < 10);
            assert!(left);
            assert!(result.contains("Saldo insuficiente"));
        }
    }
}
