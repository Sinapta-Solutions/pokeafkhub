use crate::chrome_activity;
use crate::chrome_dashboard::{
    self, OrderEntry, PokemonSale, ReceiptDetails, ReceiptLine, Telemetry,
};
use crate::chrome_telemetry::{self, Diagnostic};
use crate::restock::{
    BALLS, ItemStock, POTIONS, Preferences, REVIVER, limit_order_to_budget, order,
};
use crate::{APP_ID, HostWindow, Node, Runtime, chrome_update};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::{BTreeMap, HashSet};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
#[cfg(feature = "toolbar")]
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use std::{env, fs, thread};

pub const EXTENSION_ORIGIN: &str = "chrome-extension://nfhekdjmacjhgnpdjmafikijidkkamhp/";
const HOST: &str = "io.pokeafk.hub";
const GAME: &str = "https://pokeafk.io";
const IDENTITY_TYPE: &str = "pokeafk.hub.account.identity";
const SUMMARY_TYPE: &str = "pokeafk.hub.account.summary";
const CONTROL_TYPE: &str = "pokeafk.hub.control";
const ACTIVITY_TYPE: &str = "pokeafk.hub.dev.activity";
const MAX_FRAME: usize = 256 * 1024;
const MAX_POKEMON_ROSTER_ROWS: usize = 64;
const MAX_SAFE_JS_INTEGER: u64 = 9_007_199_254_740_991;
const MARKET_UNAVAILABLE: &str = "O Poké Mart ainda não está disponível.";
const NOTICE_COVERED: &str = "O aviso do jogo ainda está cobrindo a tela.";
const AUTO_RETRY_DELAY: u64 = 5 * 60;
const CHECKOUT_DIAGNOSTIC: &str =
    "A confirmação da compra não apareceu. Confira o estoque antes de repetir.";
const REPLY_TIMEOUT: Duration = Duration::from_secs(35);

fn activity(dir: &Path, account: u8, level: &str, event: &str, message: &str) {
    chrome_activity::emit(dir, Some(account), level, event, message);
}

fn save_sale(dir: &Path, account: u8, phase: &str, result: &Value) -> io::Result<()> {
    let (kind, rows) = match phase {
        "protect" => ("favorito", "favorites"),
        "pokemon_result" if result["pokemon"].is_array() => ("venda", "pokemon"),
        "pokemon_result" => ("venda", "tier_one"),
        "pokemon_details" => ("venda", "pokemon"),
        "loot_result" => ("venda", ""),
        "pc_collection" => ("", ""),
        _ => return Ok(()),
    };
    let mut orders = Vec::new();
    if kind == "venda"
        && let Some(quantity) = result["quantity"]
            .as_u64()
            .and_then(|count| u32::try_from(count).ok())
            .filter(|count| *count > 0)
    {
        let partial = result["partial"] == true;
        let lines: Vec<ReceiptLine> = serde_json::from_value(result["lines"].clone())
            .ok()
            .filter(|lines: &Vec<ReceiptLine>| {
                lines.len() <= if phase == "loot_result" { 512 } else { 6 }
                    && lines.iter().all(|row| {
                        row.quantity > 0
                            && !row.name.is_empty()
                            && row.name.len() <= 96
                            && !row.name.chars().any(char::is_control)
                    })
                    && {
                        let sum: u64 = lines.iter().map(|row| u64::from(row.quantity)).sum();
                        if phase == "loot_result" {
                            sum == u64::from(quantity)
                        } else {
                            sum <= u64::from(quantity)
                        }
                    }
            })
            .unwrap_or_default();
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
            receipt: (partial || !lines.is_empty()).then_some(ReceiptDetails {
                partial,
                lines,
                ..Default::default()
            }),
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
            let pokemon = if rows == "pokemon" || (rows == "favorites" && !entry["tier"].is_null())
            {
                let Some(tier) = entry["tier"].as_u64().filter(|tier| (1..=5).contains(tier))
                else {
                    continue;
                };
                let Some(shiny) = entry["shiny"]
                    .as_bool()
                    .or((rows == "favorites").then_some(false))
                else {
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
                    level: entry["level"]
                        .as_u64()
                        .and_then(|level| u32::try_from(level).ok())
                        .filter(|level| *level > 0),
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
                receipt: None,
            });
        }
    }
    if phase == "pc_collection"
        && let Ok(counts) =
            serde_json::from_value::<Vec<u32>>(result["sold_without_details"].clone())
        && matches!(counts.len(), 2 | 5)
    {
        for (index, quantity) in counts
            .into_iter()
            .enumerate()
            .filter(|(_, count)| *count > 0)
        {
            let tier = index as u8 + 1;
            orders.push(OrderEntry {
                ts: 0,
                kind: "venda_tier".into(),
                name: format!("T{tier}"),
                quantity,
                amount: None,
                iv: None,
                minimum_iv: None,
                pokemon: Some(PokemonSale {
                    tier,
                    shiny: false,
                    nature: None,
                    sprite: None,
                    price: None,
                    level: None,
                }),
                receipt: None,
            });
        }
    }
    let history = chrome_dashboard::record_orders(dir, account, orders);
    let collection = serde_json::from_value::<[u64; 2]>(result["in_pc"].clone())
        .ok()
        .map_or(Ok(()), |counts| {
            chrome_dashboard::record_collection(dir, account, counts)
        });
    history.and(collection)
}

fn collect_pokemon_roster_chunk(
    result: &Value,
    seen: &mut HashSet<String>,
    roster: &mut Vec<Value>,
) -> Result<(), String> {
    let rows = result["pokemon_roster"]
        .as_array()
        .filter(|rows| !rows.is_empty() && rows.len() <= MAX_POKEMON_ROSTER_ROWS)
        .ok_or("O PC enviou um lote de fichas inválido.")?;
    let size = serde_json::to_vec(rows)
        .map_err(|_| "Não foi possível conferir o lote de fichas.")?
        .len();
    if size >= MAX_FRAME / 2 {
        return Err("O lote de fichas excedeu o limite seguro de mensagem.".into());
    }
    for row in rows {
        let Some(fields) = row.as_object() else {
            return Err("O PC enviou uma ficha inválida.".into());
        };
        if fields.keys().any(|key| {
            ![
                "id", "name", "iv", "tier", "shiny", "nature", "level", "sprite", "price",
            ]
            .contains(&key.as_str())
        }) {
            return Err("O PC enviou campos de ficha inesperados.".into());
        }
        let id = row["id"]
            .as_str()
            .filter(|text| {
                !text.is_empty() && text.len() <= 128 && !text.chars().any(char::is_control)
            })
            .ok_or("O PC não mostrou um ID de ficha válido.")?;
        let name = row["name"].as_str().filter(|text| {
            !text.is_empty() && text.len() <= 96 && !text.chars().any(char::is_control)
        });
        let valid = name.is_some()
            && row["iv"].as_u64().is_some_and(|iv| iv <= 100)
            && row["tier"]
                .as_u64()
                .is_some_and(|tier| (1..=5).contains(&tier))
            && row["shiny"] == false
            && row.get("nature").is_none_or(|value| {
                value.is_null()
                    || value.as_str().is_some_and(|text| {
                        !text.is_empty() && text.len() <= 64 && !text.chars().any(char::is_control)
                    })
            })
            && row.get("level").is_none_or(|value| {
                value.is_null()
                    || value
                        .as_u64()
                        .is_some_and(|level| level > 0 && u32::try_from(level).is_ok())
            })
            && row.get("sprite").is_none_or(|value| {
                value.is_null()
                    || value.as_str().is_some_and(|text| {
                        text.len() <= 512 && chrome_dashboard::sprite_path(text)
                    })
            });
        if !valid || !seen.insert(id.to_owned()) {
            return Err("O roster do PC contém uma ficha inválida ou duplicada.".into());
        }
        let price = row
            .get("price")
            .and_then(Value::as_u64)
            .filter(|price| (1..=MAX_SAFE_JS_INTEGER).contains(price));
        let mut row = row.clone();
        if let Some(price) = price {
            row["price"] = json!(price);
        } else if let Some(fields) = row.as_object_mut() {
            fields.remove("price");
        }
        roster.push(row);
    }
    Ok(())
}

fn attach_prepared_pokemon(
    result: &mut Value,
    roster: &mut Vec<Value>,
    expected: Option<u64>,
    expected_amount: Option<u64>,
) -> bool {
    let Some(quantity) = result["quantity"].as_u64() else {
        return false;
    };
    if result["partial"] == true
        || expected != Some(quantity)
        || usize::try_from(quantity).ok() != Some(roster.len())
        || !result["pokemon"].is_array()
    {
        return false;
    }
    let prices_total = roster.iter().try_fold(0_u64, |total, pokemon| {
        total.checked_add(pokemon["price"].as_u64()?)
    });
    let card_prices_valid = expected_amount.is_some_and(|amount| amount > 0)
        && result["amount"].as_u64() == expected_amount
        && prices_total == expected_amount;
    if !card_prices_valid {
        for pokemon in roster.iter_mut() {
            if let Some(fields) = pokemon.as_object_mut() {
                fields.remove("price");
            }
        }
    }
    let specials = result["pokemon"].as_array().cloned().unwrap_or_default();
    let hints = result["pokemon_price_hints"]
        .as_array()
        .filter(|rows| rows.len() <= 6)
        .cloned()
        .unwrap_or_default();
    let mut priced = HashSet::new();
    for pokemon in roster.iter_mut() {
        let id = pokemon["id"].as_str().unwrap_or_default();
        if let Some(sample) = specials.iter().chain(&hints).find(|row| {
            let tier = row["tier"].as_u64();
            let correct_tier = if tier == Some(1) {
                pokemon["tier"] == 1
            } else {
                tier.is_some_and(|tier| (2..=5).contains(&tier)) && pokemon["tier"] == row["tier"]
            };
            correct_tier
                && row["id"].as_str() == Some(id)
                && row["name"] == pokemon["name"]
                && row["iv"] == pokemon["iv"]
                && row["tier"] == pokemon["tier"]
                && row
                    .get("level")
                    .is_some_and(|level| level.as_u64().is_some() && level == &pokemon["level"])
                && row["price"].as_u64().is_some_and(|price| price > 0)
        }) && priced.insert(id.to_owned())
        {
            if !card_prices_valid {
                pokemon["price"] = sample["price"].clone();
            }
        }
        if let Some(fields) = pokemon.as_object_mut() {
            fields.remove("id");
        }
    }
    result["pokemon"] = Value::Array(std::mem::take(roster));
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Control {
    pub prefs: Preferences,
    pub enabled: bool,
    drawer_left: bool,
    sales: Sales,
    #[serde(skip_serializing_if = "Option::is_none")]
    sales_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sales_hours: Option<u32>,
    purchase_due: Option<u64>,
    sale_due: Option<u64>,
    paused: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    review: Option<Review>,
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

    fn set_auto(&mut self, routine: Routine, enabled: bool, now: u64) -> Result<(), String> {
        match routine {
            Routine::Purchase if self.enabled != enabled => {
                self.enabled = enabled;
                self.purchase_due = enabled.then_some(now);
            }
            Routine::Sale if self.sales_enabled() != enabled => {
                if enabled && !self.sales.active() {
                    return Err("Selecione Pokémon ou Loot antes de ligar o Auto de vendas.".into());
                }
                self.sales_enabled = Some(enabled);
                self.sale_due = enabled.then_some(now);
            }
            _ => {}
        }
        Ok(())
    }

    fn stop_auto(&mut self, routine: Routine) {
        match routine {
            Routine::Purchase => {
                self.enabled = false;
                self.purchase_due = None;
            }
            Routine::Sale => {
                self.sales_enabled = Some(false);
                self.sale_due = None;
            }
        }
    }

    fn finished(
        &mut self,
        started: Self,
        now: u64,
        job: Job,
        failed: Option<Routine>,
        unconfirmed: bool,
        retry: bool,
    ) {
        if job.auto_routine().is_none() {
            let checked = match job {
                Job::Inspect => Some(Review::Purchase),
                Job::SalePreview => Some(Review::Sale),
                _ => None,
            };
            if failed.is_none() && checked.is_some() && self.review == checked {
                self.review = None;
                self.paused = false;
                self.resume(now);
            }
            return;
        }

        self.review = failed.filter(|_| unconfirmed).map(Review::from);
        self.paused = self.review.is_some();
        if let Some(routine) = failed {
            if retry && !unconfirmed {
                match routine {
                    Routine::Purchase if self.enabled && self.purchase_due == started.purchase_due => {
                        self.purchase_due = Some(now + AUTO_RETRY_DELAY);
                    }
                    Routine::Sale if self.runs_sales() && self.sale_due == started.sale_due => {
                        self.sale_due = Some(now + AUTO_RETRY_DELAY);
                    }
                    _ => {}
                }
            } else {
                self.stop_auto(routine);
            }
        }
        if matches!(job, Job::Sale | Job::SaleAndRefill)
            && failed != Some(Routine::Sale)
            && self.runs_sales()
            && self.sale_due == started.sale_due
        {
            self.sale_due = Some(now + self.sales_interval().as_secs());
        }
        if matches!(job, Job::Refill | Job::SaleAndRefill)
            && failed.is_none()
            && self.enabled
            && self.purchase_due == started.purchase_due
        {
            self.purchase_due = Some(now + self.prefs.interval().as_secs());
        }
    }

    fn review_instruction(self) -> &'static str {
        match self.review {
            Some(Review::Purchase) => {
                "Confira o resultado no jogo e use Checar em Compras antes de reativar."
            }
            Some(Review::Sale) => {
                "Confira o resultado no jogo e use Checar em Vendas antes de reativar."
            }
            Some(Review::LegacyUnknown) | None => {
                "Confira o resultado da rodada antes de reativar."
            }
        }
    }

    fn update_schedule(&mut self, previous: Self, now: u64) {
        if !self.enabled {
            self.purchase_due = None;
        } else if self.prefs != previous.prefs {
            self.purchase_due = Some(now + self.prefs.interval().as_secs());
        }
        if !self.runs_sales() {
            self.sale_due = None;
        } else if self.sales != previous.sales || self.sales_hours() != previous.sales_hours() {
            self.sale_due = Some(now + self.sales_interval().as_secs());
        }
        if !self.enabled
            && !self.sales_enabled()
            && matches!(self.review, None | Some(Review::LegacyUnknown))
        {
            self.review = None;
            self.paused = false;
        }
    }

    fn reconnect(&mut self, now: u64) {
        if self.paused {
            let previous = (self.enabled, self.sales_enabled());
            let review = *self.review.get_or_insert_with(|| match previous {
                (true, false) => Review::Purchase,
                (false, true) => Review::Sale,
                _ => Review::LegacyUnknown,
            });
            match review {
                Review::Purchase => self.stop_auto(Routine::Purchase),
                Review::Sale => self.stop_auto(Routine::Sale),
                Review::LegacyUnknown => {}
            }
        }
        self.resume(now);
    }

    fn resume(&mut self, now: u64) {
        if self.paused {
            return;
        }
        if self.enabled && self.purchase_due.is_none_or(|due| due <= now) {
            self.purchase_due = Some(now + self.prefs.interval().as_secs());
        }
        if self.runs_sales() && self.sale_due.is_none_or(|due| due <= now) {
            self.sale_due = Some(now + self.sales_interval().as_secs());
        }
    }

    fn scheduled(self, now: u64) -> Option<Job> {
        if self.paused {
            return None;
        }
        match (
            self.runs_sales() && self.sale_due.is_some_and(|due| due <= now),
            self.enabled && self.purchase_due.is_some_and(|due| due <= now),
        ) {
            (true, true) => Some(Job::SaleAndRefill),
            (true, false) => Some(Job::Sale),
            (false, true) => Some(Job::Refill),
            (false, false) => None,
        }
    }

    fn next(self) -> Option<u64> {
        if self.paused {
            return None;
        }
        self.sale_due
            .filter(|_| self.runs_sales())
            .into_iter()
            .chain(self.purchase_due.filter(|_| self.enabled))
            .min()
    }

    fn publish(self, status: &mut Status) {
        status.next = self.next();
        status.purchase_next = self.purchase_due.filter(|_| self.enabled && !self.paused);
        status.sale_next = self.sale_due.filter(|_| self.runs_sales() && !self.paused);
        status.paused = self.paused && !status.busy;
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

    fn normalized(mut self) -> Self {
        self.shiny = true;
        self.minimum_iv[2..].fill(None);
        self
    }

    fn validate_drawer_change(self) -> Result<Self, &'static str> {
        if self.minimum_iv.iter().flatten().any(|&value| value > 100) {
            return Err("O IV mínimo deve estar entre 0 e 100.");
        }
        if self.minimum_iv[2..].iter().any(Option::is_some) {
            return Err("Escolha um IV mínimo para T1 ou T2.");
        }
        Ok(self.normalized())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    pub connected: bool,
    pub busy: bool,
    pub paused: bool,
    pub failed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure_notice: Option<FailureNotice>,
    pub message: String,
    pub next: Option<u64>,
    pub purchase_next: Option<u64>,
    pub sale_next: Option<u64>,
    pub character: Option<String>,
    session: Option<String>,
    pub email: Option<String>,
    pub level: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub quotes: BTreeMap<String, ItemStock>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    results: Vec<ToastEvent>,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            connected: false,
            busy: false,
            paused: false,
            failed: false,
            failure_notice: None,
            message: "Extensão desconectada".into(),
            next: None,
            purchase_next: None,
            sale_next: None,
            character: None,
            session: None,
            email: None,
            level: None,
            avatar: None,
            quotes: BTreeMap::new(),
            results: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ToastVariant {
    Success,
    Partial,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ToastEvent {
    id: u64,
    #[serde(flatten)]
    toast: ToastDraft,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ToastDraft {
    variant: ToastVariant,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
}

#[derive(Debug)]
struct OperationResult {
    message: String,
    toast: Option<ToastDraft>,
}

impl std::fmt::Display for OperationResult {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

fn publish_results(status: &mut Status, drafts: Vec<ToastDraft>) {
    let mut id = status.results.last().map_or(0, |event| event.id);
    for toast in drafts {
        id += 1;
        status.results.push(ToastEvent { id, toast });
    }
    if status.results.len() > 16 {
        status.results.drain(..status.results.len() - 16);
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

fn lock_control(dir: &Path) -> io::Result<fs::File> {
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("identidades-controle.lock"))?;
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
    let status = load_status(dir, account);
    let character = status.character.ok_or("A conta está desconectada.")?;
    let session = status.session.ok_or("A conta está desconectada.")?;
    let path = test_file(dir, account);
    let test = TestPurchase {
        item,
        stock,
        max_total,
        expires: UNIX_EPOCH.elapsed().map_err(|e| e.to_string())?.as_secs() + 90,
    };
    edit_control(dir, account, &character, |control| {
        if !status.connected || status.busy || control.paused || control.enabled || path.exists() {
            return Err("A conta precisa estar conectada, livre e com Auto desligado.".into());
        }
        item.set_target(&mut control.prefs, stock + 1);
        Ok(())
    })?;
    atomic_write(
        &path,
        &json!({"character": character, "session": session, "test": test}),
    )
    .map_err(|e| e.to_string())?;
    println!(
        "Conta {account} · teste de uma {}, meta {} e teto ₽{max_total}.",
        item.name(),
        stock + 1
    );
    Ok(())
}

fn claim_test(
    dir: &Path,
    account: u8,
    character: &str,
    session: &str,
) -> io::Result<Option<TestPurchase>> {
    let path = test_file(dir, account);
    match fs::read(&path) {
        Ok(bytes) => {
            // Consume the request before sending any browser action, including after a reconnect.
            fs::remove_file(&path)?;
            let request: Value = serde_json::from_slice(&bytes)?;
            if request["character"] != character || request["session"] != session {
                return Ok(None);
            }
            Ok(Some(serde_json::from_value(request["test"].clone())?))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn read_controls(dir: &Path) -> io::Result<BTreeMap<String, Control>> {
    match fs::read(dir.join("identidades.json")) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(error),
    }
}

fn control_for(dir: &Path, account: u8, saved: Option<&Control>) -> Control {
    let mut control = saved.copied().unwrap_or_else(|| Control {
        drawer_left: read::<Control>(&control_file(dir, account)).drawer_left,
        ..Control::default()
    });
    control.prefs = control.prefs.normalized();
    control.sales = control.sales.normalized();
    control.sales_enabled = Some(saved.is_some() && control.sales_enabled());
    control.sales_hours = Some(control.sales_hours());
    control
}

fn edit_control<T>(
    dir: &Path,
    account: u8,
    character: &str,
    edit: impl FnOnce(&mut Control) -> Result<T, String>,
) -> Result<(Control, T), String> {
    let _lock = lock_control(dir).map_err(|e| e.to_string())?;
    let mut controls = read_controls(dir).map_err(|e| e.to_string())?;
    let original = control_for(dir, account, controls.get(character));
    let mut control = original;
    let result = edit(&mut control)?;
    if control != original {
        controls.insert(character.to_owned(), control);
        atomic_write(&dir.join("identidades.json"), &controls).map_err(|e| e.to_string())?;
    }
    Ok((control, result))
}

pub fn load_status(dir: &Path, account: u8) -> Status {
    read(&status_file(dir, account))
}

#[cfg(feature = "toolbar")]
pub(crate) fn load_control(dir: &Path, account: u8, status: &Status) -> io::Result<Control> {
    let Some(character) = status.character.as_deref().filter(|_| status.connected) else {
        return Ok(Control::default());
    };
    Ok(control_for(
        dir,
        account,
        read_controls(dir)?.get(character),
    ))
}

fn vote_file(dir: &Path, account: u8) -> PathBuf {
    dir.join(format!("conta-{account}-voto.json"))
}

#[cfg(feature = "toolbar")]
pub(crate) fn open_topidle(dir: &Path, account: u8) -> io::Result<()> {
    let _admission = chrome_update::admit(dir)?;
    let _lock = lock_control(dir)?;
    let status = load_status(dir, account);
    let session = status
        .session
        .filter(|_| status.connected && !status.busy)
        .ok_or_else(|| {
            io::Error::other("A conta precisa estar no jogo e disponível para votar.")
        })?;
    atomic_write(&vote_file(dir, account), &session)
}

fn claim_vote(dir: &Path, account: u8, session: &str) -> io::Result<bool> {
    let path = vote_file(dir, account);
    match fs::read(&path) {
        Ok(bytes) => {
            fs::remove_file(&path)?;
            Ok(serde_json::from_slice::<String>(&bytes)? == session)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum DrawerRequest {
    State {},
    Set { field: DrawerField, value: Value },
    Auto { routine: Routine, enabled: bool },
    Inspect {},
    Sales { settings: Sales },
    SalePreview {},
    Asset { name: DrawerAsset },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Routine {
    Purchase,
    Sale,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Review {
    Purchase,
    Sale,
    LegacyUnknown,
}

impl From<Routine> for Review {
    fn from(routine: Routine) -> Self {
        match routine {
            Routine::Purchase => Self::Purchase,
            Routine::Sale => Self::Sale,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum FailureNotice {
    Purchase,
    PurchaseReview,
    Sale,
    SaleReview,
}

impl FailureNotice {
    fn for_routine(routine: Routine, review: Option<Review>) -> Self {
        match (routine, review) {
            (Routine::Purchase, Some(Review::Purchase)) => Self::PurchaseReview,
            (Routine::Sale, Some(Review::Sale)) => Self::SaleReview,
            (Routine::Purchase, _) => Self::Purchase,
            (Routine::Sale, _) => Self::Sale,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Purchase => "Compra não concluída",
            Self::PurchaseReview => "Compra sem confirmação",
            Self::Sale => "Venda não concluída",
            Self::SaleReview => "Venda sem confirmação",
        }
    }

    fn diagnostic(self, checkout_failed: bool) -> Diagnostic {
        match self {
            Self::Purchase | Self::PurchaseReview if checkout_failed => {
                Diagnostic::PurchaseCheckout
            }
            Self::Purchase => Diagnostic::Purchase,
            Self::PurchaseReview => Diagnostic::PurchaseReceipt,
            Self::Sale => Diagnostic::Sale,
            Self::SaleReview => Diagnostic::SaleReceipt,
        }
    }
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

fn drawer_request(
    dir: &Path,
    account: u8,
    request: DrawerRequest,
    character: Option<&str>,
    session: Option<&str>,
    live_session: &str,
    manual: &mut Option<Job>,
) -> Result<Value, String> {
    if let DrawerRequest::Asset { name } = request {
        return name
            .read(&dir.with_file_name("visor"))
            .map_err(|_| "Recurso visual indisponível.".into());
    }
    let status = load_status(dir, account);
    let connected = character.is_some()
        && status.connected
        && status.character.as_deref() == character
        && status.session.as_deref() == Some(live_session);
    let control = if matches!(request, DrawerRequest::State {}) {
        let controls = read_controls(dir).map_err(|e| e.to_string())?;
        control_for(
            dir,
            account,
            character
                .filter(|_| connected)
                .and_then(|key| controls.get(key)),
        )
    } else {
        let character = character
            .filter(|_| connected && session == Some(live_session))
            .ok_or("A conta mudou ou está desconectada. Abra os controles novamente.")?;
        let _admission = chrome_update::admit(dir).map_err(|e| e.to_string())?;
        let (control, message) = edit_control(dir, account, character, |control| {
            let previous = *control;
            let protection = matches!(request, DrawerRequest::Sales { .. });
            let now = epoch_seconds();
            match request {
                DrawerRequest::Set { field, value } => field.set(control, value)?,
                DrawerRequest::Auto { routine, enabled } => {
                    let already_enabled = match routine {
                        Routine::Purchase => control.enabled,
                        Routine::Sale => control.sales_enabled(),
                    };
                    if already_enabled == enabled {
                        return Ok(None);
                    }
                    if enabled && (control.paused || identity_busy(dir, character)) {
                        return Err(
                            "Confira a rodada em andamento ou pausada antes de ligar o Auto."
                                .into(),
                        );
                    }
                    control.set_auto(routine, enabled, now)?;
                }
                DrawerRequest::Inspect {} => *manual = Some(Job::Inspect),
                DrawerRequest::SalePreview {} => *manual = Some(Job::SalePreview),
                DrawerRequest::Sales { settings } => {
                    control.sales = settings.validate_drawer_change()?;
                }
                DrawerRequest::State {} | DrawerRequest::Asset { .. } => unreachable!(),
            }
            control.update_schedule(previous, now);
            let message = if *control == previous {
                None
            } else if protection {
                Some("Regras de proteção e vendas atualizadas.".to_owned())
            } else if control.drawer_left != previous.drawer_left {
                Some(format!(
                    "Gaveta movida para a {}.",
                    if control.drawer_left {
                        "esquerda"
                    } else {
                        "direita"
                    }
                ))
            } else {
                let switch = |enabled| if enabled { "ligado" } else { "desligado" };
                let goals = control
                    .prefs
                    .items()
                    .map(|(name, quantity)| format!("{name} até {}", localized(quantity)))
                    .collect::<Vec<_>>()
                    .join(" · ");
                Some(format!(
                    "Auto de Compras {} ({} h) · {goals} · Auto de Vendas {} ({} h)",
                    switch(control.enabled),
                    control.prefs.hours,
                    switch(control.runs_sales()),
                    control.sales_hours()
                ))
            };
            Ok(message)
        })?;
        if let Some(message) = message {
            activity(dir, account, "info", "Configuração", &message);
        }
        control
    };
    Ok(json!({
        "account": account, "character": character.filter(|_| connected),
        "session": connected.then_some(live_session),
        "prefs": control.prefs, "enabled": control.enabled, "sales": control.sales,
        "sales_enabled": control.sales_enabled(), "sales_hours": control.sales_hours(),
        "drawer_left": control.drawer_left, "connected": connected, "busy": connected && status.busy,
        "paused": connected && control.paused && !status.busy, "failed": connected && status.failed,
        "failure_notice": if connected { status.failure_notice } else { None },
        "message": if connected { status.message } else { "Conta desconectada".into() },
        "results": if connected { status.results } else { Vec::new() },
        "next": connected.then(|| control.next()).flatten()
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

fn click_inside_hub(
    dir: &Path,
    account: u8,
    point: Value,
    authorize: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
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
    authorize()?;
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

#[derive(Clone, Deserialize)]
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

#[derive(Default)]
struct LiveIdentity {
    revision: u64,
    profile: Option<AccountIdentity>,
    manual: Option<Job>,
}

impl LiveIdentity {
    fn character(&self) -> Option<&str> {
        self.profile.as_ref()?.character.as_deref()
    }

    fn session(&self) -> String {
        format!("{}:{}", std::process::id(), self.revision)
    }

    fn require_revision(&self, revision: u64) -> Result<(), String> {
        if self.revision == revision && self.character().is_some() {
            Ok(())
        } else {
            Err("A conta mudou ou foi desconectada durante a rodada.".into())
        }
    }

    fn update(&mut self, profile: AccountIdentity) {
        if self.character() != profile.character.as_deref() {
            self.revision += 1;
            self.manual = None;
        }
        self.profile = Some(profile);
    }
}

struct Bridge<'a, W> {
    identity: &'a Mutex<LiveIdentity>,
    revision: u64,
    character: String,
    output: W,
    replies: Receiver<Reply>,
    sequence: u64,
    #[cfg(feature = "dev-logs")]
    failure: Option<(&'static str, &'static str)>,
    #[cfg(feature = "dev-logs")]
    last_stage: Option<&'static str>,
}

impl<W: Write> Bridge<'_, W> {
    fn require_identity(&self) -> Result<(), String> {
        self.identity
            .lock()
            .map_err(|e| e.to_string())?
            .require_revision(self.revision)
    }

    fn send(&mut self, mut request: Value) -> Result<Value, String> {
        request["origin"] = json!(GAME);
        let result = self.exchange(&request);
        #[cfg(feature = "dev-logs")]
        if let Some(stage) = automation_stage(&request) {
            if request["action"] != "leave"
                && !matches!(request["phase"].as_str(), Some("pc_cleanup" | "pc_closed"))
            {
                self.last_stage = Some(stage);
            }
            if self.failure.is_none()
                && let Err(error) = &result
            {
                let reason = screen_failure(error)
                    .or_else(|| automation_failure(error))
                    .unwrap_or("Falha da ponte sem motivo reconhecido");
                self.failure = Some((stage, reason));
            }
        }
        result
    }

    fn exchange(&mut self, request: &Value) -> Result<Value, String> {
        self.require_identity()?;
        self.sequence += 1;
        let id = self.sequence;
        write_frame(
            &mut self.output,
            &json!({"id": id, "character": self.character, "request": request}),
        )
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
                self.require_identity()?;
                return response.ok.ok_or_else(|| {
                    response
                        .error
                        .unwrap_or_else(|| "A loja não retornou um resultado.".into())
                });
            }
        }
    }
}

#[derive(Default)]
struct MarketVisit {
    resume: Value,
    return_to: Value,
    pending: Value,
}

fn shop_action(
    bridge: &mut Bridge<'_, impl Write>,
    dir: &Path,
    account: u8,
    visit: &mut MarketVisit,
    can_buy: &impl Fn() -> bool,
    unconfirmed: &Cell<bool>,
    mut request: Value,
) -> Result<Value, String> {
    let identity = bridge.identity;
    let revision = bridge.revision;
    let authorize = || {
        identity
            .lock()
            .map_err(|e| e.to_string())?
            .require_revision(revision)
    };
    if matches!(request["action"].as_str(), Some("open" | "reopen")) {
        let temporary = request["action"] == "reopen";
        request["action"] = json!("open");
        let mut resume = Value::Null;
        let reply = open_shop(
            request,
            &mut resume,
            |request| bridge.send(request),
            |pointer| click_inside_hub(dir, account, pointer, authorize),
        )?;
        if !temporary {
            *visit = MarketVisit {
                resume,
                return_to: reply["return_to"].clone(),
                pending: Value::Null,
            };
        }
        return Ok(reply);
    }
    if request["action"] == "leave" {
        request["desktop"] = json!("locate");
        request["resume"] = visit.resume.clone();
        request["return_to"] = visit.return_to.clone();
        if !visit.pending.is_null() {
            request["pending"] = visit.pending.clone();
        }
        leave_shop(
            request,
            |request| bridge.send(request),
            |pointer| click_inside_hub(dir, account, pointer, authorize),
        )?;
        visit.pending = Value::Null;
        return Ok(json!({}));
    }
    if request["action"] != "buy" {
        return Err("Ação da loja desconhecida.".into());
    }
    let phases = ["item", "cart", "confirm", "receipt"];
    (|| {
        let mut cart_quantity = None;
        for (index, phase) in phases.iter().enumerate() {
            request["desktop"] = json!(phase);
            let mut reply = bridge.send(request.clone())?;
            if *phase == "cart"
                && let Some(quantity) = reply.get("quantity")
            {
                let requested = request["quantity"]
                    .as_u64()
                    .filter(|&quantity| quantity > 0)
                    .ok_or("Quantidade de compra inválida.")?;
                let quantity = quantity
                    .as_u64()
                    .filter(|&quantity| quantity <= requested)
                    .ok_or("O limite de compra retornado pela loja é inválido.")?;
                if quantity == 0 && reply.get("pointer").is_none() {
                    return Ok(json!({"stock": request["before"], "quantity": 0}));
                }
                if quantity == 0 || reply.get("pointer").is_none() {
                    return Err("A loja não confirmou a quantidade antes do clique.".into());
                }
                if quantity < requested {
                    let total = request["total"]
                        .as_u64()
                        .ok_or("Valor de compra inválido.")?;
                    request["quantity"] = json!(quantity);
                    request["total"] = json!(total / requested * quantity);
                }
                cart_quantity = Some(quantity);
            }
            if let Some(pointer) = reply
                .as_object_mut()
                .and_then(|data| data.remove("pointer"))
            {
                if index + 1 == phases.len() {
                    return Err("O painel pediu um clique fora da etapa esperada.".into());
                }
                if *phase == "confirm" {
                    // A validated, separate confirmation proves the cart has not submitted.
                    unconfirmed.set(false);
                }
                click_inside_hub(dir, account, pointer, || {
                    authorize()?;
                    if !can_buy() {
                        return Err(
                            "A reposição foi interrompida por uma alteração na configuração."
                                .into(),
                        );
                    }
                    // The cart can finalize a purchase without another confirmation.
                    if index >= 1 {
                        unconfirmed.set(true);
                        if *phase == "cart" {
                            visit.pending = json!({
                                "name":request["name"],
                                "quantity":request["quantity"],
                                "total":request["total"],
                                "origin":GAME
                            });
                        } else {
                            visit.pending = Value::Null;
                        }
                    }
                    Ok(())
                })?;
            } else if !phases
                .get(index + 1)
                .is_some_and(|next| reply["advance"].as_str() == Some(*next))
            {
                if reply.get("stock").is_some() {
                    visit.pending = Value::Null;
                }
                if let Some(fields) = reply.as_object_mut() {
                    fields.remove("quantity");
                    if let Some(quantity) = cart_quantity {
                        fields.insert("quantity".into(), json!(quantity));
                    }
                }
                return Ok(reply);
            }
        }
        Err("A loja não confirmou o resultado da operação.".into())
    })()
}

fn after_market<T: std::fmt::Display>(
    result: Result<T, String>,
    restored: Result<(), String>,
) -> Result<T, String> {
    match (result, restored) {
        (result, Ok(())) => result,
        (Ok(message), Err(restore)) => {
            Err(format!("{message} · Falha ao voltar ao jogo: {restore}"))
        }
        (Err(message), Err(restore)) => {
            Err(format!("{message} · Falha ao voltar ao jogo: {restore}"))
        }
    }
}

fn open_shop(
    mut request: Value,
    resume: &mut Value,
    mut send: impl FnMut(Value) -> Result<Value, String>,
    mut click: impl FnMut(Value) -> Result<(), String>,
) -> Result<Value, String> {
    *resume = Value::Null;
    request["desktop"] = json!("locate");
    let mut located = send(request.clone())?;
    if let Some(close) = located.get("close_panel") {
        click(close.clone())?;
        request["desktop"] = json!("locate_after_panel_close");
        located = send(request.clone())?;
    }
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
    let mut return_to = Value::Null;
    let stock = (|| {
        let observed = send(request.clone())?;
        return_to = observed["return_to"].clone();
        if !resume.is_null() && return_to.is_null() {
            return Err("O retorno original do Poké Mart não foi identificado.".into());
        }
        if request["items"].as_array().is_some_and(Vec::is_empty) {
            return Ok(json!({"opened": opened, "return_to": return_to, "stock": {}}));
        }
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
        Err(error) if opened || !return_to.is_null() => {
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
    if let Some(fields) = request.as_object_mut() {
        fields.remove("pending");
    }
    request["desktop"] = json!("after_close");
    let back = send(request.clone())?;
    if let Some(pointer) = back.get("pointer") {
        click(pointer.clone())?;
        request["desktop"] = json!("verify");
        send(request)?;
    } else if (!request["resume"].is_null() || !request["return_to"].is_null())
        && back["restored"] != true
    {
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
    quantity: Option<u32>,
}

const LIMITED_AT_CHECKOUT: &str = "Reposição limitada pelo saldo disponível";

fn run_cycle(
    prefs: Preferences,
    refill: bool,
    mut ask: impl FnMut(Value) -> Result<Value, String>,
    can_buy: impl Fn() -> bool,
    mut record_purchase: impl FnMut(OrderEntry),
) -> Result<OperationResult, String> {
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
    let result = (|| {
        let mut plans = Vec::with_capacity(items.len());
        let mut total_requested = 0_u128;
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
            if let Some(plan) = &plan {
                total_requested += u128::from(plan.total);
            }
            plans.push((name, target, item, plan));
        }
        let balance = if total_requested > 0 {
            mart.balance
                .ok_or("O Poké Mart não mostrou o saldo disponível.")?
        } else {
            0
        };
        let partial = u128::from(balance) < total_requested;
        if partial {
            let item_count = plans
                .iter()
                .filter(|(_, _, _, plan)| plan.is_some())
                .count() as u64;
            let item_budget = balance / item_count;
            for (_, _, item, plan) in &mut plans {
                if let Some(order) = plan.take() {
                    *plan = limit_order_to_budget(order, item.price, item_budget);
                }
            }
        }
        let mut results = Vec::new();
        let mut limited_at_checkout = false;
        let mut confirmed = false;
        let mut receipts_validated = true;
        if partial {
            results.push("Saldo insuficiente para completar a compra".into());
        } else if !refill && let Some(balance) = mart.balance {
            results.push(format!("Saldo: ₽{balance}"));
        }
        for (name, target, item, plan) in plans {
            let quantity = plan.map_or(0, |plan| plan.quantity);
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
                let received: Purchase = serde_json::from_value(response).map_err(|_| {
                    failure("O estoque após a compra não pôde ser validado.".into())
                })?;
                receipts_validated &= received.quantity.is_some();
                let purchased = received.quantity.unwrap_or(quantity);
                if purchased > quantity || item.stock.checked_add(purchased) != Some(received.stock)
                {
                    return Err(failure(
                        "O estoque após a compra não corresponde ao recibo.".into(),
                    ));
                }
                limited_at_checkout |= purchased < quantity;
                if purchased == 0 {
                    results.push(format!(
                        "{name}: {} (meta {}, sem saldo)",
                        localized(item.stock),
                        localized(target),
                    ));
                    continue;
                }
                confirmed = true;
                let total = u64::from(item.price) * u64::from(purchased);
                record_purchase(OrderEntry {
                    ts: 0,
                    kind: "compra".into(),
                    name: name.into(),
                    quantity: purchased,
                    amount: Some(total),
                    iv: None,
                    minimum_iv: None,
                    pokemon: None,
                    receipt: Some(ReceiptDetails {
                        stock_after: Some(received.stock),
                        ..Default::default()
                    }),
                });
                results.push(format!(
                    "{name}: +{} → {} (meta {}, ₽{total})",
                    localized(purchased),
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
        if limited_at_checkout && !partial {
            results.insert(0, LIMITED_AT_CHECKOUT.into());
        }
        let toast = (confirmed && receipts_validated).then(|| {
            let detail = if partial {
                Some("Saldo insuficiente para completar a compra")
            } else if limited_at_checkout {
                Some("Quantidade confirmada abaixo da meta")
            } else {
                None
            };
            let (variant, title) = if detail.is_some() {
                (ToastVariant::Partial, "Compra parcial")
            } else {
                (ToastVariant::Success, "Compra concluída")
            };
            ToastDraft {
                variant,
                title: title.into(),
                detail: detail.map(str::to_owned),
            }
        });
        Ok(OperationResult {
            message: results.join(" · "),
            toast,
        })
    })();
    if mart.opened
        || mart
            .return_to
            .as_ref()
            .is_some_and(|target| !target.is_null())
    {
        let restored = ask(json!({"action":"leave","return_to":mart.return_to})).map(|_| ());
        return after_market(result, restored);
    }
    result
}

fn run_sales(
    sales: Sales,
    preview: bool,
    unconfirmed: &Cell<bool>,
    mut ask: impl FnMut(Value) -> Result<Value, String>,
) -> Result<OperationResult, String> {
    let mart = ask(json!({"action":"open", "items":[]}))?;
    let opened = mart["opened"]
        .as_bool()
        .ok_or("Não foi possível verificar se o Poké Mart estava aberto.")?;
    let mut suspended = false;
    let mut pc_pending = false;
    let result = (|| {
        let mut messages = Vec::new();
        let mut sold = false;
        let mut complete = true;
        if preview || sales.pokemon {
            ask(json!({"action":"sale", "phase":"close_mart"}))?;
            suspended = true;
            ask(json!({"action":"sale", "phase":"pc_locate"}))?;
            pc_pending = true;
            let result = ask(json!({"action":"sale", "phase":"protect", "settings":sales}))?;
            let protection = result["message"]
                .as_str()
                .ok_or("A proteção não foi confirmada.")?
                .to_owned();
            messages.push(protection);
            let phase = if preview {
                "pokemon_preview"
            } else {
                "pokemon_prepare"
            };
            let selected = ask(json!({"action":"sale", "phase":phase}))?;
            let count = selected["count"]
                .as_u64()
                .ok_or("A seleção de Pokémon não foi confirmada.")?;
            if preview || count == 0 {
                messages.push(format!("{count} Pokémon elegíveis"));
            } else {
                ask(json!({"action":"sale", "phase":"pokemon_confirm"}))?;
                let mut result = ask(json!({"action":"sale", "phase":"pokemon_result"}))?;
                if result["special"] == true {
                    ask(json!({"action":"sale", "phase":"pokemon_special"}))?;
                    result = ask(json!({"action":"sale", "phase":"pokemon_result"}))?;
                }
                if result["partial"] == true {
                    return Err(format!(
                        "Venda parcial de Pokémon · {} vendidos por ₽{} · confira o PC antes de repetir.",
                        result["quantity"], result["amount"]
                    ));
                }
                messages.push(
                    result["message"]
                        .as_str()
                        .ok_or("Faltou conferir a venda de Pokémon.")?
                        .to_owned(),
                );
                sold = true;
                complete &= result["quantity"].as_u64() == Some(count);
                unconfirmed.set(false);
                if ask(json!({"action":"sale", "phase":"pc_collection"})).is_err() {
                    messages.push("O PC não confirmou a contagem após a venda".into());
                }
            }
            ask(json!({"action":"sale", "phase":"pc_cleanup"}))?;
            ask(json!({"action":"sale", "phase":"pc_closed"}))?;
            pc_pending = false;
        }
        if !preview && sales.loot {
            if suspended {
                let reopened = ask(json!({"action":"reopen", "items":[]}))?;
                if reopened["return_to"] != mart["return_to"] {
                    return Err("O retorno original do Poké Mart mudou.".into());
                }
                suspended = false;
            }
            ask(json!({"action":"sale", "phase":"sell_tab"}))?;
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
                let message = result["message"]
                    .as_str()
                    .ok_or("Faltou conferir a venda de loot.")?
                    .to_owned();
                sold = true;
                complete &= result["quantity"].as_u64() == Some(count) && result["partial"] != true;
                unconfirmed.set(false);
                message
            };
            messages.push(message);
        }
        Ok(OperationResult {
            message: messages.join(" · "),
            toast: (sold && complete).then(|| ToastDraft {
                variant: ToastVariant::Success,
                title: "Venda concluída".into(),
                detail: None,
            }),
        })
    })();
    let has_return_target = !mart["return_to"].is_null();
    if !opened && !has_return_target && !suspended {
        return result;
    }
    let restored = (|| {
        if pc_pending {
            ask(json!({"action":"sale", "phase":"pc_cleanup"}))?;
            ask(json!({"action":"sale", "phase":"pc_closed"}))?;
        }
        if opened || has_return_target {
            ask(json!({"action":"leave", "return_to":mart["return_to"]}))?;
        } else if suspended {
            let reopened = ask(json!({"action":"reopen", "items":[]}))?;
            if reopened["return_to"] != mart["return_to"] {
                return Err("O retorno original do Poké Mart mudou.".into());
            }
        }
        Ok(())
    })();
    after_market(result, restored)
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
    #[cfg(feature = "dev-logs")]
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

fn epoch_seconds() -> u64 {
    UNIX_EPOCH.elapsed().unwrap_or_default().as_secs()
}

fn identity_busy(dir: &Path, character: &str) -> bool {
    (1..=4).any(|slot| {
        let status = load_status(dir, slot);
        status.busy && status.character.as_deref() == Some(character)
    })
}

impl Job {
    fn auto_routine(self) -> Option<Routine> {
        match self {
            Self::Sale | Self::SaleAndRefill => Some(Routine::Sale),
            Self::Refill => Some(Routine::Purchase),
            _ => None,
        }
    }
}

#[cfg(feature = "dev-logs")]
impl Status {
    fn log_next(&self) -> String {
        let now = epoch_seconds();
        let delay = |due: Option<u64>| {
            due.map(|time| format!("em {} min", time.saturating_sub(now).div_ceil(60)))
                .unwrap_or_else(|| "sem agendamento".into())
        };
        if self.paused {
            "Automação pausada para conferir o resultado. Sem próximo agendamento.".into()
        } else {
            format!(
                "Compras {} · vendas {}.",
                delay(self.purchase_next),
                delay(self.sale_next)
            )
        }
    }
}

#[cfg(feature = "dev-logs")]
fn screen_failure(error: &str) -> Option<&'static str> {
    Some(match error {
        "A tela do jogo está cobrindo o controle esperado." => "Controle coberto",
        "O Resumo ou o Log está cobrindo os controles do jogo."
        | "O Resumo está cobrindo os controles do jogo." => "O Hub não liberou a entrada do jogo",
        "O aviso do jogo ainda está cobrindo a tela." => "Aviso persistente",
        "O jogo está com uma confirmação pendente." => "Confirmação pendente",
        "A tela do jogo tem um painel que precisa ser conferido." => "Painel aberto",
        "O painel do jogo não fechou com Escape."
        | "O painel do jogo continuou aberto após clicar em Fechar." => "Painel não fechou",
        "Uma interação mudou a tela durante a preparação." => "Tela mudou durante a preparação",
        "Deixe a aba do PokéAFK ativa para continuar." => "Aba do jogo inativa",
        "A página do jogo mudou durante o pedido."
        | "A página do jogo mudou. Envie o pedido novamente."
        | "A página do PokéAFK mudou antes do pedido."
        | "A página do PokéAFK mudou durante o pedido."
        | "A aba do PokéAFK mudou durante o pedido." => "Aba ou documento mudou",
        "A conta mudou ou está desconectada." => "Identidade diferente ou desconectada",
        "O controle esperado está indisponível." => "Controle indisponível",
        _ if error.starts_with("Controle de venda indisponível: ") => {
            "Controle de venda indisponível"
        }
        _ if error.starts_with("Outro elemento está cobrindo “") => "Controle coberto",
        _ => return None,
    })
}

#[cfg(feature = "dev-logs")]
fn automation_stage(request: &Value) -> Option<&'static str> {
    Some(match request["action"].as_str()? {
        "open" => match request["desktop"].as_str() {
            Some("buy_tab" | "stock") => "Estoque",
            _ => "Abrir Poké Mart",
        },
        "buy" => match request["desktop"].as_str() {
            Some("cart" | "confirm") => "Confirmar compra",
            Some("receipt") => "Conferir recibo da compra",
            _ => "Preparar compra",
        },
        "sale" => match request["phase"].as_str() {
            Some(
                "pc_locate" | "protect" | "pc_step" | "pc_closed" | "pc_cleanup" | "pc_collection",
            ) => "Conferir PC",
            Some("close_mart") => "Fechar Poké Mart",
            Some("pokemon_confirm" | "pokemon_special" | "loot_confirm") => "Confirmar venda",
            Some("pokemon_result" | "loot_result") => "Conferir recibo da venda",
            _ => "Preparar venda",
        },
        "leave" => "Voltar ao jogo",
        _ => return None,
    })
}

#[cfg(feature = "dev-logs")]
fn automation_failure(message: &str) -> Option<&'static str> {
    const PUBLIC_REASONS: &[&str] = &[
        CHECKOUT_DIAGNOSTIC,
        "A compra pode ter sido aceita, mas o recibo não apareceu.",
        "A confirmação pendente não corresponde a esta compra.",
        "A loja ainda está processando a operação.",
        "O PC ainda está processando a venda.",
        "Falha ao gravar no Resumo. Confira o resultado no jogo.",
        "Venda parcial de Pokémon",
        "A extensão foi desconectada.",
        "O painel não respondeu. Confira o resultado no jogo antes de repetir.",
        "O Resumo está cobrindo os controles do jogo.",
        "Feche a janela auxiliar do Chrome para continuar a consulta.",
        "O tamanho do painel mudou. Tente consultar novamente.",
        "O painel não localizou o Poké Mart.",
        "O controle de ida ao Poké Mart não está disponível.",
        "Conclua a operação aberta no Poké Mart antes de fechar.",
        "O Poké Mart ainda não está disponível.",
        "A saída da caça ou pesca no Poké Mart não foi confirmada.",
        "O retorno original do Poké Mart não foi identificado.",
        "O retorno original do Poké Mart mudou.",
        "Uma atividade já estava ativa antes do retorno.",
        "O retorno à atividade não foi confirmado.",
        "A loja não confirmou o resultado da operação.",
        "Compra enviada. O recibo não apareceu. Confira o estoque antes de repetir.",
        "O estoque, o preço ou a disponibilidade mudou.",
        "A leitura do estoque não pôde ser validada.",
        "Defina a meta de pelo menos um item.",
        "O Poké Mart não mostrou o saldo disponível.",
        "A proteção não foi confirmada.",
        "O PC não confirmou os filtros de proteção.",
        "A proteção do PC precisa ser verificada antes da seleção.",
        "O PC não mostrou o tier e o IV de todos os Pokémon.",
        "O Poké Mart não mostrou a aba da venda.",
        "O Poké Mart não mostrou a aba Comprar.",
        "A caixa, a equipe ou os favoritos mudaram durante a venda.",
        "A seleção do PC não corresponde ao lote esperado.",
        "O PC não confirmou o início da seleção.",
        "A contagem de Marcar filtrados difere do lote esperado.",
        "O PC não confirmou a quantidade selecionada por Marcar filtrados.",
        "O PC não confirmou o fim da seleção.",
        "O PC não confirmou a quantidade e o valor da venda.",
        "O PC não confirmou toda a venda. Confira o resultado antes de repetir.",
        "O jogo não confirmou todos os favoritos.",
        "Já há uma seleção ou confirmação aberta no PC.",
        "O PC repetiu uma página.",
        "A caixa do PC mudou durante a leitura.",
        "A cobertura da caixa do PC mudou durante a paginação.",
        "O total da caixa do PC mudou durante a leitura.",
        "A equipe mudou durante a leitura do PC.",
        "A página do PC mudou antes de favoritar.",
        "A página do PC mudou ao confirmar os favoritos.",
        "A página do PC mudou após a verificação dos favoritos.",
        "A seleção de favoritos do PC mudou antes de salvar.",
        "O controle da próxima página do PC não estabilizou.",
        "O PC não mostrou uma página legível e estável.",
        "O jogo não confirmou todas as estrelas.",
        "A seleção de Pokémon não foi confirmada.",
        "Faltou conferir a venda de Pokémon.",
        "A cotação do loot não foi confirmada.",
        "Faltou conferir a venda de loot.",
        "A configuração de vendas mudou durante o ciclo.",
        "O estoque ou preço mudou. A compra de teste foi interrompida.",
        "A cotação do estoque não pôde ser validada.",
        "Compra de teste não realizada",
        "Falha ao voltar ao jogo",
    ];
    PUBLIC_REASONS
        .iter()
        .copied()
        .find(|reason| message.contains(reason))
}

fn serve_bridge(
    dir: &Path,
    account: u8,
    bridge: &mut Bridge<'_, impl Write>,
) -> Result<(), String> {
    let path = status_file(dir, account);
    let mut status = Status::default();
    atomic_write(&path, &status).map_err(|e| e.to_string())?;
    if chrome_dashboard::begin(dir, account).is_err() {
        activity(
            dir,
            account,
            "erro",
            "Resumo",
            "Falha ao iniciar o histórico.",
        );
    }
    activity(dir, account, "info", "Extensão", "Extensão conectada.");
    loop {
        let before = status.clone();
        let (revision, session, profile) = {
            let live = bridge.identity.lock().map_err(|e| e.to_string())?;
            (live.revision, live.session(), live.profile.clone())
        };
        let character = profile
            .as_ref()
            .and_then(|profile| profile.character.as_deref());
        let changed = status.session.as_deref() != Some(&session);
        if changed {
            status = Status {
                connected: character.is_some(),
                session: Some(session.clone()),
                message: if character.is_some() {
                    "Pronto para consultar".into()
                } else {
                    "Conta desconectada".into()
                },
                ..Status::default()
            };
        }
        let mut admission = None;
        let mut intervals = None;
        let work = if let Some(profile) = profile
            && let Some(character) = profile.character
        {
            status.character = Some(character.clone());
            status.email = profile.email;
            status.avatar = profile.avatar;
            status.level = profile.level;
            bridge.revision = revision;
            bridge.character.clone_from(&character);
            if changed {
                edit_control(dir, account, &character, |control| {
                    if !(1..=4).filter(|slot| *slot != account).any(|slot| {
                        let other = load_status(dir, slot);
                        other.connected && other.character.as_deref() == Some(&character)
                    }) {
                        control.reconnect(epoch_seconds());
                    }
                    Ok(())
                })?;
                atomic_write(&path, &status).map_err(|e| e.to_string())?;
            }
            admission = chrome_update::try_job(dir).map_err(|e| e.to_string())?;
            let (control, (test, job)) = {
                let mut live = bridge.identity.lock().map_err(|e| e.to_string())?;
                edit_control(dir, account, &character, |control| {
                    if admission.is_none() || live.revision != revision {
                        return Ok((None, None));
                    }
                    let scheduled = control.scheduled(epoch_seconds());
                    let has_test = test_file(dir, account).exists();
                    let has_vote = vote_file(dir, account).exists();
                    if (scheduled.is_none() && live.manual.is_none() && !has_test && !has_vote)
                        || identity_busy(dir, &character)
                    {
                        return Ok((None, None));
                    }
                    let test = claim_test(dir, account, &character, &session)
                        .map_err(|e| e.to_string())?
                        .filter(|test| !control.paused && test.allowed(*control));
                    let mut job = test.map(|_| Job::TestPurchase).or(live.manual.take());
                    if job.is_none()
                        && has_vote
                        && claim_vote(dir, account, &session).map_err(|e| e.to_string())?
                    {
                        job = Some(Job::Vote);
                    }
                    let job = job.or(scheduled);
                    if let Some(job) = job {
                        if let Some(routine) = job.auto_routine() {
                            // An interrupted round must keep its identity and routine blocked.
                            control.paused = true;
                            control.review = Some(routine.into());
                        }
                        status.busy = true;
                        atomic_write(&path, &status).map_err(|e| e.to_string())?;
                    }
                    Ok((test, job))
                })?
            };
            intervals = Some((control.prefs.hours, control.sales_hours()));
            control.publish(&mut status);
            if changed && status.paused {
                status.message = control.review_instruction().into();
                activity(dir, account, "aviso", "Automação", &status.message);
            }
            job.map(|job| (character, control, test, job))
        } else {
            None
        };
        let ran_job = work.is_some();
        if let Some((character, control, test, job)) = work {
            status.busy = true;
            status.failed = false;
            status.failure_notice = None;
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
            #[cfg(feature = "dev-logs")]
            let log_run = chrome_activity::AutomationRun::new(status.character.as_deref());
            #[cfg(feature = "dev-logs")]
            {
                bridge.failure = None;
                bridge.last_stage = None;
            }
            #[cfg(feature = "dev-logs")]
            log_run.emit(
                dir,
                account,
                "info",
                "automacao.inicio",
                &format!("{} · {}", job.name(), status.message),
            );
            let mut visit = MarketVisit::default();
            let unconfirmed = Cell::new(false);
            let history_error = Cell::new(false);
            let confirmed_transaction = Cell::new(false);
            let mut current_routine = None;
            let can_buy = || {
                let Ok(controls) = read_controls(dir) else {
                    return false;
                };
                let current = control_for(dir, account, controls.get(&character));
                match test {
                    Some(test) => test.allowed(current),
                    None => current.enabled && current.prefs == control.prefs,
                }
            };
            let sales_unchanged = || {
                let Ok(controls) = read_controls(dir) else {
                    return false;
                };
                let current = control_for(dir, account, controls.get(&character));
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
            let mut pending_toasts = Vec::new();
            #[cfg(feature = "dev-logs")]
            let mut bought_items = false;
            let mut answer = if job == Job::Vote {
                (|| {
                    let menu = bridge.send(json!({"action":"vote", "desktop":"menu"}))?;
                    if menu["ready"] != true {
                        if !menu["pointer"].is_null() {
                            click_inside_hub(dir, account, menu["pointer"].clone(), || {
                                bridge.require_identity()
                            })?;
                        }
                        let entry = bridge.send(json!({"action":"vote", "desktop":"open"}))?;
                        if entry["ready"] != true {
                            click_inside_hub(dir, account, entry["pointer"].clone(), || {
                                bridge.require_identity()
                            })?;
                        }
                    }
                    bridge.send(json!({"action":"vote", "desktop":"verify"}))?;
                    Ok("Tela do TopIdle aberta para confirmação no jogo.".to_owned())
                })()
            } else {
                let mut perform = |stage| match stage {
                    CycleStage::Sales => {
                        let mut prepared_roster = Vec::new();
                        let mut prepared_ids = HashSet::new();
                        let mut prepared_count = None;
                        let mut prepared_amount = None;
                        let mut ask = |bridge: &mut Bridge<'_, _>, request: Value| {
                            if request["action"] == "sale" {
                                let phase = request["phase"].as_str().unwrap_or_default();
                                if phase == "pokemon_prepare"
                                    && (prepared_count.is_some() || !prepared_roster.is_empty())
                                {
                                    return Err("O PC repetiu a preparação do mesmo lote.".into());
                                }
                                let cleanup = matches!(phase, "pc_cleanup" | "pc_closed");
                                if !cleanup && !sales_unchanged() {
                                    return Err(
                                        "A configuração de vendas mudou durante o ciclo.".into()
                                    );
                                }
                                let optional_click =
                                    matches!(phase, "pokemon_prepare" | "loot_prepare");
                                let required_click = matches!(
                                    phase,
                                    "close_mart"
                                        | "pc_locate"
                                        | "sell_tab"
                                        | "loot_tab"
                                        | "pokemon_confirm"
                                        | "pokemon_special"
                                        | "loot_confirm"
                                );
                                let mut result = bridge.send(request.clone())?;
                                if matches!(
                                    phase,
                                    "protect"
                                        | "pc_collection"
                                        | "pokemon_preview"
                                        | "pokemon_prepare"
                                ) {
                                    for _ in 0..6_000 {
                                        let progress = match phase {
                                            "protect"
                                                if result["favorites"].is_array()
                                                    && !result["message"].is_string() =>
                                            {
                                                Some("protect")
                                            }
                                            "pc_collection" if result["pokemon"].is_array() => {
                                                Some("pokemon_details")
                                            }
                                            "pokemon_prepare"
                                                if result["pokemon_roster"].is_array() =>
                                            {
                                                Some("pokemon_roster")
                                            }
                                            _ => None,
                                        };
                                        let pointer = result.get("pc_click").cloned();
                                        if progress.is_none() && pointer.is_none() {
                                            break;
                                        }
                                        if !result
                                            .as_object()
                                            .is_some_and(|fields| fields.len() == 1)
                                        {
                                            return Err(
                                                "A etapa do PC retornou controles ambíguos.".into(),
                                            );
                                        }
                                        if let Some(progress) = progress {
                                            if progress == "pokemon_roster" {
                                                collect_pokemon_roster_chunk(
                                                    &result,
                                                    &mut prepared_ids,
                                                    &mut prepared_roster,
                                                )?;
                                            } else if save_sale(dir, account, progress, &result)
                                                .is_err()
                                            {
                                                history_error.set(true);
                                            }
                                        } else if let Some(pointer) = pointer {
                                            click_inside_hub(dir, account, pointer, || {
                                                bridge.require_identity()?;
                                                if !sales_unchanged() {
                                                    return Err("A configuração de vendas mudou durante o ciclo.".into());
                                                }
                                                Ok(())
                                            })?;
                                        }
                                        result = bridge
                                            .send(json!({"action":"sale", "phase":"pc_step"}))?;
                                    }
                                    if result.get("pc_click").is_some()
                                        || (phase == "protect"
                                            && result["favorites"].is_array()
                                            && !result["message"].is_string())
                                        || (phase == "pc_collection"
                                            && result.get("pokemon").is_some())
                                        || (phase == "pokemon_prepare"
                                            && result.get("pokemon_roster").is_some())
                                    {
                                        return Err(
                                            "O PC não concluiu o roteiro de proteção.".into()
                                        );
                                    }
                                }
                                if phase == "pokemon_prepare" {
                                    let count = result["count"]
                                        .as_u64()
                                        .ok_or("A seleção de Pokémon não foi confirmada.")?;
                                    if usize::try_from(count).ok() != Some(prepared_roster.len()) {
                                        return Err(
                                            "O roster completo não corresponde à seleção do PC."
                                                .into(),
                                        );
                                    }
                                    prepared_count = Some(count);
                                    prepared_amount =
                                        result["amount"].as_u64().filter(|amount| *amount > 0);
                                }
                                if phase == "pokemon_result"
                                    && result["special"] != true
                                    && result["quantity"].is_u64()
                                {
                                    if result["partial"] == true {
                                        result
                                            .as_object_mut()
                                            .map(|fields| fields.remove("pokemon"));
                                    } else {
                                        attach_prepared_pokemon(
                                            &mut result,
                                            &mut prepared_roster,
                                            prepared_count,
                                            prepared_amount,
                                        );
                                    }
                                    prepared_roster.clear();
                                    prepared_ids.clear();
                                    prepared_count = None;
                                    prepared_amount = None;
                                }
                                if matches!(phase, "pokemon_result" | "loot_result")
                                    && result["quantity"].as_u64().is_some_and(|quantity| quantity > 0)
                                {
                                    confirmed_transaction.set(true);
                                }
                                if save_sale(dir, account, phase, &result).is_err() {
                                    history_error.set(true);
                                }
                                if required_click
                                    || (optional_click && result["count"].as_u64() != Some(0))
                                    || (phase == "pc_cleanup" && result.get("pointer").is_some())
                                {
                                    if !cleanup && !sales_unchanged() {
                                        return Err(
                                            "A configuração de vendas mudou durante o ciclo."
                                                .into(),
                                        );
                                    }
                                    let pointer = result
                                        .get("pointer")
                                        .cloned()
                                        .ok_or("O painel não localizou o controle pedido.")?;
                                    click_inside_hub(dir, account, pointer, || {
                                        bridge.require_identity()?;
                                        if !cleanup && !sales_unchanged() {
                                            return Err(
                                                "A configuração de vendas mudou durante o ciclo."
                                                    .into(),
                                            );
                                        }
                                        if matches!(
                                            phase,
                                            "pokemon_confirm" | "pokemon_special" | "loot_confirm"
                                        ) {
                                            unconfirmed.set(true);
                                        }
                                        Ok(())
                                    })?;
                                }
                                Ok(result)
                            } else {
                                if request["action"] == "open" && !sales_unchanged() {
                                    return Err(
                                        "A configuração de vendas mudou durante o ciclo.".into()
                                    );
                                }
                                shop_action(
                                    bridge,
                                    dir,
                                    account,
                                    &mut visit,
                                    &|| false,
                                    &unconfirmed,
                                    request,
                                )
                            }
                        };
                        run_sales(
                            control.sales,
                            job == Job::SalePreview,
                            &unconfirmed,
                            |request| {
                                #[cfg(feature = "dev-logs")]
                                let collecting = request["phase"] == "pc_collection";
                                let result = ask(bridge, request);
                                #[cfg(feature = "dev-logs")]
                                if collecting && result.is_err() {
                                    // This optional collection read can fail after a confirmed sale.
                                    bridge.failure = None;
                                }
                                result
                            },
                        )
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
                            let result = shop_action(
                                bridge,
                                dir,
                                account,
                                &mut visit,
                                &can_buy,
                                &unconfirmed,
                                request,
                            )?;
                            if quoting && let Some(stock) = result.get("stock") {
                                status.quotes = serde_json::from_value(stock.clone())
                                    .map_err(|_| "A cotação do estoque não pôde ser validada.")?;
                                if chrome_dashboard::record_market(
                                    dir,
                                    account,
                                    result["balance"].as_u64(),
                                    &status.quotes,
                                )
                                .is_err()
                                {
                                    history_error.set(true);
                                }
                            }
                            if quoting && control.review == Some(Review::Purchase) {
                                // Probe checks for an open confirmation without clicking it.
                                let ready = bridge
                                    .send(json!({"action":"leave","desktop":"probe",
                                    "resume":visit.resume,"return_to":visit.return_to}))?;
                                if ready["ready"] != true {
                                    return Err("O Poké Mart ainda não está disponível.".into());
                                }
                            }
                            if quoted.is_some() {
                                spent = quoted;
                            }
                            Ok(result)
                        },
                        &can_buy,
                        |entry| {
                            unconfirmed.set(false);
                            confirmed_transaction.set(true);
                            if chrome_dashboard::record(dir, account, entry).is_err() {
                                history_error.set(true);
                            }
                            #[cfg(feature = "dev-logs")]
                            {
                                bought_items = true;
                            }
                        },
                    ),
                };
                run_job(job, |stage| {
                    let routine = match stage {
                        CycleStage::Sales => Routine::Sale,
                        CycleStage::Purchase => Routine::Purchase,
                    };
                    current_routine = Some(routine);
                    confirmed_transaction.set(false);
                    if job == Job::SaleAndRefill && routine == Routine::Purchase {
                        edit_control(dir, account, &character, |current| {
                            current.review = Some(routine.into());
                            Ok(())
                        })?;
                    }
                    let result = perform(stage).map(|outcome| {
                        if !history_error.get() {
                            pending_toasts.extend(outcome.toast);
                        }
                        outcome.message
                    });
                    if history_error.get() {
                        let reason = "Falha ao gravar no Resumo. Confira o resultado no jogo.";
                        activity(dir, account, "erro", "Resumo", reason);
                        return Err(format!(
                            "{} · {reason}",
                            result.unwrap_or_else(|error| error)
                        ));
                    }
                    result
                })
            };
            if job == Job::TestPurchase && spent.is_none() && answer.is_ok() {
                answer = Err(format!(
                    "Compra de teste não realizada · {}",
                    answer.unwrap_or_default()
                ));
            }
            status.failed = answer.is_err();
            let defer_auto = job.auto_routine().is_some()
                && !unconfirmed.get()
                && !confirmed_transaction.get()
                && answer.as_ref().is_err_and(|error| {
                    !error.contains("Falha ao voltar ao jogo")
                        && (error.ends_with(MARKET_UNAVAILABLE) || error.ends_with(NOTICE_COVERED))
                });
            let (current, ()) = edit_control(dir, account, &character, |current| {
                let failed = current_routine.filter(|_| status.failed);
                current.finished(
                    control, epoch_seconds(), job, failed, unconfirmed.get(), defer_auto,
                );
                Ok(())
            })?;
            status.busy = false;
            intervals = Some((current.prefs.hours, current.sales_hours()));
            current.publish(&mut status);
            if status.failed {
                status.quotes.clear();
            }
            publish_results(&mut status, pending_toasts);
            let result_message = answer.unwrap_or_else(|error| error);
            if let Some(routine) = current_routine.filter(|_| status.failed) {
                let notice = FailureNotice::for_routine(routine, current.review);
                status.failure_notice = Some(notice);
                status.message = notice.title().into();
                if matches!(
                    job,
                    Job::Refill | Job::Sale | Job::SaleAndRefill | Job::TestPurchase
                ) && let Some(state) = dir.parent()
                {
                    let checkout_failed = result_message.contains(CHECKOUT_DIAGNOSTIC);
                    chrome_telemetry::report_automation_failure(
                        state,
                        notice.diagnostic(checkout_failed),
                    );
                }
            } else {
                status.message = result_message.clone();
                if let Some(total) = spent {
                    status.message.push_str(&format!(" · ₽{total}"));
                }
            }
            #[cfg(feature = "dev-logs")]
            {
                let (level, message) = if status.failed {
                    let reason = automation_failure(&result_message).unwrap_or(
                        "Não foi possível concluir a operação. Confira o estado no jogo.",
                    );
                    let message = match (bridge.failure, bridge.last_stage) {
                        (Some((stage, category)), _) => format!("{stage} · {category}"),
                        (None, Some(stage)) => {
                            format!("Última etapa consultada: {stage} · {reason}")
                        }
                        (None, None) => reason.to_owned(),
                    };
                    ("erro", message)
                } else if status.message.contains("Saldo insuficiente")
                    || status.message.starts_with(LIMITED_AT_CHECKOUT)
                {
                    let message = if bought_items {
                        "Reposição parcial concluída com o saldo disponível."
                    } else {
                        "O saldo não cobriu uma unidade dos itens pendentes. Nenhuma compra realizada."
                    };
                    ("aviso", message.to_owned())
                } else {
                    ("sucesso", "Operação concluída.".to_owned())
                };
                log_run.emit(
                    dir,
                    account,
                    level,
                    "automacao.resultado",
                    &format!("{} · {message}", job.name()),
                );
                log_run.emit(
                    dir,
                    account,
                    if status.paused { "aviso" } else { "info" },
                    "automacao.agendamento",
                    &status.log_next(),
                );
            }
            atomic_write(&path, &status).map_err(|e| e.to_string())?;
        }
        if status != before {
            atomic_write(&path, &status).map_err(|e| e.to_string())?;
        }
        if !ran_job
            && (status.purchase_next, status.sale_next) != (before.purchase_next, before.sale_next)
        {
            let message = match (status.next, intervals) {
                (Some(_), Some((purchase, sale))) => format!(
                    "Próxima rodada agendada · compras a cada {purchase} h · vendas a cada {sale} h."
                ),
                _ => "Sem rodada agendada.".to_owned(),
            };
            activity(dir, account, "info", "Agendamento", &message);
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
            status.session = None;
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
    // An older worker ignores this frame, since it has no action or request ID.
    let diagnostic_channel = json!({
        "type": ACTIVITY_TYPE, "enabled": cfg!(feature = "dev-logs")
    });
    if write_frame(&mut io::stdout(), &diagnostic_channel).is_err() {
        chrome_activity::emit(
            &dir,
            Some(account),
            "aviso",
            "gaveta.diagnostico",
            "Não foi possível informar o canal do diagnóstico à extensão.",
        );
    }
    let (send, replies) = mpsc::channel();
    let identity = Arc::new(Mutex::new(LiveIdentity::default()));
    let reader_identity = Arc::clone(&identity);
    let reader_dir = dir.clone();
    thread::spawn(move || {
        #[cfg(feature = "dev-logs")]
        let mut session = chrome_activity::CharacterSession::new(&reader_dir, account);
        let mut input = io::stdin().lock();
        while let Ok(frame) = read_frame(&mut input) {
            if frame["type"] == ACTIVITY_TYPE {
                #[cfg(feature = "dev-logs")]
                chrome_activity::drawer_diagnostic(&reader_dir, account, &frame);
                continue;
            }
            if frame["type"] == CONTROL_TYPE {
                let Some(id) = frame["id"].as_str().filter(|id| {
                    id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
                }) else {
                    continue;
                };
                let answer = if frame.as_object().is_some_and(|fields| {
                    fields.len() == 5
                        && fields.contains_key("session")
                        && fields.contains_key("character")
                }) {
                    serde_json::from_value(frame["request"].clone())
                        .map_err(|_| "Pedido da gaveta inválido.".to_owned())
                        .and_then(|request| {
                            let mut live = reader_identity.lock().map_err(|e| e.to_string())?;
                            let character = live
                                .character()
                                .filter(|name| frame["character"].as_str() == Some(name))
                                .map(str::to_owned);
                            drawer_request(
                                &reader_dir,
                                account,
                                request,
                                character.as_deref(),
                                frame["session"].as_str(),
                                &live.session(),
                                &mut live.manual,
                            )
                        })
                } else {
                    Err("Pedido da gaveta inválido.".into())
                };
                let response = match answer {
                    Ok(value) => json!({"type": CONTROL_TYPE, "id": id, "ok": value}),
                    Err(error) => {
                        #[cfg(feature = "dev-logs")]
                        chrome_activity::drawer_bridge_error(&reader_dir, account, &error);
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
                    #[cfg(feature = "dev-logs")]
                    let character = update.character.clone();
                    current.update(update);
                    drop(current);
                    #[cfg(feature = "dev-logs")]
                    session.observe(&reader_dir, account, character.as_deref(), false);
                }
                continue;
            }
            if frame["type"] == SUMMARY_TYPE {
                match serde_json::from_value::<Telemetry>(frame["summary"].clone()) {
                    Ok(data) if data.valid() => {
                        if chrome_dashboard::telemetry(&reader_dir, account, data).is_err() {
                            activity(
                                &reader_dir,
                                account,
                                "erro",
                                "Resumo",
                                "Falha ao guardar a leitura do jogo.",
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
        if let Ok(mut live) = reader_identity.lock() {
            live.profile = None;
            live.manual = None;
            live.revision += 1;
        }
        #[cfg(feature = "dev-logs")]
        session.observe(&reader_dir, account, None, true);
    });
    let result = serve_bridge(
        &dir,
        account,
        &mut Bridge {
            identity: &identity,
            character: String::new(),
            revision: 0,
            output: io::stdout(),
            replies,
            sequence: 0,
            #[cfg(feature = "dev-logs")]
            failure: None,
            #[cfg(feature = "dev-logs")]
            last_stage: None,
        },
    );
    if result.is_err() {
        chrome_activity::shown_error(
            &dir,
            Some(account),
            "extensao.bridge",
            "Falha na comunicação com a extensão.",
        );
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purchase_and_sale_failures_serialize_only_the_expected_notice_category() {
        let mut status = Status::default();
        assert!(json!(status).get("failure_notice").is_none());
        status.failure_notice = Some(FailureNotice::for_routine(Routine::Purchase, None));
        assert_eq!(json!(status)["failure_notice"], "purchase");
        status.failure_notice = Some(FailureNotice::for_routine(
            Routine::Purchase,
            Some(Review::Purchase),
        ));
        assert_eq!(json!(status)["failure_notice"], "purchase_review");
        status.failure_notice = Some(FailureNotice::for_routine(
            Routine::Sale,
            Some(Review::Sale),
        ));
        assert_eq!(json!(status)["failure_notice"], "sale_review");
    }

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
    fn waits_for_panel_closure_before_clicking_the_market() {
        for closed in [true, false] {
            let steps = std::cell::RefCell::new(Vec::new());
            let mut resume = Value::Null;
            let result = open_shop(
                json!({"action": "open", "items": []}),
                &mut resume,
                |request| match request["desktop"].as_str().unwrap() {
                    "locate" => Ok(json!({"close_panel": "close"})),
                    "locate_after_panel_close" => {
                        assert_eq!(*steps.borrow(), ["close"]);
                        if closed {
                            Ok(json!({"pointer": "market"}))
                        } else {
                            Err("Painel ainda aberto.".into())
                        }
                    }
                    "wait" => Ok(json!({"return_to": null})),
                    phase => panic!("Fase inesperada: {phase}"),
                },
                |pointer| {
                    steps.borrow_mut().push(pointer.as_str().unwrap().to_owned());
                    Ok(())
                },
            );
            if closed {
                assert_eq!(*steps.borrow(), ["close", "market"]);
                assert_eq!(result.unwrap()["opened"], true);
            } else {
                assert_eq!(*steps.borrow(), ["close"]);
                assert_eq!(result.unwrap_err(), "Painel ainda aberto.");
            }
        }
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
                        ("open", "wait") => Ok(json!({"return_to": owned.then(|| json!({
                            "name":"VOLTAR À HUNT","title":"Voltar para a rota de teste"
                        }))})),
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
        assert!(
            serde_json::from_value::<DrawerRequest>(json!({
                "action": "auto", "routine": "purchase", "enabled": 1
            }))
            .is_err()
        );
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

    #[cfg(feature = "toolbar")]
    #[test]
    fn dashboard_vote_is_consumed_only_by_its_session() {
        let dir = env::temp_dir().join(format!("pokeafk-vote-session-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        assert!(open_topidle(&dir, 1).is_err());
        let status = Status {
            connected: true,
            session: Some("100:1".into()),
            ..Status::default()
        };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        open_topidle(&dir, 1).unwrap();
        assert!(!claim_vote(&dir, 1, "100:2").unwrap());
        assert!(!claim_vote(&dir, 1, "100:1").unwrap());
        open_topidle(&dir, 1).unwrap();
        assert!(claim_vote(&dir, 1, "100:1").unwrap());
        assert!(!claim_vote(&dir, 1, "100:1").unwrap());
        fs::remove_dir_all(dir).unwrap();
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
    fn confirmed_auto_is_immediate_and_failure_turns_it_off() {
        let now = 100;
        let mut control = Control::default();
        assert_eq!(control.scheduled(now), None);
        control.set_auto(Routine::Purchase, true, now).unwrap();
        control.set_auto(Routine::Purchase, true, now + 1).unwrap();
        assert_eq!(control.purchase_due, Some(now));
        assert_eq!(control.scheduled(now), Some(Job::Refill));
        control.finished(control, now + 5, Job::Refill, None, false, false);
        let due = now + 5 + 7200;
        assert_eq!(control.purchase_due, Some(due));
        assert_eq!(control.scheduled(due - 1), None);
        assert_eq!(control.scheduled(due), Some(Job::Refill));
        control.finished(control, due, Job::Refill, Some(Routine::Purchase), true, false);
        assert_eq!(control.scheduled(due + 7200), None);
        assert!(control.paused);
        assert_eq!(control.review, Some(Review::Purchase));
        assert!(!control.enabled);
        assert_eq!(control.purchase_due, None);
    }

    #[test]
    fn temporary_pre_transaction_failure_keeps_the_auto_and_its_retry() {
        let now = 100;
        let both = Control {
            enabled: true,
            sales: Sales { loot: true, ..Sales::default() },
            sales_enabled: Some(true),
            purchase_due: Some(now),
            sale_due: Some(now + 30),
            ..Control::default()
        };
        let mut control = both;
        control.finished(both, now, Job::Refill, Some(Routine::Purchase), false, true);
        assert!(control.enabled && control.runs_sales() && !control.paused);
        assert_eq!(control.scheduled(now), None);
        assert_eq!(control.purchase_due, Some(now + AUTO_RETRY_DELAY));
        assert_eq!(control.sale_due, both.sale_due);

        let started = control;
        let failed_at = now + 30;
        control.finished(started, failed_at, Job::Sale, Some(Routine::Sale), false, true);
        assert_eq!(control.scheduled(failed_at + AUTO_RETRY_DELAY - 1), Some(Job::Refill));
        assert_eq!(control.sale_due, Some(failed_at + AUTO_RETRY_DELAY));
        control.finished(started, failed_at, Job::Sale, Some(Routine::Sale), true, true);
        assert!(!control.runs_sales() && control.paused);
        assert_eq!(control.review, Some(Review::Sale));
        assert_eq!(control.scheduled(failed_at + AUTO_RETRY_DELAY), None);

        let mut disabled = both;
        disabled.set_auto(Routine::Purchase, false, now).unwrap();
        disabled.finished(both, now, Job::Refill, Some(Routine::Purchase), false, true);
        assert!(!disabled.enabled && disabled.purchase_due.is_none());
    }

    #[test]
    fn combined_round_stops_only_the_failed_stage() {
        let now = 100;
        let both = Control {
            enabled: true,
            sales: Sales {
                loot: true,
                ..Sales::default()
            },
            sales_enabled: Some(true),
            sale_due: Some(now),
            purchase_due: Some(now),
            ..Control::default()
        };
        let mut control = both;
        control.finished(both, now, Job::SaleAndRefill, Some(Routine::Sale), false, false);
        assert!(!control.sales_enabled() && control.enabled && !control.paused);
        assert_eq!(control.sale_due, None);
        assert_eq!(control.scheduled(now), Some(Job::Refill));

        let mut control = both;
        control.finished(both, now, Job::SaleAndRefill, Some(Routine::Purchase), true, false);
        assert!(!control.enabled && control.sales_enabled() && control.paused);
        assert_eq!(control.purchase_due, None);
        let sale_due = Some(now + control.sales_interval().as_secs());
        assert_eq!(control.sale_due, sale_due);
        assert_eq!(control.next(), None);
        control.finished(control, now, Job::SalePreview, None, false, false);
        assert!(control.paused);
        control.finished(control, now, Job::Inspect, Some(Routine::Purchase), false, false);
        assert!(control.paused);
        control.finished(control, now + 1, Job::Inspect, None, false, false);
        assert!(!control.enabled && !control.paused);
        assert_eq!(control.next(), sale_due);
    }

    #[test]
    fn reopening_preserves_owned_controls_without_assigning_legacy_or_expired_work() {
        let dir = env::temp_dir().join(format!("pokeafk-feat08-owned-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let old = control_file(&dir, 1);
        let legacy = br#"{"enabled":true,"drawer_left":true,"prefs":{"hours":5},"sales":{"pokemon":true,"loot":false,"shiny":false,"minimum_iv":[90,92,null,null,null]}}"#;
        fs::write(&old, legacy).unwrap();
        edit_control(&dir, 1, "Nébula de Teste", |control| {
            assert!(control.drawer_left);
            assert!(!control.enabled && !control.sales_enabled());
            assert_eq!(control.sales, Sales::default());
            control.sales.minimum_iv[0] = Some(92);
            control.sales.loot = true;
            control.sales_hours = Some(3);
            control.set_auto(Routine::Sale, true, 100)?;
            control.set_auto(Routine::Purchase, true, 100)?;
            control.finished(*control, 110, Job::SaleAndRefill, None, false, false);
            Ok(())
        })
        .unwrap();
        prepare(&dir).unwrap();
        assert_eq!(fs::read(&old).unwrap(), legacy);
        let (other, ()) = edit_control(&dir, 1, "Outra conta", |_| Ok(())).unwrap();
        assert_eq!(other.sales, Sales::default());
        assert!(!other.enabled);
        let (same, ()) = edit_control(&dir, 2, "Nébula de Teste", |control| {
            control.resume(7500);
            Ok(())
        })
        .unwrap();
        assert!(same.enabled && same.sales_enabled());
        assert_eq!(same.sales.minimum_iv[0], Some(92));
        assert_eq!(same.purchase_due, Some(14_700));
        assert_eq!(same.sale_due, Some(10_910));
        assert_eq!(same.scheduled(7500), None);
        fs::remove_dir_all(dir).unwrap();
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

        let now = 100;
        let hour = 3600;
        control.resume(now);
        assert_eq!(control.scheduled(now), None);
        for elapsed in 1..=2 {
            let due = now + hour * elapsed;
            assert_eq!(control.scheduled(due), Some(Job::Refill));
            control.finished(control, due, Job::Refill, None, false, false);
            assert_eq!(control.sale_due, Some(now + hour * 3));
        }
        assert_eq!(control.scheduled(now + hour * 3), Some(Job::SaleAndRefill));
        control.finished(control, now + hour * 3, Job::SaleAndRefill, None, false, false);
        assert_eq!(control.purchase_due, Some(now + hour * 4));
        assert_eq!(control.sale_due, Some(now + hour * 6));

        let previous = control;
        DrawerField::SalesHours.set(&mut control, json!(4)).unwrap();
        control.update_schedule(previous, now + hour * 3);
        assert_eq!(control.purchase_due, Some(now + hour * 4));
        assert_eq!(control.sale_due, Some(now + hour * 7));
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
                minimum_iv: [Some(90), Some(92), None, None, None],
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
                "close_mart" | "pc_locate" | "pc_closed" | "pc_cleanup" | "pc_collection" | "sell_tab"
                | "pokemon_confirm" | "loot_tab" | "loot_confirm" => {
                    Ok(json!({}))
                }
                "protect" => {
                    assert_eq!(
                        request["settings"]["minimum_iv"],
                        json!([90, 92, null, null, null])
                    );
                    assert_eq!(request["settings"]["shiny"], json!(true));
                    Ok(json!({"message":"Protegido"}))
                }
                "pokemon_prepare" | "loot_prepare" => Ok(json!({"count":1})),
                "pokemon_result" => Ok(json!({"message":"Pokémon vendido", "quantity":1})),
                "loot_result" => Ok(json!({"message":"Loot vendido", "quantity":1})),
                "open" | "reopen" if request["items"] == json!([]) => Ok(json!({"opened":false})),
                "open" => Ok(json!({"opened":false, "balance":100, "stock":{
                    "Poké Ball": {"stock": 1, "price": 5, "available": true}
                }})),
                "buy" => Ok(json!({"stock":2, "quantity":1})),
                _ => panic!("Ação inesperada no ciclo: {request}"),
            }
        };
        let mut toasts = Vec::new();
        let result = run_job(Job::SaleAndRefill, |stage| {
            let result = match stage {
                CycleStage::Sales => run_sales(control.sales, false, &Cell::new(false), &mut ask),
                CycleStage::Purchase => run_cycle(control.prefs, true, &mut ask, || true, |_| {}),
            }?;
            toasts.extend(result.toast);
            Ok(result.message)
        });
        assert_eq!(
            result.as_deref(),
            Ok("Protegido · Pokémon vendido · Loot vendido · Poké Ball: +1 → 2 (meta 2, ₽5)")
        );
        assert_eq!(
            toasts
                .iter()
                .map(|toast| toast.title.as_str())
                .collect::<Vec<_>>(),
            ["Venda concluída", "Compra concluída"]
        );
        assert_eq!(
            actions,
            [
                "open",
                "close_mart",
                "pc_locate",
                "protect",
                "pokemon_prepare",
                "pokemon_confirm",
                "pokemon_result",
                "pc_collection",
                "pc_cleanup",
                "pc_closed",
                "reopen",
                "sell_tab",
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

        control.set_auto(Routine::Sale, false, 100).unwrap();
        assert!(control.enabled && control.sales.loot);
        control.set_auto(Routine::Purchase, false, 100).unwrap();
        assert_eq!(control.next(), None);
        control.set_auto(Routine::Sale, true, 100).unwrap();
        assert!(!control.enabled);
        assert_eq!(control.scheduled(100), Some(Job::Sale));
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
            let result = run_sales(sales, true, &Cell::new(false), |request| {
                requests.push(request.clone());
                match request["phase"].as_str() {
                    Some("close_mart" | "pc_locate" | "pc_closed" | "pc_cleanup" | "pc_collection") => {
                        Ok(json!({}))
                    }
                    Some("protect") => Ok(json!({"message":"Abra T1 94% protegido"})),
                    Some("pokemon_preview") => Ok(json!({"count":12})),
                    None if request["action"] == "open" => {
                        assert_eq!(request["items"], json!([]));
                        Ok(json!({"opened":!mart_was_open,"return_to":null}))
                    }
                    None if request["action"] == "reopen" => {
                        Ok(json!({"opened":true,"return_to":null}))
                    }
                    None if request["action"] == "leave" && !mart_was_open => Ok(json!({})),
                    _ => panic!("A prévia gerou uma ação inesperada: {request}"),
                }
            })
            .unwrap();
            assert_eq!(requests.len(), 8);
            assert_eq!(requests[0]["action"], "open");
            assert_eq!(requests[1]["phase"], "close_mart");
            assert_eq!(requests[2]["phase"], "pc_locate");
            assert_eq!(
                requests[3]["settings"]["minimum_iv"],
                json!([90, 87, null, null, null])
            );
            assert_eq!(requests[4]["phase"], "pokemon_preview");
            assert_eq!(requests[7]["action"], if mart_was_open { "reopen" } else { "leave" });
            assert_eq!(
                result.message,
                "Abra T1 94% protegido · 12 Pokémon elegíveis"
            );
            assert!(result.toast.is_none());
        }
    }

    #[test]
    fn loot_can_run_on_the_timer_with_restock_and_pokemon_sales_off() {
        let now = 100;
        let mut control = Control::default();
        control.sales.loot = true;
        control.set_auto(Routine::Sale, false, now).unwrap();
        control.set_auto(Routine::Sale, true, now).unwrap();
        assert_eq!(control.scheduled(now), Some(Job::Sale));
        let result =
            run_sales(
                control.sales,
                false,
                &Cell::new(false),
                |request| match request["phase"].as_str() {
                    Some("sell_tab" | "loot_tab") => Ok(json!({})),
                    Some("loot_prepare") => Ok(json!({"count":4})),
                    Some("loot_confirm") => Ok(json!({})),
                    Some("loot_result") => {
                        Ok(json!({"message":"4 itens de loot vendidos", "quantity":4}))
                    }
                    None if request["action"] == "open" => Ok(json!({"opened":false})),
                    _ => panic!("A venda de loot gerou uma ação inesperada: {request}"),
                },
            );
        let result = result.unwrap();
        assert_eq!(result.message, "4 itens de loot vendidos");
        assert_eq!(result.toast.unwrap().variant, ToastVariant::Success);
    }

    #[test]
    fn scheduled_refill_replenishes_both_items_once_at_the_due_time() {
        let now = 100;
        let mut control = Control::default();
        control.prefs.ball_target = 2;
        control.prefs.potion_target = 613;
        control.set_auto(Routine::Purchase, true, now).unwrap();
        assert_eq!(control.scheduled(now), Some(Job::Refill));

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
            result.message,
            "Poké Ball: +1 → 2 (meta 2, ₽5) · Poção: +1 → 613 (meta 613, ₽30)"
        );
        assert!(result.toast.is_none());
        control.finished(control, now, Job::Refill, None, false, false);
        assert_eq!(control.scheduled(now + 1), None);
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
            .set(&mut control, json!(202))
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
                    Ok(json!({"stock": 201, "quantity": 1}))
                }
                action => panic!("Ação inesperada: {action}"),
            },
            || true,
            |_| {},
        );
        let result = result.unwrap();
        assert_eq!(
            result.message,
            "Saldo insuficiente para completar a compra · Reviver: +1 → 201 (meta 202, ₽2500)"
        );
        assert_eq!(result.toast.unwrap().variant, ToastVariant::Partial);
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
            assert!(result.message.contains("Poção: 620"));
            assert!(result.toast.is_none());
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
        for (balance, expected) in [(139, vec![4, 2, 1]), (0, vec![])] {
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
                        Ok(json!({"stock": quantity, "quantity": quantity}))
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
            assert_eq!(balance - spent, if balance == 139 { 19 } else { 0 });
            assert!(left);
            assert!(
                result
                    .message
                    .starts_with("Saldo insuficiente para completar a compra")
            );
            if expected.is_empty() {
                assert!(result.toast.is_none());
            } else {
                let toast = result.toast.unwrap();
                assert_eq!(toast.variant, ToastVariant::Partial);
                assert_eq!(
                    toast.detail.as_deref(),
                    Some("Saldo insuficiente para completar a compra")
                );
            }
        }
    }

    #[test]
    fn equal_budgets_ignore_satisfied_items_and_keep_unspent_shares() {
        let prefs = Preferences {
            ball_target: 2,
            potion_target: 1,
            revive_target: 4,
            ..Preferences::default()
        };
        let mut purchases = Vec::new();
        let mut recorded = Vec::new();
        let mut left = false;
        let result = run_cycle(
            prefs,
            true,
            |request| match request["action"].as_str().unwrap() {
                "open" => Ok(json!({"opened": true, "balance": 100, "stock": {
                    "Poké Ball": {"stock": 2, "price": 60, "available": true},
                    "Poção": {"stock": 0, "price": 10, "available": true},
                    "Reviver": {"stock": 0, "price": 30, "available": true}
                }})),
                "buy" => {
                    let name = request["name"].as_str().unwrap();
                    let quantity = request["quantity"].as_u64().unwrap();
                    let total = request["total"].as_u64().unwrap();
                    purchases.push((name.to_owned(), quantity, total));
                    Ok(json!({"stock": quantity, "quantity": quantity}))
                }
                "leave" => {
                    left = true;
                    Ok(json!({}))
                }
                action => panic!("Ação inesperada: {action}"),
            },
            || true,
            |entry| recorded.push(entry),
        )
        .unwrap();

        assert_eq!(
            purchases,
            [("Poção".into(), 1, 10), ("Reviver".into(), 1, 30)]
        );
        assert_eq!(
            recorded
                .iter()
                .map(|entry| entry.amount)
                .collect::<Vec<_>>(),
            [Some(10), Some(30)]
        );
        assert_eq!(
            100 - purchases.iter().map(|(_, _, total)| total).sum::<u64>(),
            60
        );
        assert!(
            result
                .message
                .starts_with("Saldo insuficiente para completar a compra")
        );
        let toast = result.toast.unwrap();
        assert_eq!(toast.variant, ToastVariant::Partial);
        assert_eq!(
            toast.detail.as_deref(),
            Some("Saldo insuficiente para completar a compra")
        );
        assert!(left);
    }

    #[test]
    fn insufficient_balance_buys_equal_currency_shares_at_unequal_prices() {
        let prefs = Preferences {
            ball_target: 8,
            potion_target: 4,
            ..Preferences::default()
        };
        let mut purchases = Vec::new();
        let mut recorded = Vec::new();
        let mut left = false;
        let result = run_cycle(
            prefs,
            true,
            |request| match request["action"].as_str().unwrap() {
                "open" => {
                    assert_eq!(request["items"], json!(["Poké Ball", "Poção"]));
                    Ok(
                        json!({"opened": true, "return_to": {"title": "Hunt original"},
                            "balance": 121, "stock": {
                            "Poké Ball": {"stock": 0, "price": 10, "available": true},
                            "Poção": {"stock": 0, "price": 30, "available": true}
                        }}),
                    )
                }
                "buy" => {
                    let name = request["name"].as_str().unwrap();
                    let quantity = request["quantity"].as_u64().unwrap();
                    let total = request["total"].as_u64().unwrap();
                    assert_eq!(total, 60);
                    purchases.push((name.to_owned(), quantity, total));
                    Ok(json!({"stock": quantity, "quantity": quantity}))
                }
                "leave" => {
                    assert_eq!(request["return_to"], json!({"title": "Hunt original"}));
                    left = true;
                    Ok(json!({}))
                }
                action => panic!("Ação inesperada: {action}"),
            },
            || true,
            |entry| recorded.push(entry),
        )
        .unwrap();

        assert_eq!(
            purchases,
            [("Poké Ball".into(), 6, 60), ("Poção".into(), 2, 60)]
        );
        assert_eq!(
            recorded
                .iter()
                .map(|entry| entry.amount)
                .collect::<Vec<_>>(),
            [Some(60), Some(60)]
        );
        assert_eq!(
            121 - purchases.iter().map(|(_, _, total)| total).sum::<u64>(),
            1
        );
        assert!(
            result
                .message
                .starts_with("Saldo insuficiente para completar a compra")
        );
        assert_eq!(result.toast.unwrap().variant, ToastVariant::Partial);
        assert!(left);
    }

    #[test]
    fn lower_checkout_balance_records_only_the_confirmed_quantity() {
        let prefs = Preferences {
            ball_target: 8,
            potion_target: 4,
            ..Preferences::default()
        };
        let mut recorded = Vec::new();
        let mut left = false;
        let result = run_cycle(
            prefs,
            true,
            |request| match request["action"].as_str().unwrap() {
                "open" => Ok(json!({"opened": true, "balance": 160, "stock": {
                    "Poké Ball": {"stock": 0, "price": 10, "available": true},
                    "Poção": {"stock": 0, "price": 20, "available": true}
                }})),
                "buy" if request["name"] == "Poké Ball" => Ok(json!({"stock": 3, "quantity": 3})),
                "buy" if request["name"] == "Poção" => Ok(json!({"stock": 0, "quantity": 0})),
                "leave" => {
                    left = true;
                    Ok(json!({}))
                }
                _ => panic!("Pedido inesperado: {request}"),
            },
            || true,
            |entry| recorded.push(entry),
        )
        .unwrap();
        assert!(result.message.starts_with(LIMITED_AT_CHECKOUT));
        assert!(result.message.contains("Poção: 0 (meta 4, sem saldo)"));
        let toast = result.toast.unwrap();
        assert_eq!(toast.variant, ToastVariant::Partial);
        assert_eq!(
            toast.detail.as_deref(),
            Some("Quantidade confirmada abaixo da meta")
        );
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].quantity, 3);
        assert_eq!(recorded[0].amount, Some(30));
        assert_eq!(recorded[0].receipt.as_ref().unwrap().stock_after, Some(3));
        assert!(left);
    }

    #[test]
    fn persists_additional_sold_counts_by_tier_and_account() {
        let dir = std::env::temp_dir().join(format!("pokehub-tier-sales-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        save_sale(
            &dir, 1, "pc_collection",
            &json!({"in_pc":[2, 3], "sold_without_details":[0, 1, 2, 3, 4]}),
        ).unwrap();
        save_sale(
            &dir, 2, "pc_collection",
            &json!({"in_pc":[0, 0], "sold_without_details":[1, 0]}),
        ).unwrap();
        save_sale(&dir, 2, "pc_collection", &json!({"sold_without_details":[0, 1, 2]})).unwrap();
        for (account, expected) in [(1, vec![(2, 1), (3, 2), (4, 3), (5, 4)]), (2, vec![(1, 1)])] {
            let mut rows = chrome_dashboard::read(&dir, account).unwrap().orders;
            rows.reverse();
            let counts = rows.iter().map(|row| {
                assert_eq!(row.kind, "venda_tier");
                assert!(row.receipt.is_none() && row.amount.is_none() && row.iv.is_none());
                (row.pokemon.as_ref().unwrap().tier, row.quantity)
            }).collect::<Vec<_>>();
            assert_eq!(counts, expected);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn assembles_a_large_roster_with_its_receipt_in_one_sale_recording() {
        let mut seen = HashSet::new();
        let mut roster = Vec::new();
        let name = "A".repeat(96);
        let nature = "Calma".repeat(12);
        for start in (0..2_280).step_by(MAX_POKEMON_ROSTER_ROWS) {
            let rows: Vec<_> = (start..(start + MAX_POKEMON_ROSTER_ROWS).min(2_280))
                .map(|index| {
                    json!({
                        "id": format!("pokemon-{index}"),
                        "name": name,
                        "iv": 50,
                        "tier": index % 5 + 1,
                        "shiny": false,
                        "nature": nature,
                        "level": 5,
                        "price": if index % 2 == 0 { 40 } else { 60 }
                    })
                })
                .collect();
            let chunk = json!({"pokemon_roster": rows});
            assert!(serde_json::to_vec(&chunk).unwrap().len() < MAX_FRAME / 2);
            collect_pokemon_roster_chunk(&chunk, &mut seen, &mut roster).unwrap();
        }
        assert_eq!(seen.len(), 2_280);

        let mut result = json!({
            "quantity": 2_280,
            "amount": 114_000,
            "lines": [{"name":"Mesmo Pokémon", "quantity":2_280, "level":5, "price":50}],
            "pokemon": [{"id":"pokemon-0", "name":name, "iv":50, "tier":1,
                "shiny":false, "level":5, "price":50}],
            "pokemon_price_hints": [
                {"id":"wrong-id", "name":name, "iv":50, "tier":2, "level":5, "price":11},
                {"id":"pokemon-2", "name":"Wrong", "iv":50, "tier":3, "level":5, "price":12},
                {"id":"pokemon-3", "name":name, "iv":50, "tier":5, "level":5, "price":13},
                {"id":"pokemon-4", "name":name, "iv":51, "tier":5, "level":5, "price":14},
                {"id":"pokemon-9", "name":name, "iv":50, "tier":5, "level":6, "price":15},
                {"id":"pokemon-6", "name":name, "iv":50, "tier":2, "level":5, "price":42}
            ]
        });
        let receipt_lines = result["lines"].clone();
        let mut mismatched = result.clone();
        let mut mismatched_roster = roster.clone();
        mismatched_roster[46]["price"] = json!(1);
        assert!(attach_prepared_pokemon(
            &mut mismatched,
            &mut mismatched_roster,
            Some(2_280),
            Some(114_000),
        ));
        assert!(mismatched["pokemon"][46].get("price").is_none());
        assert_eq!(mismatched["pokemon"][46]["nature"], nature);
        assert_eq!(mismatched["pokemon"][6]["price"], 42);
        assert!(attach_prepared_pokemon(
            &mut result,
            &mut roster,
            Some(2_280),
            Some(114_000),
        ));
        assert_eq!(result["pokemon"].as_array().unwrap().len(), 2_280);
        assert!(serde_json::to_vec(&result).unwrap().len() > MAX_FRAME);
        assert!(result["pokemon"][0].get("id").is_none());
        assert_eq!(result["pokemon"][0]["price"], 40);
        assert_eq!(result["pokemon"][6]["price"], 40);
        assert_eq!(result["pokemon"][49]["price"], 60);
        assert_eq!(result["lines"], receipt_lines);

        let dir = env::temp_dir().join(format!("pokehub-full-roster-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        save_sale(&dir, 1, "pokemon_result", &result).unwrap();
        let history = chrome_dashboard::read(&dir, 1).unwrap().orders;
        assert_eq!(history.len(), 2_281);
        assert_eq!(
            history.iter().filter(|row| row.receipt.is_some()).count(),
            1
        );
        let receipt = history.iter().find(|row| row.receipt.is_some()).unwrap();
        assert_eq!((receipt.quantity, receipt.amount), (2_280, Some(114_000)));
        assert_eq!(receipt.receipt.as_ref().unwrap().lines[0].quantity, 2_280);
        assert_eq!(
            receipt.receipt.as_ref().unwrap().lines[0].name,
            "Mesmo Pokémon"
        );
        assert_eq!(
            history.iter().filter(|row| row.pokemon.is_some()).count(),
            2_280
        );
        let details = history.iter().filter_map(|row| row.pokemon.as_ref());
        assert!(
            details
                .clone()
                .all(|row| row.nature.as_deref() == Some(&nature))
        );
        assert_eq!(details.map(|row| row.price.unwrap()).sum::<u64>(), 114_000);
        assert_eq!(
            history
                .iter()
                .filter(|row| row.sold_tier().is_some())
                .map(|row| row.quantity)
                .sum::<u32>(),
            2_280
        );
        assert!(chrome_dashboard::read(&dir, 2).unwrap().orders.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_duplicate_or_oversized_prepared_roster_chunks() {
        let row = json!({"id":"same", "name":"Pikachu", "iv":50, "tier":5, "shiny":false});
        let mut seen = HashSet::new();
        let mut roster = Vec::new();
        let duplicate = json!({"pokemon_roster":[row.clone(), row]});
        assert!(collect_pokemon_roster_chunk(&duplicate, &mut seen, &mut roster).is_err());
        let oversized_row = json!({"id":"x", "name":"Pikachu", "iv":50,
            "tier":5, "shiny":false});
        let oversized_rows = vec![oversized_row; MAX_POKEMON_ROSTER_ROWS + 1];
        let oversized = json!({"pokemon_roster":oversized_rows});
        assert!(collect_pokemon_roster_chunk(&oversized, &mut seen, &mut roster).is_err());
        let shiny = json!({"pokemon_roster":[{"id":"shiny", "name":"Pikachu", "iv":50,
            "tier":5, "shiny":true}]});
        assert!(collect_pokemon_roster_chunk(&shiny, &mut seen, &mut roster).is_err());
    }

    #[test]
    fn saves_a_partial_receipt_and_keeps_the_sale_under_review() {
        let dir = std::env::temp_dir().join(format!("pokehub-partial-sale-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let unconfirmed = Cell::new(false);
        let sales = Sales {
            pokemon: true,
            loot: true,
            ..Sales::default()
        };
        let mut recovery = Vec::new();
        let error = run_sales(sales, false, &unconfirmed, |request| {
            let phase = request["phase"].as_str().unwrap_or_default();
            let result = match phase {
                "" if request["action"] == "open" => json!({"opened":true}),
                "" if request["action"] == "leave" => {
                    recovery.push("leave".to_owned());
                    json!({})
                }
                "close_mart" | "pc_locate" => json!({}),
                "pc_cleanup" | "pc_closed" => {
                    recovery.push(phase.to_owned());
                    json!({})
                }
                "protect" => json!({"message":"Sem favoritos novos", "in_pc":[1, 0]}),
                "pokemon_prepare" => json!({"count":2}),
                "pokemon_confirm" => {
                    unconfirmed.set(true);
                    json!({})
                }
                "pokemon_result" => json!({"message":"1 Pokémon vendido", "quantity":1, "amount":40, "partial":true}),
                _ => panic!("O Hub prosseguiu após venda parcial: {request}"),
            };
            save_sale(&dir, 1, phase, &result).unwrap();
            Ok(result)
        }).unwrap_err();
        assert!(error.contains("Venda parcial de Pokémon"));
        assert_eq!(recovery, ["pc_cleanup", "pc_closed", "leave"]);
        assert!(unconfirmed.get());
        let history = chrome_dashboard::read(&dir, 1).unwrap().orders;
        assert_eq!(history.len(), 1);
        assert_eq!((history[0].quantity, history[0].amount), (1, Some(40)));
        assert!(history[0].receipt.as_ref().unwrap().partial);
        fs::remove_dir_all(&dir).unwrap();
    }
}
