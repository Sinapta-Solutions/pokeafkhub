use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Seek, SeekFrom, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct OrderEntry {
    pub ts: u64,
    pub kind: String,
    pub name: String,
    pub quantity: u32,
    pub amount: Option<u64>,
    pub iv: Option<u8>,
    pub minimum_iv: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pokemon: Option<PokemonSale>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt: Option<ReceiptDetails>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct ReceiptDetails {
    pub partial: bool,
    pub stock_after: Option<u32>,
    pub lines: Vec<ReceiptLine>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct ReceiptLine {
    pub name: String,
    pub quantity: u32,
    pub level: Option<u32>,
    pub price: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct PokemonSale {
    pub tier: u8,
    pub shiny: bool,
    pub nature: Option<String>,
    pub sprite: Option<String>,
    pub price: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
}

impl OrderEntry {
    pub(crate) fn sold_tier(&self) -> Option<u8> {
        if self.kind != "venda" {
            return None;
        }
        match &self.pokemon {
            Some(pokemon) => {
                (!pokemon.shiny && (1..=5).contains(&pokemon.tier)).then_some(pokemon.tier)
            }
            None => self.iv.map(|_| 1),
        }
    }
}

pub(crate) fn sprite_path(value: &str) -> bool {
    let Some((version, file)) = value
        .strip_prefix("/v/")
        .and_then(|v| v.split_once("/assets/mon/front/"))
    else {
        return false;
    };
    let Some(name) = file.strip_suffix(".png") else {
        return false;
    };
    version.len() == 10
        && version.bytes().all(|b| b.is_ascii_hexdigit())
        && (1..=36).contains(&name.len())
        && name.bytes().next().is_some_and(|b| b.is_ascii_digit())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Effect {
    pub label: String,
    pub value: String,
    pub source: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Boost {
    pub label: String,
    pub description: String,
    pub time: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub(crate) struct Hunt {
    pub shiny_seen: Option<u64>,
    pub shiny_caught: Option<u64>,
    pub details: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct HuntTarget {
    pub name: String,
    pub level: Option<u32>,
    pub sprite: Option<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Telemetry {
    pub effects: Vec<Effect>,
    pub boosts: Vec<Boost>,
    pub hunt: Option<Hunt>,
    pub hunt_target: Option<HuntTarget>,
    pub effects_at: Option<u64>,
    pub hunt_at: Option<u64>,
    pub hunt_target_at: Option<u64>,
}

impl Telemetry {
    pub(crate) fn valid(&self) -> bool {
        let valid_text = |text: &str, limit: usize| {
            text.chars().count() <= limit && !text.chars().any(char::is_control)
        };
        matches!(self.effects.len(), 0 | 5)
            && self.effects.iter().all(|e| {
                valid_text(&e.label, 32)
                    && valid_text(&e.value, 12)
                    && e.value.starts_with('×')
                    && valid_text(&e.source, 300)
            })
            && self.boosts.len() <= 32
            && self.boosts.iter().all(|b| {
                valid_text(&b.label, 80)
                    && valid_text(&b.time, 32)
                    && valid_text(&b.description, 300)
            })
            && self.hunt.as_ref().is_none_or(|h| {
                h.details.len() <= 6 && h.details.iter().all(|s| valid_text(s, 300))
            })
            && self.hunt_target.as_ref().is_none_or(|target| {
                !target.name.is_empty()
                    && valid_text(&target.name, 80)
                    && target.sprite.as_deref().is_none_or(sprite_path)
            })
    }
}

#[derive(Debug, Default)]
pub(crate) struct DashboardData {
    pub elapsed: u64,
    pub in_pc: Option<[u64; 2]>,
    pub orders: Vec<OrderEntry>,
    pub effects: Vec<Effect>,
    pub boosts: Vec<Boost>,
    pub hunt: Option<Hunt>,
    pub effects_at: Option<u64>,
    pub hunt_at: Option<u64>,
}

#[derive(Deserialize, Serialize)]
struct Window {
    since: u64,
    offset: u64,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn path(dir: &Path, account: u8, name: &str) -> PathBuf {
    dir.join(format!("resumo-{account}-{name}"))
}

fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .mode(0o600)
        .open(path)
}

pub(crate) fn overlay_access(dir: &Path) -> io::Result<File> {
    open(&dir.join("painel-do-hub.lock"))
}

fn write(path: &Path, data: &impl Serialize) -> io::Result<()> {
    let temporary = path.with_extension(format!("{}.new", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temporary)?;
    serde_json::to_writer(&mut file, data)?;
    fs::rename(temporary, path)
}

pub(crate) fn begin(dir: &Path, account: u8) -> io::Result<()> {
    let ledger = open(&path(dir, account, "historico.jsonl"))?;
    ledger.lock()?;
    let window = path(dir, account, "inicio.json");
    if !window.try_exists()? {
        write(
            &window,
            &Window {
                since: now(),
                offset: 0,
            },
        )?;
    }
    Ok(())
}

pub(crate) fn record(dir: &Path, account: u8, entry: OrderEntry) -> io::Result<()> {
    record_orders(dir, account, vec![entry])
}

pub(crate) fn record_orders(dir: &Path, account: u8, entries: Vec<OrderEntry>) -> io::Result<()> {
    if entries.is_empty() {
        return Ok(());
    }
    let mut ledger = open(&path(dir, account, "historico.jsonl"))?;
    ledger.lock()?;
    let timestamp = now();
    let mut batch = Vec::new();
    for mut entry in entries {
        entry.ts = timestamp;
        serde_json::to_writer(&mut batch, &entry)?;
        batch.push(b'\n');
    }
    let offset = ledger.metadata()?.len();
    if let Err(error) = ledger.write_all(&batch) {
        ledger.set_len(offset)?;
        return Err(error);
    }
    ledger.sync_data()
}

fn read_optional<T: serde::de::DeserializeOwned>(file: PathBuf) -> io::Result<Option<T>> {
    match fs::read(file) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn read_telemetry(dir: &Path, account: u8) -> io::Result<Option<Telemetry>> {
    read_optional(path(dir, account, "jogo.json"))
}

pub(crate) fn record_collection(dir: &Path, account: u8, counts: [u64; 2]) -> io::Result<()> {
    write(&path(dir, account, "colecao.json"), &counts)
}

pub(crate) fn record_market(
    dir: &Path,
    account: u8,
    balance: Option<u64>,
    stock: &std::collections::BTreeMap<String, crate::restock::ItemStock>,
) -> io::Result<()> {
    write(
        &path(dir, account, "mercado.json"),
        &serde_json::json!({"ts": now(), "balance": balance, "stock": stock}),
    )
}

pub(crate) fn telemetry(dir: &Path, account: u8, latest: Telemetry) -> io::Result<()> {
    let destination = path(dir, account, "jogo.json");
    let mut current: Telemetry = match fs::read(&destination) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Telemetry::default(),
        Err(error) => return Err(error),
    };
    if !latest.effects.is_empty() {
        current.effects = latest.effects;
        current.boosts = latest.boosts;
        current.effects_at = Some(now());
    }
    if latest.hunt.is_some() {
        current.hunt = latest.hunt;
        current.hunt_at = Some(now());
    }
    if latest.hunt_target.is_some() {
        current.hunt_target = latest.hunt_target;
        current.hunt_target_at = Some(now());
    }
    write(&destination, &current)
}

pub(crate) fn reset(dir: &Path, account: u8) -> io::Result<()> {
    let ledger = open(&path(dir, account, "historico.jsonl"))?;
    ledger.lock()?;
    write(
        &path(dir, account, "inicio.json"),
        &Window {
            since: now(),
            offset: ledger.metadata()?.len(),
        },
    )
}

pub(crate) fn read(dir: &Path, account: u8) -> io::Result<DashboardData> {
    let mut data = DashboardData::default();
    let ledger = match File::open(path(dir, account, "historico.jsonl")) {
        Ok(ledger) => Some(ledger),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    if let Some(mut ledger) = ledger {
        ledger.lock_shared()?;
        if let Some(window) = read_optional::<Window>(path(dir, account, "inicio.json"))? {
            data.elapsed = now().saturating_sub(window.since);
            ledger.seek(SeekFrom::Start(window.offset))?;
        }
        for line in BufReader::new(ledger).lines() {
            data.orders.push(serde_json::from_str(&line?)?);
        }
        data.orders.reverse();
    }
    data.in_pc = read_optional(path(dir, account, "colecao.json"))?;
    if let Some(telemetry) = read_telemetry(dir, account)? {
        data.effects = telemetry.effects;
        data.boosts = telemetry.boosts;
        data.hunt = telemetry.hunt;
        data.effects_at = telemetry.effects_at;
        data.hunt_at = telemetry.hunt_at;
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_starts_a_new_account_window_and_keeps_the_audit_history() {
        let dir = std::env::temp_dir().join(format!("pokeafk-resumo-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        for account in [1, 2] {
            begin(&dir, account).unwrap();
            record(
                &dir,
                account,
                OrderEntry {
                    ts: 0,
                    kind: "compra".into(),
                    name: "Ultra Ball".into(),
                    quantity: 3,
                    amount: Some(450),
                    iv: None,
                    minimum_iv: None,
                    pokemon: None,
                    receipt: None,
                },
            )
            .unwrap();
        }
        reset(&dir, 1).unwrap();
        assert!(read(&dir, 1).unwrap().orders.is_empty());
        assert_eq!(read(&dir, 2).unwrap().orders.len(), 1);
        assert!(
            fs::read_to_string(path(&dir, 1, "historico.jsonl"))
                .unwrap()
                .contains("Ultra Ball")
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
