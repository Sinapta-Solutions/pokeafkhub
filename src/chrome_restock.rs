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
#[cfg(feature = "dev-logs")]
use std::fs::OpenOptions;
use std::fs::{self, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
#[cfg(feature = "dev-logs")]
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
#[cfg(any(feature = "toolbar", feature = "dev-logs"))]
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use std::{env, thread};

#[path = "chrome_restock_offline.rs"]
mod chrome_restock_offline;
pub(crate) use chrome_restock_offline::{offline_enabled, offline_page, set_offline_enabled};

pub const EXTENSION_ORIGIN: &str = "chrome-extension://nfhekdjmacjhgnpdjmafikijidkkamhp/";
const HOST: &str = "io.pokeafk.hub";
const GAME: &str = "https://pokeafk.io";
const IDENTITY_TYPE: &str = "pokeafk.hub.account.identity";
const PARTNERS_TYPE: &str = "pokeafk.hub.twitch.partners";
const SUMMARY_TYPE: &str = "pokeafk.hub.account.summary";
const CONTROL_TYPE: &str = "pokeafk.hub.control";
const ACTIVITY_TYPE: &str = "pokeafk.hub.dev.activity";
const OFFLINE_TYPE: &str = "pokeafk.hub.offline";
const MAX_FRAME: usize = 256 * 1024;
const MAX_POKEMON_ROSTER_ROWS: usize = 64;
const MAX_SAFE_JS_INTEGER: u64 = 9_007_199_254_740_991;
const MARKET_UNAVAILABLE: &str = "O Poké Mart ainda não está disponível.";
const GAME_LOAD_STALLED: &str = "game_load_stalled";
const HUNT_RETURN_AVAILABLE: &str = "hunt_return_available";
const AWAY_REPORT_BLOCKING: &str = "away_report_blocking";
const GAME_LOAD_NOTICE: &str = "O jogo não terminou de carregar.";
const SCREEN_PANEL: &str = "A tela do jogo tem um painel que precisa ser conferido.";
const SCREEN_COVERED: &str = "A tela do jogo está cobrindo o controle esperado.";
#[cfg(feature = "dev-logs")]
const SCREEN_PENDING: &str = "O jogo está com uma confirmação pendente.";
#[cfg(feature = "dev-logs")]
const SCREEN_NOT_CLOSED: &str = "O painel do jogo continuou aberto após clicar em Fechar.";
const NOTICE_COVERED: &str = "O aviso do jogo ainda está cobrindo a tela.";
const AUTO_RETRY_DELAY: u64 = 5 * 60;
const RETURN_CHECK_DELAY: Duration = Duration::from_secs(5);
const LIVE_DISCOVERY_TTL: u64 = 45;
const CHECKOUT_DIAGNOSTIC: &str =
    "A confirmação da compra não apareceu. Confira o estoque antes de repetir.";
const REPLY_TIMEOUT: Duration = Duration::from_secs(35);

fn activity(dir: &Path, account: u8, level: &str, event: &str, message: &str) {
    chrome_activity::emit(dir, Some(account), level, event, message);
}

fn log_live_discovery_failure(dir: &Path, account: u8, code: &'static str) {
    activity(dir, account, "erro", "lives.descoberta", code);
}

const LIVE_DISCOVERY_CODES: &[&str] = &[
    "live_discovery.request.invalid_envelope",
    "live_discovery.content.invalid_envelope",
    "live_discovery.request.duplicate",
    "live_discovery.request.invalid",
    "live_discovery.request.expired",
    "live_discovery.scope.document_changed",
    "live_discovery.scope.account_changed",
    "live_discovery.game.hidden",
    "live_discovery.game.busy",
    "live_discovery.route.tab_query_failed",
    "live_discovery.route.tab_missing",
    "live_discovery.route.tab_multiple",
    "live_discovery.route.tab_loading",
    "live_discovery.route.tab_unavailable",
    "live_discovery.content.prepare_failed",
    "live_discovery.content.unavailable",
    "live_discovery.bridge.content_send_failed",
    "live_discovery.bridge.content_reply_invalid",
    "live_discovery.bridge.game_request_failed",
    "live_discovery.bridge.disconnected",
    "live_discovery.bridge.timeout",
    "live_discovery.panel.locate.ambiguous",
    "live_discovery.panel.locate.unrecognized",
    "live_discovery.panel.read.twitch",
    "live_discovery.panel.read.kick",
    "live_discovery.preflight.identity_changed",
    "live_discovery.preflight.account_changed",
    "live_discovery.preflight.document_missing",
    "live_discovery.preflight.document_changed",
    "live_discovery.preflight.state_unavailable",
    "live_discovery.final_scope.identity_changed",
    "live_discovery.final_scope.account_changed",
    "live_discovery.final_scope.document_missing",
    "live_discovery.final_scope.document_changed",
    "live_discovery.final_scope.state_unavailable",
    "live_discovery.result.scope_changed",
    "live_discovery.result.invalid_schema",
    "live_discovery.result.invalid_catalog",
    "live_discovery.result.not_restored",
];

fn live_discovery_bridge_code(error: &str) -> &'static str {
    match error {
        "A extensão foi desconectada." => "live_discovery.bridge.disconnected",
        "O painel não respondeu. Confira o resultado no jogo antes de repetir." => {
            "live_discovery.bridge.timeout"
        }
        "A conta mudou ou foi desconectada durante a rodada."
        | "A conta mudou ou está desconectada." => "live_discovery.scope.account_changed",
        "Deixe a aba do PokéAFK ativa para continuar." => "live_discovery.game.hidden",
        "Já há uma ação da loja em andamento." => "live_discovery.game.busy",
        "Mantenha apenas uma aba do PokéAFK aberta." => "live_discovery.route.tab_multiple",
        "Abra o PokéAFK em uma aba antes de usar a loja." => "live_discovery.route.tab_missing",
        "A aba do PokéAFK ainda está carregando." => "live_discovery.route.tab_loading",
        "A aba do PokéAFK mudou antes de preparar a extensão."
        | "A extensão não conseguiu preparar a página do PokéAFK."
        | "A página do PokéAFK mudou antes de preparar a extensão."
        | "A página do PokéAFK mudou antes do pedido."
        | "A página do PokéAFK mudou durante o pedido."
        | "A página do jogo mudou durante o pedido." => "live_discovery.scope.document_changed",
        "A página do jogo retornou uma resposta inválida." => {
            "live_discovery.bridge.content_reply_invalid"
        }
        "A busca de lives não está disponível." => "live_discovery.content.unavailable",
        "Pedido da extensão desconhecido ou inválido." => {
            "live_discovery.request.invalid_envelope"
        }
        "Pedido da loja inválido." => "live_discovery.request.invalid",
        "Já há um pedido da loja em andamento." => "live_discovery.game.busy",
        _ => LIVE_DISCOVERY_CODES
            .iter()
            .copied()
            .find(|code| *code == error)
            .unwrap_or("live_discovery.bridge.game_request_failed"),
    }
}

fn live_discovery_log_code(code: &str) -> Option<&'static str> {
    if code == "live_discovery.game.busy" {
        None
    } else {
        Some(
            LIVE_DISCOVERY_CODES
                .iter()
                .copied()
                .find(|known| *known == code)
                .unwrap_or("live_discovery.scan.failed"),
        )
    }
}

fn log_queue_wait(
    dir: &Path,
    account: u8,
    waiting: Routine,
    return_pending: bool,
    review: Option<Review>,
) {
    let routine = match waiting {
        Routine::Purchase => "Compras",
        Routine::Sale => "Vendas",
    };
    let message = if return_pending {
        format!("{routine} na fila · aguardando confirmação do retorno à Hunt.")
    } else if review.is_some() {
        format!("{routine} na fila · aguardando conferência do resultado da operação anterior.")
    } else {
        format!("{routine} na fila · aguardando conclusão da operação anterior e retorno à Hunt.")
    };
    activity(dir, account, "info", "automacao.fila", &message);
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

// Control is a Copy snapshot. Keep the extension's 200 UTF-16 unit limit without truncating.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
struct ReturnTitle([u16; 200]);

impl TryFrom<String> for ReturnTitle {
    type Error = &'static str;

    fn try_from(title: String) -> Result<Self, Self::Error> {
        if title.trim().is_empty() || title.contains('\0') {
            return Err(SCREEN_PANEL);
        }
        let mut units = [0; 200];
        for (index, unit) in title.encode_utf16().enumerate() {
            *units.get_mut(index).ok_or(SCREEN_PANEL)? = unit;
        }
        Ok(Self(units))
    }
}

impl From<ReturnTitle> for String {
    fn from(title: ReturnTitle) -> Self {
        let end = title.0.iter().position(|&unit| unit == 0).unwrap_or(title.0.len());
        String::from_utf16(&title.0[..end]).expect("validated return title")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Control {
    pub prefs: Preferences,
    pub enabled: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    sale_completed: bool,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    queue_waiting: Option<Routine>,
    return_pending: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    return_activity: Option<ActivityKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    return_title: Option<ReturnTitle>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    hunt_return_attempted: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    hunt_return_fallback_attempted: bool,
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
        let was_enabled = match routine {
            Routine::Purchase => self.enabled,
            Routine::Sale => self.sales_enabled(),
        };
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
        if was_enabled != enabled && self.queue_waiting == Some(routine) {
            self.queue_waiting = None;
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
                Job::Review(routine) => Some(Review::from(routine)),
                _ => None,
            };
            if failed.is_none() && checked.is_some() && self.review == checked
                && (!matches!(job, Job::Review(_)) || (started.review == checked
                    && !self.return_pending && !self.enabled && !self.sales_enabled()))
            {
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
                    Routine::Purchase
                        if self.enabled && self.purchase_due == started.purchase_due =>
                    {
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
        if job == Job::Sale
            && failed != Some(Routine::Sale)
            && self.runs_sales()
            && self.sale_due == started.sale_due
        {
            self.sale_due = Some(now + self.sales_interval().as_secs());
        }
        if job == Job::Refill
            && failed.is_none()
            && self.enabled
            && self.purchase_due == started.purchase_due
        {
            self.purchase_due = Some(now + self.prefs.interval().as_secs());
        }
    }

    fn return_check_due(self, now: u64, manual: Option<Job>, has_test: bool, idle_due: bool) -> bool {
        self.return_pending
            && (self.queued_for_return(now).is_some()
                || manual.is_some_and(Job::requires_hunt_return)
                || has_test
                || (idle_due && manual.is_none() && self.return_activity.is_some()))
    }

    fn confirm_return(&mut self) {
        self.return_pending = false;
        self.return_activity = None;
        self.return_title = None;
        self.hunt_return_attempted = false;
        self.hunt_return_fallback_attempted = false;
    }

    fn return_target(&self) -> Value {
        match (self.return_activity, self.return_title) {
            (Some(name), Some(title)) => json!({ "name": name, "title": title }),
            _ => Value::Null,
        }
    }

    fn remember_return(&mut self, activity: ActivityKind, target: &Value) -> Result<(), String> {
        if !self.return_pending || self.return_activity.is_some_and(|old| old != activity)
            || (self.return_title.is_some() && self.return_target() != *target)
        {
            return Err(SCREEN_PANEL.into());
        }
        if !target.is_null() {
            if target["name"] != json!(activity) {
                return Err(SCREEN_PANEL.into());
            }
            self.return_title = Some(serde_json::from_value(target["title"].clone())
                .map_err(|_| SCREEN_PANEL.to_owned())?);
        }
        self.return_activity = Some(activity);
        Ok(())
    }

    fn claim_hunt_return(&mut self, target: &Value, fallback: bool) -> Result<(), String> {
        if !self.return_pending || self.return_activity != Some(ActivityKind::Hunt)
            || self.hunt_return_attempted != fallback || self.hunt_return_fallback_attempted
            || target.is_null() || self.return_target() != *target
        {
            return Err(SCREEN_PANEL.into());
        }
        self.hunt_return_attempted = true;
        self.hunt_return_fallback_attempted = fallback;
        Ok(())
    }

    fn finish_return(
        &mut self,
        job: Job,
        visit: &MarketVisit,
        previous_activity: Option<ActivityKind>,
        verified: bool,
        now: u64,
    ) -> Option<Routine> {
        if job == Job::VerifyReturn
            && (!self.return_pending || self.return_activity != previous_activity)
        {
            return None;
        }
        if job.requires_hunt_return() || job == Job::VerifyReturn {
            let checking = matches!(job, Job::Inspect | Job::Review(_) | Job::SalePreview);
            #[cfg(feature = "dev-logs")]
            let checking = checking || job == Job::TestLoot(0);
            let idle_check = checking
                && visit.closed
                && visit.activity().is_none()
                && previous_activity.is_none();
            if verified || (idle_check && self.queued_for_return(now).is_none()) {
                self.confirm_return();
            } else {
                self.return_pending = true;
                if job.requires_hunt_return() {
                    self.return_activity = Some(
                        visit
                            .activity()
                            .or(previous_activity)
                            .unwrap_or(ActivityKind::Hunt),
                    );
                }
            }
        }
        if job.auto_routine().is_none() && (job.requires_hunt_return() || job == Job::VerifyReturn)
        {
            self.note_return_wait(now)
        } else {
            None
        }
    }

    fn queued_behind(self, job: Job, now: u64) -> Option<Routine> {
        match job {
            Job::Sale if self.enabled && self.purchase_due.is_some_and(|due| due <= now) => {
                Some(Routine::Purchase)
            }
            Job::Refill if self.runs_sales() && self.sale_due.is_some_and(|due| due <= now) => {
                Some(Routine::Sale)
            }
            _ => None,
        }
    }

    fn queued_during(self, started: Self, job: Job, now: u64) -> Option<Routine> {
        match job {
            Job::Sale
                if self.enabled
                    && self.purchase_due == started.purchase_due
                    && self.purchase_due.is_some_and(|due| due <= now) =>
            {
                Some(Routine::Purchase)
            }
            Job::Refill
                if self.runs_sales()
                    && self.sale_due == started.sale_due
                    && self.sale_due.is_some_and(|due| due <= now) =>
            {
                Some(Routine::Sale)
            }
            _ => None,
        }
    }

    fn queued_for_return(self, now: u64) -> Option<Routine> {
        if self.runs_sales() && self.sale_due.is_some_and(|due| due <= now) {
            Some(Routine::Sale)
        } else if self.enabled && self.purchase_due.is_some_and(|due| due <= now) {
            Some(Routine::Purchase)
        } else {
            None
        }
    }

    fn note_return_wait(&mut self, now: u64) -> Option<Routine> {
        if self.queue_waiting.is_some() {
            None
        } else {
            self.note_queue_transition(self.queued_for_return(now))
        }
    }

    fn admit(&mut self, job: Job, now: u64) -> Option<Routine> {
        if let Some(routine) = job.auto_routine()
            && self.queue_waiting == Some(routine)
        {
            self.queue_waiting = None;
        }
        self.note_queue_transition(self.queued_behind(job, now))
    }

    fn note_queue_transition(&mut self, waiting: Option<Routine>) -> Option<Routine> {
        if self.queue_waiting == waiting {
            return None;
        }
        self.queue_waiting = waiting;
        waiting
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
        if self.purchase_due != previous.purchase_due
            && self.queue_waiting == Some(Routine::Purchase)
        {
            self.queue_waiting = None;
        }
        if self.sale_due != previous.sale_due && self.queue_waiting == Some(Routine::Sale) {
            self.queue_waiting = None;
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
        if !self.return_pending {
            self.resume(now);
        }
    }

    fn resume(&mut self, now: u64) {
        if self.paused || self.return_pending || self.queue_waiting.is_some() {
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
        if self.paused || self.return_pending {
            return None;
        }
        self.queued_for_return(now).map(|routine| match routine {
            Routine::Sale => Job::Sale,
            Routine::Purchase => Job::Refill,
        })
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
    operation_id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure_notice: Option<FailureNotice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    return_notice: Option<ReturnNotice>,
    pub message: String,
    pub next: Option<u64>,
    pub purchase_next: Option<u64>,
    pub sale_next: Option<u64>,
    pub character: Option<String>,
    pub(crate) session: Option<String>,
    pub(crate) document_href: Option<String>,
    pub(crate) document_token: Option<String>,
    pub(crate) live: LiveHudSignal,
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
            operation_id: 0,
            failure_notice: None,
            return_notice: None,
            message: "Extensão desconectada".into(),
            next: None,
            purchase_next: None,
            sale_next: None,
            character: None,
            session: None,
            document_href: None,
            document_token: None,
            live: LiveHudSignal::default(),
            email: None,
            level: None,
            avatar: None,
            quotes: BTreeMap::new(),
            results: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LiveHudState {
    #[default]
    Unknown,
    NotEligible,
    Eligible,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LiveHudSignal {
    pub(crate) twitch: LiveHudState,
    pub(crate) kick: LiveHudState,
}

impl LiveHudSignal {
    pub(crate) fn has_eligible(self) -> bool {
        self.twitch == LiveHudState::Eligible || self.kick == LiveHudState::Eligible
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ToastVariant {
    Success,
    Partial,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ReturnNotice {
    routine: Routine,
    variant: ToastVariant,
    activity: ActivityKind,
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
    completed_sale: bool,
    message: String,
    toast: Option<ToastDraft>,
    return_error: Option<String>,
}

impl OperationResult {
    fn finish_trade(
        mut self,
        recorded: bool,
        return_receipt: &mut Option<ToastDraft>,
    ) -> Result<Self, String> {
        self.completed_sale &= recorded;
        if let Some(error) = self.return_error.take() {
            if !recorded || self.toast.is_none() {
                return Err(format!("{} · Falha ao voltar ao jogo: {error}", self.message));
            }
            *return_receipt = self.toast.take();
        }
        Ok(self)
    }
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

struct ExplicitlyUnlockedFile(fs::File);

impl Drop for ExplicitlyUnlockedFile {
    fn drop(&mut self) {
        // An inherited descriptor can outlive this File between fork and exec.
        let _ = self.0.unlock();
    }
}

fn lock_control(dir: &Path) -> io::Result<ExplicitlyUnlockedFile> {
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("identidades-controle.lock"))?;
    lock.lock()?;
    Ok(ExplicitlyUnlockedFile(lock))
}

fn try_lock_control(dir: &Path) -> io::Result<ExplicitlyUnlockedFile> {
    let lock = fs::File::options().write(true).create(true).truncate(false)
        .open(dir.join("identidades-controle.lock"))?;
    match lock.try_lock() {
        Ok(()) => Ok(ExplicitlyUnlockedFile(lock)),
        Err(TryLockError::WouldBlock) => Err(io::ErrorKind::WouldBlock.into()),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

fn try_seat_job(dir: &Path) -> io::Result<Option<ExplicitlyUnlockedFile>> {
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join("seat-job.lock"))?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(ExplicitlyUnlockedFile(lock))),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

fn native_host_lock(dir: &Path, account: u8) -> PathBuf {
    dir.join(format!("conta-{account}.lock"))
}

fn status_file(dir: &Path, account: u8) -> PathBuf {
    dir.join(format!("conta-{account}-status.json"))
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
struct LiveDocumentAuthority {
    character: String,
    session: String,
    href: String,
    token: String,
}

fn live_document_path(dir: &Path, account: u8) -> PathBuf {
    dir.join(format!("conta-{account}-autoridade-lives.json"))
}

fn live_document_lock(dir: &Path, account: u8) -> io::Result<fs::File> {
    fs::File::options().write(true).create(true).truncate(false).mode(0o600)
        .open(dir.join(format!("conta-{account}-autoridade-lives.lock")))
}

fn invalidate_live_document(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(all(feature = "toolbar", feature = "lives-media"))]
pub(crate) fn with_live_document<T>(
    dir: &Path,
    scope: &crate::chrome_lives_auto::Scope,
    effect: impl FnOnce() -> T,
) -> Option<T> {
    let file = live_document_lock(dir, scope.account).ok()?;
    file.try_lock_shared().ok()?;
    let _lock = ExplicitlyUnlockedFile(file);
    let authority: Option<LiveDocumentAuthority> = read(&live_document_path(dir, scope.account));
    let authority = authority?;
    let status = load_lives_status(dir, scope.account);
    if !status.connected || status.session.as_deref() != Some(scope.session.as_str())
        || authority.character != scope.character || authority.session != scope.session
        || authority.href != scope.document_href || authority.token != scope.document_token
    {
        return None;
    }
    Some(effect())
}

#[cfg(all(test, feature = "toolbar", feature = "lives-media"))]
pub(crate) fn fixture_write_live_document(dir: &Path, account: u8, status: &Status) -> io::Result<()> {
    let file = live_document_lock(dir, account)?;
    file.lock()?;
    let _lock = ExplicitlyUnlockedFile(file);
    let authority = status.character.as_ref().zip(status.session.as_ref())
        .zip(status.document_href.as_ref().zip(status.document_token.as_ref()))
        .filter(|_| status.connected)
        .map(|((character, session), (href, token))| LiveDocumentAuthority {
            character: character.clone(), session: session.clone(), href: href.clone(), token: token.clone(),
        });
    atomic_write(&live_document_path(dir, account), &authority)?;
    atomic_write(&status_file(dir, account), status)
}

#[cfg(all(test, feature = "toolbar", feature = "lives-media"))]
#[test]
fn live_document_authority_rejects_rollover_before_mount() -> io::Result<()> {
    use crate::chrome_lives_auto::Scope;
    let dir = env::temp_dir().join(format!("live-document-authority-{}", std::process::id()));
    crate::private_dir(&dir)?;
    let host = fs::File::create(native_host_lock(&dir, 1))?;
    host.try_lock()?;
    let scope = Scope {
        account: 1, character: "Alpha".into(), session: format!("{}:1", std::process::id()),
        document_href: "https://pokeafk.io/".into(), document_token: "doc-a".into(),
    };
    let status = Status {
        connected: true, character: Some(scope.character.clone()), session: Some(scope.session.clone()),
        document_href: Some(scope.document_href.clone()), document_token: Some(scope.document_token.clone()),
        ..Status::default()
    };
    fixture_write_live_document(&dir, 1, &status)?;
    assert_eq!(with_live_document(&dir, &scope, || {
        let writer = live_document_lock(&dir, 1).unwrap();
        assert!(matches!(writer.try_lock(), Err(TryLockError::WouldBlock)));
        true
    }), Some(true));
    atomic_write(&live_document_path(&dir, 1), &LiveDocumentAuthority {
        character: scope.character.clone(), session: scope.session.clone(),
        href: scope.document_href.clone(), token: "doc-b".into(),
    })?;
    assert_eq!(load_lives_status(&dir, 1).document_token.as_deref(), Some("doc-a"));
    assert_eq!(with_live_document(&dir, &scope, || panic!("stale document admitted")), None::<()>);
    host.unlock()?;
    fs::remove_dir_all(dir)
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
    fn quote(self, request: &Value) -> Result<u64, String> {
        request["total"]
            .as_u64()
            .filter(|&price| {
                price > 0 && price <= self.max_total && request["name"] == self.item.name()
                    && request["quantity"] == 1 && request["before"] == self.stock
            })
            .ok_or_else(|| "O estoque ou preço mudou. A compra de teste foi interrompida.".into())
    }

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

#[cfg(feature = "dev-logs")]
const MAX_TEST_LOOT: u8 = 10;

#[derive(Clone, Copy, Serialize, Deserialize)]
enum TestRequest {
    #[serde(rename = "test")]
    Legacy(TestPurchase),
    #[cfg(feature = "dev-logs")]
    Buy(TestPurchase),
    #[cfg(feature = "dev-logs")]
    Quote { item: TestItem, expires: u64 },
    #[cfg(feature = "dev-logs")]
    Loot { cap: u8, expires: u64 },
}

#[derive(Serialize, Deserialize)]
struct TestTicket {
    character: String,
    session: String,
    #[serde(flatten)]
    request: TestRequest,
}

impl TestRequest {
    fn job(self) -> Job {
        match self {
            #[cfg(feature = "dev-logs")]
            Self::Loot { cap, .. } => Job::TestLoot(cap),
            #[cfg(feature = "dev-logs")]
            Self::Quote { .. } => Job::Inspect,
            _ => Job::TestPurchase,
        }
    }

    fn review(self) -> Option<Review> {
        match self {
            #[cfg(feature = "dev-logs")]
            Self::Loot { cap: 0, .. } | Self::Quote { .. } => None,
            #[cfg(feature = "dev-logs")]
            Self::Loot { .. } => Some(Review::Sale),
            _ => Some(Review::Purchase),
        }
    }

    fn purchase(self) -> Option<TestPurchase> {
        match self {
            Self::Legacy(test) => Some(test),
            #[cfg(feature = "dev-logs")]
            Self::Buy(test) => Some(test),
            #[cfg(feature = "dev-logs")]
            _ => None,
        }
    }

    fn valid(self, control: Control) -> bool {
        if self.purchase().is_some_and(|test| test.stock >= 100_000 || test.max_total == 0) {
            return false;
        }
        match self {
            Self::Legacy(test) => test.allowed(control),
            #[cfg(feature = "dev-logs")]
            Self::Buy(TestPurchase { expires, .. }) | Self::Quote { expires, .. }
            | Self::Loot { cap: 0..=MAX_TEST_LOOT, expires } => {
                !control.enabled && !control.sales_enabled()
                    && UNIX_EPOCH.elapsed().is_ok_and(|now| {
                        (1..=90).contains(&expires.saturating_sub(now.as_secs()))
                    })
            }
            #[cfg(feature = "dev-logs")]
            Self::Loot { .. } => false,
        }
    }

    fn allowed(self, control: Control) -> bool {
        !control.paused && control.review.is_none() && !control.return_pending && self.valid(control)
    }

    fn running(self, control: Control) -> bool {
        control.return_pending && control.review == self.review()
            && control.paused == self.review().is_some() && self.valid(control)
    }

    fn finish(self, control: &mut Control, unconfirmed: bool) {
        if !unconfirmed && self.review().is_some() && control.review == self.review() {
            control.paused = false;
            control.review = None;
        }
    }
}

#[cfg(feature = "dev-logs")]
pub fn queue_test_quote(dir: &Path, account: u8, item: TestItem) -> Result<(), String> {
    queue_test(dir, account, TestRequest::Quote { item, expires: epoch_seconds() + 90 })
}

#[cfg(feature = "dev-logs")]
pub fn queue_test_loot(dir: &Path, account: u8, cap: u8) -> Result<(), String> {
    if cap > MAX_TEST_LOOT {
        return Err(format!("Informe um limite de 0 a {MAX_TEST_LOOT} itens de loot."));
    }
    queue_test(dir, account, TestRequest::Loot { cap, expires: epoch_seconds() + 90 })
}

pub fn queue_test_purchase(
    dir: &Path,
    account: u8,
    item: TestItem,
    stock: u32,
    max_total: u64,
) -> Result<(), String> {
    if stock >= 100_000 || max_total == 0 {
        return Err("Conta, estoque ou teto da compra de teste inválido.".into());
    }
    let test = TestPurchase { item, stock, max_total, expires: epoch_seconds() + 90 };
    #[cfg(feature = "dev-logs")]
    let request = TestRequest::Buy(test);
    #[cfg(not(feature = "dev-logs"))]
    let request = TestRequest::Legacy(test);
    queue_test(dir, account, request)
}

fn queue_test(dir: &Path, account: u8, request: TestRequest) -> Result<(), String> {
    if !(1..=4).contains(&account) {
        return Err("Conta inválida.".into());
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
    edit_control(dir, account, &character, |control| {
        if !status.connected || status.busy || status.paused || identity_busy(dir, &character)
            || path.try_exists().map_err(|e| e.to_string())?
        {
            return Err("A conta precisa estar conectada, livre e com Auto desligado.".into());
        }
        #[cfg(not(feature = "dev-logs"))]
        let TestRequest::Legacy(test) = request;
        #[cfg(not(feature = "dev-logs"))]
        test.item.set_target(&mut control.prefs, test.stock + 1);
        if !request.allowed(*control) {
            return Err("Confira as pendências e desligue o Auto antes do teste.".into());
        }
        atomic_write(&path, &TestTicket {
            character: character.clone(), session, request,
        }).map_err(|e| e.to_string())
    })?;
    println!("Conta {account} · pedido de teste enviado. Confira o resultado no Hub.");
    Ok(())
}

fn claim_test(
    dir: &Path,
    account: u8,
    character: &str,
    session: &str,
) -> io::Result<Option<TestRequest>> {
    let path = test_file(dir, account);
    match fs::read(&path) {
        Ok(bytes) => {
            // Consume the request before sending any browser action, including after a reconnect.
            fs::remove_file(&path)?;
            let ticket: TestTicket = serde_json::from_slice(&bytes)?;
            if ticket.character != character || ticket.session != session {
                return Ok(None);
            }
            Ok(Some(ticket.request))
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
pub(crate) fn load_lives_status(dir: &Path, account: u8) -> Status {
    let status = load_status(dir, account);
    if !status.connected {
        return status;
    }
    let Some(pid) = status.session.as_deref()
        .and_then(|session| session.split_once(':'))
        .and_then(|(pid, _)| pid.parse::<u32>().ok())
        .filter(|pid| *pid != 0)
    else {
        return Status::default();
    };
    // A forced exit releases the writer's lock but can leave connected status on disk.
    let running = fs::File::open(native_host_lock(dir, account)).is_ok_and(|lock| {
        matches!(lock.try_lock_shared(), Err(TryLockError::WouldBlock))
            && Path::new("/proc").join(pid.to_string()).exists()
    });
    if running { status } else { Status::default() }
}

#[cfg(feature = "toolbar")]
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LivePlaybackPreference {
    account: u8,
    character: String,
    enabled: bool,
}

#[cfg(feature = "toolbar")]
fn live_playback_preference_file(dir: &Path, account: u8) -> PathBuf {
    // The old lives-auto file belongs to the channel discovery flow and strict older readers.
    dir.join(format!("conta-{account}-lives-playback.json"))
}

#[cfg(feature = "toolbar")]
pub(crate) fn live_playback_preference(dir: &Path, account: u8, character: &str) -> bool {
    playback_setting(dir, account, Some(character))
}

#[cfg(feature = "toolbar")]
pub(crate) fn playback_setting(dir: &Path, account: u8, character: Option<&str>) -> bool {
    if !(1..=4).contains(&account) {
        return false;
    }
    let mut bytes = Vec::new();
    let Ok(file) = fs::File::open(live_playback_preference_file(dir, account)) else {
        return false;
    };
    if file.take(1025).read_to_end(&mut bytes).is_err() || bytes.len() > 1024 {
        return false;
    }
    serde_json::from_slice::<LivePlaybackPreference>(&bytes).is_ok_and(|preference| {
        preference.enabled && preference.account == account
            && !preference.character.is_empty() && preference.character.chars().count() <= 80
            && !preference.character.chars().any(char::is_control)
            && character.is_none_or(|expected| expected == preference.character)
    })
}

#[cfg(feature = "toolbar")]
pub(crate) fn save_live_playback_preference(
    dir: &Path,
    account: u8,
    character: &str,
    session: &str,
    enabled: bool,
) -> io::Result<()> {
    if !(1..=4).contains(&account)
        || character.is_empty()
        || character.chars().count() > 80
        || character.chars().any(char::is_control)
        || session.is_empty()
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let current = load_status(dir, account);
    if !current.connected
        || current.character.as_deref() != Some(character)
        || current.session.as_deref() != Some(session)
    {
        return Err(io::ErrorKind::NotConnected.into());
    }
    atomic_write(
        &live_playback_preference_file(dir, account),
        &LivePlaybackPreference {
            account,
            character: character.to_owned(),
            enabled,
        },
    )
}

#[cfg(all(test, feature = "toolbar"))]
#[test]
fn live_playback_preference_ignores_legacy_files_and_rejects_wrong_scope() {
    let dir = env::temp_dir().join(format!("pokehub-auto-state-{}", std::process::id()));
    crate::private_dir(&dir).unwrap();
    let legacy = dir.join("conta-1-lives-auto.json");
    let legacy_value = json!({"account":1,"character":"Treinador A","enabled":true,
        "session":"session-a","last_scan":null,"seen_urls":[]});
    atomic_write(&legacy, &legacy_value).unwrap();
    assert!(!live_playback_preference(&dir, 1, "Treinador A"));
    let first = Status {
        connected: true,
        character: Some("Treinador A".into()),
        session: Some("session-a".into()),
        ..Status::default()
    };
    atomic_write(&status_file(&dir, 1), &first).unwrap();
    assert!(save_live_playback_preference(&dir, 1, "Treinador A", "old-session", true).is_err());
    save_live_playback_preference(&dir, 1, "Treinador A", "session-a", true).unwrap();
    assert!(live_playback_preference(&dir, 1, "Treinador A"));
    assert!(!live_playback_preference(&dir, 1, "Outro treinador"));
    assert!(!live_playback_preference(&dir, 2, "Treinador A"));
    assert_eq!(read::<Value>(&legacy), legacy_value);
    let path = live_playback_preference_file(&dir, 1);
    fs::write(&path, vec![b' '; 1025]).unwrap();
    assert!(!live_playback_preference(&dir, 1, "Treinador A"));
    fs::remove_dir_all(dir).unwrap();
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

pub(crate) fn parked_summary_character(dir: &Path, account: u8) -> Option<String> {
    let settings = chrome_restock_offline::snapshot(dir).ok()?;
    if !settings.away || !settings.enabled.get(usize::from(account.checked_sub(1)?)).copied()? {
        return None;
    }
    let state = chrome_restock_offline::read_account_state(dir, account).ok()??;
    use chrome_restock_offline::Phase::{Parking, Parked};
    (matches!(state.phase, Parking | Parked) && state.visit == settings.visit)
        .then_some(state.character)
}

fn retaining_summary_on_departure(
    parked: Option<&str>, previous: Option<&str>, next: Option<&str>,
) -> bool {
    // The game document departs before the offline page can acknowledge the visit.
    next.is_none() && parked.is_some_and(|owner| previous.is_none_or(|prior| prior == owner))
}

#[cfg(feature = "toolbar")]
pub(crate) fn load_parked_schedule(
    dir: &Path,
    account: u8,
    status: &Status,
) -> Option<(Control, Status)> {
    if status.connected {
        return None;
    }
    let index = usize::from(account.checked_sub(1)?);
    let settings = chrome_restock_offline::snapshot(dir).ok()?;
    if !settings.away || !settings.enabled.get(index).copied()? {
        return None;
    }
    let state = chrome_restock_offline::read_account_state(dir, account).ok()??;
    if state.phase != chrome_restock_offline::Phase::Parked || state.visit != settings.visit {
        return None;
    }
    let controls = read_controls(dir).ok()?;
    let control = control_for(dir, account, Some(controls.get(&state.character)?));
    let mut schedule = status.clone();
    control.publish(&mut schedule);
    Some((control, schedule))
}

#[cfg(feature = "toolbar")]
pub(crate) fn live_catalog_discovery_ready(dir: &Path, account: u8, status: &Status) -> bool {
    let Some(character) = status.character.as_deref().filter(|_| status.connected) else {
        return false;
    };
    if !(1..=4).contains(&account)
        || status.busy
        || status.paused
        || status
            .session
            .as_deref()
            .is_none_or(|session| session.is_empty() || session.len() > 128)
        || !matches!((&status.document_href, &status.document_token), (Some(href), Some(token))
            if valid_discovery_document(&LiveDiscoveryDocument { href: href.clone(), token: token.clone() }))
        || (1..=4).filter(|slot| *slot != account).any(|slot| {
            let other = load_status(dir, slot);
            other.busy && other.character.as_deref() == Some(character)
        })
        || identity_busy(dir, character)
        || test_file(dir, account).exists()
        || vote_file(dir, account).exists()
        || chrome_update::is_requested(dir).unwrap_or(true)
    {
        return false;
    }
    load_control(dir, account, status).is_ok_and(|control| {
        !control.paused
            && !control.return_pending
            && control.review.is_none()
            && control.scheduled(epoch_seconds()).is_none()
    })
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

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LiveDiscoveryTicket {
    pub(crate) id: String,
    pub(crate) account: u8,
    pub(crate) session: String,
    #[serde(default)]
    document_href: Option<String>,
    #[serde(default)]
    document_token: Option<String>,
    expires: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LiveDiscoveryStatus {
    Complete,
    Unknown,
    Failed,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LiveCatalogTimes {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) twitch: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) kick: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) feed: Option<u64>,
}

impl LiveCatalogTimes {
    fn valid_feed(&self, scan_id: &str, captured_at: u64) -> bool {
        self.feed.is_none_or(|at| {
            scan_id.starts_with("feedv1-") && at > 0
                && self.twitch.zip(self.kick).is_some_and(|(a, b)| a.min(b) == at)
                && captured_at.checked_sub(at).is_some_and(|age| age < 180_000)
        })
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LiveDiscoveryResult {
    pub(crate) id: String,
    pub(crate) account: u8,
    pub(crate) session: String,
    pub(crate) expires: u64,
    pub(crate) document_href: String,
    pub(crate) document_token: String,
    pub(crate) status: LiveDiscoveryStatus,
    pub(crate) restored: bool,
    pub(crate) twitch: Vec<String>,
    pub(crate) kick: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) viewers: BTreeMap<String, u32>,
    #[serde(default)]
    pub(crate) platform_captured_at: LiveCatalogTimes,
}

#[cfg(feature = "toolbar")]
impl LiveDiscoveryResult {
    // poll_live_discovery checks the request deadline once. Each platform dates its own catalog.
    pub(crate) fn matches_live_scope(&self, account: u8, status: &Status) -> bool {
        self.account == account
            && status.connected
            && status.session.as_deref() == Some(self.session.as_str())
            && status.document_href.as_deref() == Some(self.document_href.as_str())
            && status.document_token.as_deref() == Some(self.document_token.as_str())
            && self.status != LiveDiscoveryStatus::Failed
            && self.restored
    }
}

fn live_discovery_request_file(dir: &Path, account: u8) -> PathBuf {
    dir.join(format!("conta-{account}-buscar-lives.json"))
}

fn live_discovery_result_file(dir: &Path, account: u8) -> PathBuf {
    dir.join(format!("conta-{account}-buscar-lives-resultado.json"))
}

fn live_discovery_cancel_file(dir: &Path, account: u8) -> PathBuf {
    dir.join(format!("conta-{account}-buscar-lives-cancelamento.json"))
}

fn live_discovery_completed_file(dir: &Path, account: u8) -> PathBuf {
    dir.join(format!("conta-{account}-buscar-lives-concluido.json"))
}

fn live_discovery_completed(dir: &Path, ticket: &LiveDiscoveryTicket) -> io::Result<bool> {
    match fs::read(live_discovery_completed_file(dir, ticket.account)) {
        Ok(bytes) => serde_json::from_slice::<String>(&bytes).map(|id| id == ticket.id)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn live_discovery_owner_file(dir: &Path, account: u8) -> PathBuf {
    dir.join(format!("conta-{account}-buscar-lives-dono.json"))
}

#[cfg(test)]
fn lock_live_discovery(dir: &Path, account: u8) -> io::Result<ExplicitlyUnlockedFile> {
    let lock = fs::File::options().write(true).create(true).truncate(false).mode(0o600)
        .open(dir.join(format!("conta-{account}-buscar-lives.lock")))?;
    lock.lock()?;
    Ok(ExplicitlyUnlockedFile(lock))
}

fn try_lock_live_discovery(dir: &Path, account: u8) -> io::Result<ExplicitlyUnlockedFile> {
    let lock = fs::File::options().write(true).create(true).truncate(false).mode(0o600)
        .open(dir.join(format!("conta-{account}-buscar-lives.lock")))?;
    match lock.try_lock() {
        Ok(()) => Ok(ExplicitlyUnlockedFile(lock)),
        Err(TryLockError::WouldBlock) => Err(io::ErrorKind::WouldBlock.into()),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

fn live_discovery_owner(dir: &Path, account: u8) -> io::Result<Option<LiveDiscoveryTicket>> {
    match fs::read(live_discovery_owner_file(dir, account)) {
        Ok(bytes) => {
            let owner: LiveDiscoveryTicket = serde_json::from_slice(&bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
            if owner.account != account || !live_discovery_id(&owner.id) || owner.session.is_empty() {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "Dono de busca inválido."));
            }
            Ok(Some(owner))
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn live_discovery_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

pub(crate) fn valid_live_channel_urls(platform: &str, urls: &[String]) -> bool {
    if urls.len() > 64 {
        return false;
    }
    let prefix = match platform {
        "twitch" => "https://www.twitch.tv/",
        "kick" => "https://kick.com/",
        _ => return false,
    };
    let mut seen = HashSet::new();
    urls.iter().all(|url| {
        let Some(channel) = url.strip_prefix(prefix) else {
            return false;
        };
        !channel.is_empty()
            && channel.len() <= 25
            && channel.bytes().all(|byte| match platform {
                "twitch" => byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_',
                "kick" => {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                }
                _ => false,
            })
            && seen.insert(channel)
    })
}

fn live_ticket_matches(left: &LiveDiscoveryTicket, right: &LiveDiscoveryTicket) -> bool {
    left.id == right.id && left.account == right.account && left.session == right.session
        && left.document_href == right.document_href && left.document_token == right.document_token
        && left.expires == right.expires
}

#[derive(Debug)]
pub(crate) enum LiveDiscoveryRequestError { Busy, ScopeChanged, Failed }

impl From<&str> for LiveDiscoveryRequestError {
    fn from(_: &str) -> Self { Self::Failed }
}

fn request_lock_error(error: io::Error) -> LiveDiscoveryRequestError {
    if error.kind() == io::ErrorKind::WouldBlock { LiveDiscoveryRequestError::Busy }
    else { LiveDiscoveryRequestError::Failed }
}

pub(crate) fn request_live_discovery(
    dir: &Path,
    account: u8,
    expected: &Status,
) -> Result<LiveDiscoveryTicket, LiveDiscoveryRequestError> {
    if !(1..=4).contains(&account) {
        return Err("Selecione uma Conta disponível.".into());
    }
    let _admission = chrome_update::try_job(dir).map_err(|_| LiveDiscoveryRequestError::Failed)?
        .ok_or(LiveDiscoveryRequestError::Busy)?;
    let _control = try_lock_control(dir).map_err(request_lock_error)?;
    let _seat = try_seat_job(dir).map_err(|_| LiveDiscoveryRequestError::Failed)?
        .ok_or(LiveDiscoveryRequestError::Busy)?;
    let _mailbox = try_lock_live_discovery(dir, account).map_err(request_lock_error)?;
    let status = load_status(dir, account);
    if status.character != expected.character || status.session != expected.session
        || status.document_href != expected.document_href || status.document_token != expected.document_token
    {
        return Err(LiveDiscoveryRequestError::ScopeChanged);
    }
    if !live_catalog_discovery_ready(dir, account, &status) {
        return Err("A Conta ou o Jogo ainda não está livre para atualizar as lives.".into());
    }
    let session = status
        .session
        .filter(|session| {
            status.connected && !status.busy && !session.is_empty() && session.len() <= 128
        })
        .ok_or("A Conta precisa estar conectada e livre para buscar lives.")?;
    let (document_href, document_token) = match (&status.document_href, &status.document_token) {
        (Some(href), Some(token))
            if valid_discovery_document(&LiveDiscoveryDocument {
                href: href.clone(),
                token: token.clone(),
            }) =>
        {
            (Some(href.clone()), Some(token.clone()))
        }
        (None, None) => return Err("A página do jogo ainda não está confirmada.".into()),
        _ => return Err("A página do jogo ainda não está confirmada.".into()),
    };
    let now = epoch_seconds();
    let previous_owner = live_discovery_owner(dir, account).map_err(|_| "Não foi possível verificar a busca anterior.")?;
    let request = live_discovery_request_file(dir, account);
    if request.exists() {
        let bytes = fs::read(&request).map_err(|_| "Não foi possível verificar a busca anterior.")?;
        let fresh = serde_json::from_slice::<LiveDiscoveryTicket>(&bytes).ok()
            .is_some_and(|ticket| ticket.expires > now);
        if fresh {
            return Err("Já há uma busca de lives em andamento.".into());
        }
        fs::remove_file(&request).map_err(|_| "Não foi possível limpar uma busca expirada.")?;
    }
    let result = live_discovery_result_file(dir, account);
    if result.exists() {
        let bytes = fs::read(&result).map_err(|_| "Não foi possível verificar o resultado anterior.")?;
        let old = serde_json::from_slice::<LiveDiscoveryResult>(&bytes)
            .map_err(|_| "Não foi possível verificar o resultado anterior.")?;
        if old.expires > now {
            let found = old;
            let owner_matches = previous_owner.as_ref().filter(|owner|
                owner.id == found.id && owner.account == found.account
                    && owner.session == found.session && owner.expires == found.expires);
            if previous_owner.as_ref().is_some_and(|owner| owner.id == found.id
                && (owner_matches.is_none() || (found.status != LiveDiscoveryStatus::Failed
                    && (owner.document_href.as_deref() != Some(found.document_href.as_str())
                        || owner.document_token.as_deref() != Some(found.document_token.as_str()))))) {
                return Err("Não foi possível verificar o resultado anterior.".into());
            }
            let old_document_valid = found.status != LiveDiscoveryStatus::Failed && found.restored
                && valid_discovery_document(&LiveDiscoveryDocument {
                    href: found.document_href.clone(), token: found.document_token.clone(),
                });
            let superseded = found.account == account && !found.session.is_empty() && (found.session != session
                || (old_document_valid
                    && (Some(found.document_href.as_str()) != document_href.as_deref()
                        || Some(found.document_token.as_str()) != document_token.as_deref()))
                || owner_matches.is_some_and(|owner|
                    owner.document_href.as_ref().zip(owner.document_token.as_ref()).is_some_and(|(href, token)|
                        valid_discovery_document(&LiveDiscoveryDocument { href: href.clone(), token: token.clone() })
                            && (owner.document_href != document_href || owner.document_token != document_token))));
            if !superseded { return Err("Já há um resultado de lives aguardando leitura.".into()); }
            if previous_owner.as_ref().is_some_and(|owner| owner.id != found.id
                && owner.expires > now && !live_discovery_cancelled(dir, owner)) {
                return Err("Já há uma busca de lives em andamento.".into());
            }
            if !live_discovery_id(&found.id) { return Err("Não foi possível verificar o resultado anterior.".into()); }
            atomic_write(&live_discovery_completed_file(dir, account), &found.id)
                .map_err(|_| "Não foi possível concluir a busca anterior.")?;
            fs::remove_file(&result).map_err(|_| "Não foi possível limpar um resultado anterior.")?;
        } else {
            fs::remove_file(&result).map_err(|_| "Não foi possível limpar um resultado expirado.")?;
        }
    }
    let ticket = LiveDiscoveryTicket {
        id: format!(
            "feedv1-{:x}-{:x}-{account}",
            std::process::id(),
            UNIX_EPOCH.elapsed().unwrap_or_default().as_nanos()
        ),
        account,
        session,
        document_href,
        document_token,
        expires: now + LIVE_DISCOVERY_TTL,
    };
    if !live_discovery_id(&ticket.id) {
        return Err("Não foi possível iniciar a busca de lives.".into());
    }
    let owner = live_discovery_owner_file(dir, account);
    atomic_write(&owner, &ticket).map_err(|_| "Não foi possível iniciar a busca de lives.")?;
    if atomic_write(&request, &ticket).is_err() {
        let rollback = match previous_owner {
            Some(previous) => atomic_write(&owner, &previous),
            None => fs::remove_file(&owner),
        };
        if rollback.is_err() { return Err("Não foi possível restaurar a busca anterior.".into()); }
        return Err("Não foi possível iniciar a busca de lives.".into());
    }
    Ok(ticket)
}

fn live_result_matches(result: &LiveDiscoveryResult, ticket: &LiveDiscoveryTicket) -> bool {
    result.id == ticket.id && result.account == ticket.account && result.session == ticket.session
        && result.expires == ticket.expires
        && (result.status == LiveDiscoveryStatus::Failed
            || (Some(result.document_href.as_str()) == ticket.document_href.as_deref()
                && Some(result.document_token.as_str()) == ticket.document_token.as_deref()))
}

#[cfg(test)]
static LIVE_POLL_TEST_BARRIER: std::sync::Mutex<Option<(PathBuf, std::sync::Arc<std::sync::Barrier>, std::sync::Arc<std::sync::Barrier>)>> = std::sync::Mutex::new(None);

pub(crate) fn poll_live_discovery(
    dir: &Path,
    ticket: &LiveDiscoveryTicket,
) -> io::Result<Option<LiveDiscoveryResult>> {
    let _mailbox = try_lock_live_discovery(dir, ticket.account)?;
    let owner = live_discovery_owner(dir, ticket.account)?;
    if owner.as_ref().is_some_and(|owner| !live_ticket_matches(owner, ticket)) {
        return Ok(None);
    }
    let path = live_discovery_result_file(dir, ticket.account);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let result: LiveDiscoveryResult = serde_json::from_slice(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if !live_result_matches(&result, ticket)
        || (result.status == LiveDiscoveryStatus::Failed && owner.is_none()) { return Ok(None); }
    #[cfg(test)]
    let test_barrier = LIVE_POLL_TEST_BARRIER.lock().unwrap().as_ref()
        .filter(|(watched, _, _)| watched == &path).map(|(_, a, b)| (a.clone(), b.clone()));
    #[cfg(test)]
    if let Some((entered, resume)) = test_barrier {
        entered.wait();
        resume.wait();
    }
    atomic_write(&live_discovery_completed_file(dir, ticket.account), &ticket.id)?;
    fs::remove_file(path)?;
    let current = load_status(dir, ticket.account);
    let connected_session_matches =
        current.connected && current.session.as_deref() == Some(ticket.session.as_str());
    let document_matches = if result.status == LiveDiscoveryStatus::Failed {
        match (
            ticket.document_href.as_deref(),
            ticket.document_token.as_deref(),
        ) {
            (Some(href), Some(token)) => {
                current.document_href.as_deref() == Some(href)
                    && current.document_token.as_deref() == Some(token)
            }
            (None, None) => current.document_href.is_none() && current.document_token.is_none(),
            _ => false,
        }
    } else {
        match (
            ticket.document_href.as_deref(),
            ticket.document_token.as_deref(),
        ) {
            (Some(href), Some(token)) => {
                result.document_href == href
                    && result.document_token == token
                    && current.document_href.as_deref() == Some(href)
                    && current.document_token.as_deref() == Some(token)
            }
            (None, None) => match (
                current.document_href.as_deref(),
                current.document_token.as_deref(),
            ) {
                (Some(href), Some(token)) => {
                    result.document_href == href && result.document_token == token
                }
                (None, None) => true,
                _ => false,
            },
            _ => false,
        }
    };
    let valid = result.expires == ticket.expires
        && result.expires > epoch_seconds()
        && live_discovery_id(&result.id)
        && (1..=4).contains(&result.account)
        && result.session == ticket.session
        && connected_session_matches
        && document_matches
        && result.viewers.len() <= 128
        && result.platform_captured_at.valid_feed(&ticket.id, UNIX_EPOCH.elapsed().unwrap_or_default().as_millis() as u64)
        && [result.platform_captured_at.twitch, result.platform_captured_at.kick].into_iter().flatten()
            .all(|at| at > 0 && at <= epoch_seconds().saturating_mul(1000).saturating_add(5_000))
        && result.viewers.keys().all(|url| result.twitch.contains(url) || result.kick.contains(url))
        && match result.status {
            LiveDiscoveryStatus::Complete => {
                result.restored
                    && valid_discovery_document(&LiveDiscoveryDocument {
                        href: result.document_href.clone(),
                        token: result.document_token.clone(),
                    })
                    && valid_live_channel_urls("twitch", &result.twitch)
                    && valid_live_channel_urls("kick", &result.kick)
            }
            LiveDiscoveryStatus::Unknown => {
                result.restored
                    && valid_discovery_document(&LiveDiscoveryDocument {
                        href: result.document_href.clone(),
                        token: result.document_token.clone(),
                    })
                    && valid_live_channel_urls("twitch", &result.twitch)
                    && valid_live_channel_urls("kick", &result.kick)
            }
            LiveDiscoveryStatus::Failed => {
                !result.restored
                    && result.twitch.is_empty()
                    && result.kick.is_empty()
                    && result.document_href.is_empty()
                    && result.document_token.is_empty()
            }
        };
    Ok(valid.then_some(result))
}

#[cfg(test)]
static LIVE_CANCEL_TEST_BARRIER: std::sync::Mutex<Option<(PathBuf, String, std::sync::Arc<std::sync::Barrier>, std::sync::Arc<std::sync::Barrier>)>> = std::sync::Mutex::new(None);

pub(crate) fn cancel_live_discovery(dir: &Path, ticket: &LiveDiscoveryTicket) -> io::Result<()> {
    let _mailbox = try_lock_live_discovery(dir, ticket.account)?;
    let owner = live_discovery_owner(dir, ticket.account)?;
    if owner.as_ref().is_some_and(|owner| !live_ticket_matches(owner, ticket)) {
        return Ok(());
    }
    if owner.is_none() {
        match fs::read(live_discovery_cancel_file(dir, ticket.account)) {
            Ok(bytes) if serde_json::from_slice::<String>(&bytes).ok().as_deref() != Some(ticket.id.as_str()) =>
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, "Cancelamento anterior aguardando confirmação.")),
            Ok(_) => {},
            Err(error) if error.kind() == io::ErrorKind::NotFound => {},
            Err(error) => return Err(error),
        }
    }
    #[cfg(test)]
    let test_barrier = LIVE_CANCEL_TEST_BARRIER.lock().unwrap().as_ref()
        .filter(|(watched, id, _, _)| watched == dir && id == &ticket.id)
        .map(|(_, _, a, b)| (a.clone(), b.clone()));
    #[cfg(test)]
    if let Some((entered, resume)) = test_barrier { entered.wait(); resume.wait(); }
    let request = live_discovery_request_file(dir, ticket.account);
    let result = live_discovery_result_file(dir, ticket.account);
    let read = |path: &Path| -> io::Result<Option<Vec<u8>>> {
        match fs::read(path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    };
    let request_bytes = read(&request)?;
    let result_bytes = read(&result)?;
    let remove_request = if let Some(bytes) = request_bytes.as_ref() {
        let found: LiveDiscoveryTicket = serde_json::from_slice(bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if found.id == ticket.id && !live_ticket_matches(&found, ticket) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Pedido de busca ambíguo."));
        }
        live_ticket_matches(&found, ticket)
    } else { false };
    let remove_result = if let Some(bytes) = result_bytes.as_ref() {
        let found: LiveDiscoveryResult = serde_json::from_slice(bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if found.id == ticket.id && (!live_result_matches(&found, ticket)
            || (found.status == LiveDiscoveryStatus::Failed && owner.is_none())) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Resultado de busca ambíguo."));
        }
        live_result_matches(&found, ticket)
    } else { false };
    atomic_write(&live_discovery_cancel_file(dir, ticket.account), &ticket.id)?;
    if remove_request { fs::remove_file(request)?; }
    if remove_result { fs::remove_file(result)?; }
    Ok(())
}

fn live_discovery_cancelled(dir: &Path, ticket: &LiveDiscoveryTicket) -> bool {
    fs::read(live_discovery_cancel_file(dir, ticket.account))
        .ok()
        .filter(|bytes| bytes.len() <= 128)
        .and_then(|bytes| serde_json::from_slice::<String>(&bytes).ok())
        .is_some_and(|id| id == ticket.id)
}

fn clear_live_discovery_cancel(dir: &Path, ticket: &LiveDiscoveryTicket) -> io::Result<()> {
    let _mailbox = try_lock_live_discovery(dir, ticket.account)?;
    if live_discovery_owner(dir, ticket.account)?.as_ref().is_some_and(|owner| live_ticket_matches(owner, ticket)) {
        return Ok(());
    }
    clear_live_discovery_cancel_locked(dir, ticket)
}

fn clear_live_discovery_cancel_locked(dir: &Path, ticket: &LiveDiscoveryTicket) -> io::Result<()> {
    if live_discovery_cancelled(dir, ticket) {
        match fs::remove_file(live_discovery_cancel_file(dir, ticket.account)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum DrawerRequest {
    State {},
    Set { field: DrawerField, value: Value },
    Auto { routine: Routine, enabled: bool },
    Inspect {},
    Review { routine: Routine },
    Sales { settings: Sales },
    SalePreview {},
    Asset { name: DrawerAsset },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Routine {
    Purchase,
    Sale,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum ActivityKind {
    Hunt,
    Fish,
}

impl ActivityKind {
    fn from_str(value: &str) -> Option<Self> {
        match value {
            "hunt" => Some(Self::Hunt),
            "fish" => Some(Self::Fish),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReturnVerification {
    restored: bool,
    activity: ActivityKind,
    market_open: bool,
    return_visible: bool,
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
    Consultation,
    Purchase,
    PurchaseReview,
    Sale,
    SaleReview,
}

impl FailureNotice {
    fn for_job(job: Job, routine: Routine, review: Option<Review>) -> Self {
        match (routine, review) {
            (Routine::Purchase, Some(Review::Purchase)) => Self::PurchaseReview,
            (Routine::Sale, Some(Review::Sale)) => Self::SaleReview,
            _ if matches!(job, Job::Inspect | Job::SalePreview) => Self::Consultation,
            #[cfg(feature = "dev-logs")]
            _ if job == Job::TestLoot(0) => Self::Consultation,
            (Routine::Purchase, _) => Self::Purchase,
            (Routine::Sale, _) => Self::Sale,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Consultation => "Não foi possível concluir a consulta",
            Self::Purchase => "Compra não concluída",
            Self::PurchaseReview => "Compra sem confirmação",
            Self::Sale => "Venda não concluída",
            Self::SaleReview => "Venda sem confirmação",
        }
    }

    fn diagnostic(self, checkout_failed: bool) -> Option<Diagnostic> {
        Some(match self {
            Self::Consultation => return None,
            Self::Purchase | Self::PurchaseReview if checkout_failed => {
                Diagnostic::PurchaseCheckout
            }
            Self::Purchase => Diagnostic::Purchase,
            Self::PurchaseReview => Diagnostic::PurchaseReceipt,
            Self::Sale => Diagnostic::Sale,
            Self::SaleReview => Diagnostic::SaleReceipt,
        })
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
            if !control.sale_completed && matches!(
                request,
                DrawerRequest::Auto { routine: Routine::Purchase, enabled: true }
                | DrawerRequest::Set { field: DrawerField::Hours | DrawerField::BallKind
                    | DrawerField::BallTarget | DrawerField::PotionKind
                    | DrawerField::PotionTarget | DrawerField::ReviveTarget, .. }
            ) {
                return Err("Conclua uma venda em Vendas para liberar as compras.".into());
            }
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
                DrawerRequest::Inspect {} => {
                    if matches!(manual, Some(Job::Review(_))) {
                        return Err("A conferência já está aguardando execução.".into());
                    }
                    *manual = Some(Job::Inspect);
                }
                DrawerRequest::Review { routine } => {
                    if !control.paused || control.review != Some(Review::from(routine))
                        || control.return_pending || control.enabled || control.sales_enabled()
                        || status.busy || identity_busy(dir, character) || manual.is_some()
                    {
                        return Err("Não foi possível iniciar a conferência desta revisão.".into());
                    }
                    *manual = Some(Job::Review(routine));
                }
                DrawerRequest::SalePreview {} => {
                    if matches!(manual, Some(Job::Review(_))) {
                        return Err("A conferência já está aguardando execução.".into());
                    }
                    *manual = Some(Job::SalePreview);
                }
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
        "sale_completed": connected && control.sale_completed,
        "sales_enabled": control.sales_enabled(), "sales_hours": control.sales_hours(),
        "drawer_left": control.drawer_left, "connected": connected, "busy": connected && status.busy,
        "paused": connected && control.paused, "failed": connected && status.failed,
        "operation_id": connected.then_some(status.operation_id),
        "failure_notice": if connected { status.failure_notice } else { None },
        "return_notice": if connected { status.return_notice } else { None },
        "review": if connected { control.review } else { None },
        "return_pending": connected && control.return_pending,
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

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum LiveDiscoveryPlatform {
    Twitch,
    Kick,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
enum LiveDiscoveryReply {
    Catalog {
        scan_id: String,
        document_href: String,
        document_token: String,
        restored: bool,
        twitch: Vec<String>,
        kick: Vec<String>,
        #[serde(default)]
        viewers: BTreeMap<String, u32>,
        unknown_platforms: Vec<LiveDiscoveryPlatform>,
        captured_at: u64,
        #[serde(default)]
        platform_captured_at: Option<LiveCatalogTimes>,
    },
}

impl LiveDiscoveryReply {
    fn scope(&self) -> (&str, &str, &str) {
        match self {
            Self::Catalog {
                scan_id,
                document_href,
                document_token,
                ..
            } => (scan_id, document_href, document_token),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LiveDiscoveryDocument {
    href: String,
    token: String,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
struct Pointer {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

fn claim_live_discovery(
    dir: &Path,
    account: u8,
    session: &str,
) -> io::Result<Option<LiveDiscoveryTicket>> {
    let _mailbox = try_lock_live_discovery(dir, account)?;
    let path = live_discovery_request_file(dir, account);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let Ok(ticket) = serde_json::from_slice::<LiveDiscoveryTicket>(&bytes) else {
        fs::remove_file(path)?;
        return Ok(None);
    };
    let owner = live_discovery_owner(dir, account)?;
    if ticket.account != account || ticket.session != session { return Ok(None); }
    let now = epoch_seconds();
    let replacing = owner.as_ref().is_some_and(|owner| !live_ticket_matches(owner, &ticket));
    if replacing && owner.as_ref().is_some_and(|owner| owner.expires > now && !live_discovery_cancelled(dir, owner)) {
        return Ok(None);
    }
    if owner.is_none() || replacing {
        match fs::read(live_discovery_result_file(dir, account)) {
            Ok(bytes) => {
                let result: LiveDiscoveryResult = serde_json::from_slice(&bytes)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
                if result.expires > now { return Ok(None); }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {},
            Err(error) => return Err(error),
        }
    }
    if live_discovery_cancelled(dir, &ticket) {
        fs::remove_file(path)?;
        return Ok(None);
    }
    let valid = ticket.account == account
        && ticket.session == session
        && live_discovery_id(&ticket.id)
        && ticket.expires > now
        && ticket.expires <= now + LIVE_DISCOVERY_TTL
        && match (
            ticket.document_href.as_deref(),
            ticket.document_token.as_deref(),
        ) {
            (Some(href), Some(token)) => valid_discovery_document(&LiveDiscoveryDocument {
                href: href.to_owned(),
                token: token.to_owned(),
            }),
            (None, None) => false,
            _ => false,
        }
        && (1..=4).contains(&ticket.account);
    if valid && (owner.is_none() || replacing) {
        atomic_write(&live_discovery_owner_file(dir, account), &ticket)?;
    }
    fs::remove_file(path)?;
    Ok(valid.then_some(ticket))
}

#[cfg(test)]
fn save_live_discovery_result(
    dir: &Path,
    ticket: &LiveDiscoveryTicket,
    status: LiveDiscoveryStatus,
    restored: bool,
    document: Option<&LiveDiscoveryDocument>,
    twitch: Vec<String>,
    kick: Vec<String>,
    viewers: BTreeMap<String, u32>,
    platform_captured_at: LiveCatalogTimes,
) -> io::Result<()> {
    let _mailbox = lock_live_discovery(dir, ticket.account)?;
    save_live_discovery_result_locked(dir, ticket, status, restored, document, twitch, kick, viewers, platform_captured_at)
}

fn try_save_live_discovery_result(
    dir: &Path,
    ticket: &LiveDiscoveryTicket,
    status: LiveDiscoveryStatus,
    restored: bool,
    document: Option<&LiveDiscoveryDocument>,
    twitch: Vec<String>,
    kick: Vec<String>,
    viewers: BTreeMap<String, u32>,
    platform_captured_at: LiveCatalogTimes,
) -> io::Result<()> {
    let _mailbox = try_lock_live_discovery(dir, ticket.account)?;
    save_live_discovery_result_locked(dir, ticket, status, restored, document, twitch, kick, viewers, platform_captured_at)
}

fn save_live_discovery_result_locked(
    dir: &Path,
    ticket: &LiveDiscoveryTicket,
    status: LiveDiscoveryStatus,
    restored: bool,
    document: Option<&LiveDiscoveryDocument>,
    twitch: Vec<String>,
    kick: Vec<String>,
    viewers: BTreeMap<String, u32>,
    platform_captured_at: LiveCatalogTimes,
) -> io::Result<()> {
    let owner = live_discovery_owner(dir, ticket.account)?;
    if ticket.expires <= epoch_seconds() || !live_discovery_id(&ticket.id) || live_discovery_cancelled(dir, ticket) {
        return Ok(());
    }
    let Some(owner) = owner else {
        return Err(io::Error::new(io::ErrorKind::NotFound, "Dono da busca indisponível."));
    };
    if !live_ticket_matches(&owner, ticket) || live_discovery_completed(dir, ticket)? { return Ok(()); }
    match fs::read(live_discovery_result_file(dir, ticket.account)) {
        Ok(bytes) => {
            let existing: LiveDiscoveryResult = serde_json::from_slice(&bytes)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
            if existing.id == ticket.id && existing.account == ticket.account && existing.session == ticket.session
                && existing.expires == ticket.expires
                && (existing.status == LiveDiscoveryStatus::Failed
                    || (Some(existing.document_href.as_str()) == ticket.document_href.as_deref()
                        && Some(existing.document_token.as_str()) == ticket.document_token.as_deref())) {
                return Ok(());
            }
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "Resultado anterior aguardando confirmação."));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {},
        Err(error) => return Err(error),
    }
    let current = load_status(dir, ticket.account);
    if !current.connected || current.session.as_deref() != Some(ticket.session.as_str()) {
        return Ok(());
    }
    if status != LiveDiscoveryStatus::Failed
        && let (Some(expected_href), Some(expected_token)) = (
            ticket.document_href.as_deref(),
            ticket.document_token.as_deref(),
        )
        && (document.is_none_or(|document| {
            document.href != expected_href || document.token != expected_token
        }) || current.document_href.as_deref() != Some(expected_href)
            || current.document_token.as_deref() != Some(expected_token))
    {
        return Ok(());
    }
    let valid = viewers.len() <= 128
        && viewers.keys().all(|url| twitch.contains(url) || kick.contains(url))
        && match status {
        LiveDiscoveryStatus::Complete => {
            restored
                && document.is_some_and(valid_discovery_document)
                && valid_live_channel_urls("twitch", &twitch)
                && valid_live_channel_urls("kick", &kick)
        }
        LiveDiscoveryStatus::Unknown => {
            restored
                && document.is_some_and(valid_discovery_document)
                && valid_live_channel_urls("twitch", &twitch)
                && valid_live_channel_urls("kick", &kick)
        }
        LiveDiscoveryStatus::Failed => !restored && twitch.is_empty() && kick.is_empty(),
    };
    if !valid {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Resultado de busca inválido.",
        ));
    }
    let result = LiveDiscoveryResult {
        id: ticket.id.clone(),
        account: ticket.account,
        session: ticket.session.clone(),
        expires: ticket.expires,
        document_href: document.map_or_else(String::new, |document| document.href.clone()),
        document_token: document.map_or_else(String::new, |document| document.token.clone()),
        status,
        restored,
        twitch,
        kick,
        viewers,
        platform_captured_at,
    };
    atomic_write(&live_discovery_result_file(dir, ticket.account), &result)
}

fn valid_discovery_document(document: &LiveDiscoveryDocument) -> bool {
    document.href.len() <= 2048
        && document.href.starts_with("https://pokeafk.io/")
        && !document.href.contains('@')
        && !document.href.contains('\n')
        && !document.token.is_empty()
        && document.token.len() <= 128
        && document
            .token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn live_discovery_guard(
    dir: &Path,
    account: u8,
    character: &str,
    ticket: &LiveDiscoveryTicket,
    bridge: &Bridge<'_, impl Write>,
    phase: &'static str,
) -> Result<(), String> {
    let failure = |reason: &str| format!("live_discovery.{phase}.{reason}");
    if !(1..=4).contains(&account) || ticket.account != account || !live_discovery_id(&ticket.id) {
        return Err("live_discovery.request.invalid".into());
    }
    if ticket.expires <= epoch_seconds() {
        return Err("live_discovery.request.expired".into());
    }
    bridge
        .require_identity()
        .map_err(|_| failure("identity_changed"))?;
    let live = bridge
        .identity
        .lock()
        .map_err(|_| failure("identity_changed"))?;
    if live.session() != ticket.session
        || live.character() != Some(character)
        || live.manual.is_some()
    {
        return Err(failure("account_changed"));
    }
    let (Some(href), Some(token)) = (
        ticket.document_href.as_deref(),
        ticket.document_token.as_deref(),
    ) else {
        return Err(failure("document_missing"));
    };
    if !live.profile.as_ref().is_some_and(|profile| {
        profile.href.as_deref() == Some(href) && profile.token.as_deref() == Some(token)
    }) {
        return Err(failure("document_changed"));
    }
    drop(live);
    let status = load_status(dir, account);
    if !status.connected
        || status.session.as_deref() != Some(ticket.session.as_str())
        || status.character.as_deref() != Some(character)
        || status.document_href.as_deref() != Some(href)
        || status.document_token.as_deref() != Some(token)
    {
        return Err(failure("account_changed"));
    }
    if (1..=4).filter(|slot| *slot != account).any(|slot| {
        let other = load_status(dir, slot);
        other.busy && other.character.as_deref() == Some(character)
    }) {
        return Err("live_discovery.game.busy".into());
    }
    let controls = read_controls(dir).map_err(|_| failure("state_unavailable"))?;
    let control = control_for(dir, account, controls.get(character));
    if control.paused
        || control.return_pending
        || control.scheduled(epoch_seconds()).is_some()
        || test_file(dir, account).exists()
        || vote_file(dir, account).exists()
        || chrome_update::is_requested(dir).unwrap_or(true)
    {
        return Err("live_discovery.game.busy".into());
    }
    Ok(())
}

fn valid_live_catalog_times(times: Option<&LiveCatalogTimes>, unknown: &[LiveDiscoveryPlatform], captured_at: u64, now: u64) -> bool {
    captured_at > 0 && captured_at <= now.saturating_add(5_000) && times.is_some_and(|times| {
        [(LiveDiscoveryPlatform::Twitch, times.twitch), (LiveDiscoveryPlatform::Kick, times.kick)]
            .into_iter().all(|(platform, at)| {
                (at.is_some() != unknown.contains(&platform))
                    && at.is_none_or(|at| at > 0 && at <= captured_at && at <= now.saturating_add(5_000))
            })
    })
}

fn send_live_catalog(
    dir: &Path,
    account: u8,
    character: &str,
    ticket: &LiveDiscoveryTicket,
    bridge: &mut Bridge<'_, impl Write>,
    document: &LiveDiscoveryDocument,
) -> Result<LiveDiscoveryReply, String> {
    live_discovery_guard(dir, account, character, ticket, bridge, "preflight")?;
    let request = json!({
        "action":"live_discovery",
        "step":"catalog",
        "scan_id":ticket.id,
        "document_href":document.href,
        "document_token":document.token,
    });
    let response = bridge
        .send(request)
        .map_err(|error| live_discovery_bridge_code(&error).to_owned())?;
    let reply: LiveDiscoveryReply = serde_json::from_value(response)
        .map_err(|_| "live_discovery.result.invalid_schema".to_owned())?;
    let (scan_id, href, token) = reply.scope();
    let returned = LiveDiscoveryDocument {
        href: href.to_owned(),
        token: token.to_owned(),
    };
    if scan_id != ticket.id
        || !valid_discovery_document(&returned)
        || ticket
            .document_href
            .as_deref()
            .is_some_and(|href| href != returned.href.as_str())
        || ticket
            .document_token
            .as_deref()
            .is_some_and(|token| token != returned.token.as_str())
        || document != &returned
    {
        return Err("live_discovery.result.scope_changed".into());
    }
    let LiveDiscoveryReply::Catalog {
        restored,
        twitch,
        kick,
        viewers,
        unknown_platforms,
        captured_at,
        platform_captured_at,
        ..
    } = &reply;
    if !restored
        || !valid_live_channel_urls("twitch", twitch)
        || !valid_live_channel_urls("kick", kick)
        || viewers.len() > 128
        || viewers.keys().any(|url| !twitch.contains(url) && !kick.contains(url))
        || unknown_platforms.len() > 2
        || unknown_platforms
            .iter()
            .enumerate()
            .any(|(index, platform)| unknown_platforms[..index].contains(platform))
        || unknown_platforms.iter().any(|platform| match platform {
            LiveDiscoveryPlatform::Twitch => !twitch.is_empty(),
            LiveDiscoveryPlatform::Kick => !kick.is_empty(),
        })
        || !valid_live_catalog_times(platform_captured_at.as_ref(), unknown_platforms, *captured_at, epoch_seconds().saturating_mul(1000))
        || platform_captured_at.as_ref().is_some_and(|times| !times.valid_feed(scan_id, *captured_at))
    {
        return Err("live_discovery.result.invalid_catalog".into());
    }
    live_discovery_guard(dir, account, character, ticket, bridge, "final_scope")?;
    Ok(reply)
}

fn run_live_discovery(
    dir: &Path,
    account: u8,
    character: &str,
    ticket: &LiveDiscoveryTicket,
    bridge: &mut Bridge<'_, impl Write>,
) -> Result<LiveDiscoveryResult, String> {
    let document = LiveDiscoveryDocument {
        href: ticket
            .document_href
            .clone()
            .ok_or("live_discovery.preflight.document_missing")?,
        token: ticket
            .document_token
            .clone()
            .ok_or("live_discovery.preflight.document_missing")?,
    };
    let reply = send_live_catalog(dir, account, character, ticket, bridge, &document)?;
    let LiveDiscoveryReply::Catalog {
        restored,
        twitch,
        kick,
        viewers,
        unknown_platforms,
        platform_captured_at,
        ..
    } = reply;
    if !restored {
        return Err("live_discovery.result.not_restored".into());
    }
    live_discovery_guard(dir, account, character, ticket, bridge, "final_scope")?;
    Ok(LiveDiscoveryResult {
        id: ticket.id.clone(),
        account,
        session: ticket.session.clone(),
        expires: ticket.expires,
        document_href: document.href,
        document_token: document.token,
        status: if unknown_platforms.is_empty() {
            LiveDiscoveryStatus::Complete
        } else {
            LiveDiscoveryStatus::Unknown
        },
        restored,
        twitch,
        kick,
        viewers,
        platform_captured_at: platform_captured_at.ok_or("live_discovery.result.invalid_catalog")?,
    })
}

fn pointer_target(tree: &Node, pid: u32) -> Result<&Node, String> {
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
    if window.visible != Some(true) || window.rect.width <= 0 || window.rect.height <= 0 {
        return Err(SCREEN_COVERED.into());
    }
    if game_quadrant_is_overlapped(tree, window) {
        return Err(SCREEN_COVERED.into());
    }
    Ok(window)
}

fn game_quadrant_is_overlapped(tree: &Node, target: &Node) -> bool {
    tree.chrome().any(|window| {
        window.id != target.id
            && window.visible != Some(false)
            && overlaps(window.rect, target.rect)
    })
}

fn click_inside_hub(
    dir: &Path,
    account: u8,
    point: Value,
    authorize: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let lease = reserve_game_pointer(dir)?;
    dispatch_game_click(&lease, dir, account, point, authorize)
}

struct GamePointer {
    _access: fs::File,
    _lock: fs::File,
}

fn reserve_game_pointer(dir: &Path) -> Result<GamePointer, String> {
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
    Ok(GamePointer { _access: access, _lock: lock })
}

fn dispatch_game_click(
    _lease: &GamePointer,
    dir: &Path,
    account: u8,
    point: Value,
    authorize: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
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
    let window = pointer_target(&tree, pid)?;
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
    let workspace = super::active_workspace().ok()?;
    let host = windows
        .into_iter()
        .find(|window| {
            window.pid == pid
                && window.class == "wlroots"
                && window.mapped
                && window.workspace.id == workspace.id
        })?;
    let pointer: Value = serde_json::from_str(&crate::hypr(&["-j", "cursorpos"]).ok()?).ok()?;
    let pointer = [
        i32::try_from(pointer["x"].as_i64()?).ok()?,
        i32::try_from(pointer["y"].as_i64()?).ok()?,
    ];
    cursor_restore_position(workspace.id, host.workspace.id, host.at, host.size, pointer)
}

fn cursor_restore_position(
    active_workspace: i32,
    host_workspace: i32,
    origin: [i32; 2],
    size: [i32; 2],
    pointer: [i32; 2],
) -> Option<(i32, i32)> {
    if active_workspace != host_workspace {
        return None;
    }
    let x = pointer[0].checked_sub(origin[0])?;
    let y = pointer[1].checked_sub(origin[1])?;
    ((0..size[0]).contains(&x) && (0..size[1]).contains(&y)).then_some((x, y))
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
    #[serde(default)]
    lives: LiveHudSignal,
    href: Option<String>,
    token: Option<String>,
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
                    "type"
                        | "character"
                        | "email"
                        | "avatar"
                        | "level"
                        | "lives"
                        | "href"
                        | "token"
                )
            })
        {
            return None;
        }
        let identity: Self = serde_json::from_value(frame).ok()?;
        let document_valid = match (identity.href.as_deref(), identity.token.as_deref()) {
            (Some(href), Some(token)) => valid_discovery_document(&LiveDiscoveryDocument {
                href: href.to_owned(),
                token: token.to_owned(),
            }),
            (None, None) => true,
            _ => false,
        };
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
                .is_none_or(|avatar| identity.character.is_some() && valid_avatar(avatar))
            && (identity.character.is_some() || !identity.lives.has_eligible())
            && document_valid)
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

#[derive(Clone)]
struct OfflineSignal {
    ticket: String,
    art: u8,
    at: Instant,
}

#[derive(Default)]
struct LiveIdentity {
    revision: u64,
    profile: Option<AccountIdentity>,
    manual: Option<Job>,
    offline_ready: Option<OfflineSignal>,
    offline_manual: Option<OfflineSignal>,
}

impl LiveIdentity {
    fn receive_offline(&mut self, event: chrome_restock_offline::Event) {
        let signal = OfflineSignal {
            ticket: event.ticket,
            art: event.art,
            at: Instant::now(),
        };
        match event.kind {
            chrome_restock_offline::EventKind::Ready => {
                if self.offline_ready.as_ref().is_some_and(|current| current.ticket != signal.ticket) {
                    self.offline_manual = None;
                }
                self.offline_ready = Some(signal);
            }
            chrome_restock_offline::EventKind::Manual => self.offline_manual = Some(signal),
        }
    }

    fn offline_page_ready(&self, ticket: &str, art: u8, now: Instant) -> bool {
        self.offline_ready.as_ref().is_some_and(|signal| {
            signal.ticket == ticket
                && signal.art == art
                && now.checked_duration_since(signal.at)
                    .is_some_and(|age| age <= Duration::from_secs(5))
        })
    }

    fn take_offline_manual(&mut self, ticket: &str, art: u8, now: Instant) -> bool {
        let matches = self.offline_manual.as_ref().is_some_and(|signal| {
            signal.ticket == ticket
                && signal.art == art
                && now.checked_duration_since(signal.at)
                    .is_some_and(|age| age <= Duration::from_secs(5))
        });
        if matches || self.offline_manual.as_ref().is_some_and(|signal| {
            now.checked_duration_since(signal.at)
                .is_none_or(|age| age > Duration::from_secs(5))
        }) {
            self.offline_manual = None;
        }
        matches
    }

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

    fn matches_binding(&self, revision: u64, status: &Status) -> bool {
        status.connected
            && self.require_revision(revision).is_ok()
            && status.session.as_deref() == Some(self.session().as_str())
            && self.profile.as_ref().is_some_and(|profile| {
                profile.character == status.character
                    && profile.token == status.document_token
                    && profile.href == status.document_href
            })
    }

    fn update(&mut self, profile: AccountIdentity) {
        if self.character() != profile.character.as_deref() {
            self.revision += 1;
            self.manual = None;
        }
        self.profile = Some(profile);
    }

    fn owns_observation(&self, frame: &Value) -> bool {
        self.profile.as_ref().is_some_and(|p| {
            p.character.is_some() && p.href.is_some() && p.token.is_some()
                && p.character.as_deref() == frame["character"].as_str()
                && p.href.as_deref() == frame["href"].as_str()
                && p.token.as_deref() == frame["token"].as_str()
        })
    }

    fn live_document_authority(&self) -> Option<LiveDocumentAuthority> {
        let profile = self.profile.as_ref()?;
        Some(LiveDocumentAuthority {
            character: profile.character.clone()?,
            session: self.session(),
            href: profile.href.clone()?,
            token: profile.token.clone()?,
        })
    }
}

// Partner names are public candidates. They grant neither playback nor game authority.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PartnerNames {
    pub account: u8,
    pub at: u64,
    pub urls: Vec<String>,
}

impl PartnerNames {
    pub(crate) fn path(dir: &Path, account: u8) -> PathBuf {
        dir.join(format!("conta-{account}-twitch-parceiros.json"))
    }

    fn observe(account: u8, frame: &Value, now: u64) -> Option<Self> {
        if frame["type"] != PARTNERS_TYPE || frame.as_object()?.len() != 6 {
            return None;
        }
        let at = frame["at"].as_u64()?;
        let channels = frame["channels"].as_array()?;
        if at == 0 || now.checked_sub(at)? >= 180_000 || !(1..=64).contains(&channels.len()) {
            return None;
        }
        let urls: Vec<_> = channels.iter().map(|c| {
            Some(format!("https://www.twitch.tv/{}", c.as_str()?))
        }).collect::<Option<_>>()?;
        valid_live_channel_urls("twitch", &urls).then_some(Self { account, at, urls })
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
    #[cfg(feature = "dev-logs")]
    failure_evidence: Option<FailureEvidence>,
}

#[cfg(feature = "dev-logs")]
#[derive(Clone)]
struct FailureEvidence {
    dir: PathBuf,
    account: u8,
    run: chrome_activity::AutomationRun,
    operation_visible: bool,
    attempted: bool,
}

#[cfg(feature = "dev-logs")]
impl FailureEvidence {
    fn take_attempt(&mut self, error: Option<&str>) -> bool {
        if self.attempted || error.is_some_and(no_failure_image_for) {
            return false;
        }
        self.attempted = true;
        true
    }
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
            if let Ok(reply) = &result
                && request["action"] == "open"
                && ((matches!(
                    request["desktop"].as_str(),
                    Some("locate" | "locate_after_panel_close")
                ) && request["origin"] == GAME
                    && reply.get("pointer").is_some_and(Value::is_object)
                    && reply.get("resume").is_some()
                    && reply.get("return_to").is_some())
                    || (request["desktop"] == "wait"
                        && reply.get("return_to").is_some()
                        && reply["stock"].is_object()))
                && let Some(evidence) = &mut self.failure_evidence
            {
                evidence.operation_visible = true;
            }
            if self.failure.is_none()
                && let Err(error) = &result
                && error != AWAY_REPORT_BLOCKING
            {
                let reason = screen_failure(error)
                    .or_else(|| automation_failure(error))
                    .unwrap_or("Falha da ponte sem motivo reconhecido");
                self.failure = Some((stage, reason));
                if failure_capture_allowed(&request, error) {
                    // These replies come from the guarded game document itself.
                    self.capture_failure_evidence(
                        stage,
                        Some(error),
                        game_panel_block(error),
                    );
                }
            }
        }
        result
    }

    #[cfg(feature = "dev-logs")]
    fn capture_failure_evidence(
        &mut self,
        stage: &'static str,
        error: Option<&str>,
        panel_confirmed: bool,
    ) {
        let Some(evidence) = &mut self.failure_evidence else {
            return;
        };
        if !evidence.take_attempt(error) {
            return;
        }
        let evidence = evidence.clone();
        let result = if !evidence.operation_visible && !panel_confirmed {
            Err("não houve confirmação da tela e operação esperadas")
        } else {
            capture_failure_png(
                &evidence.dir,
                evidence.account,
                evidence.run.id(),
                self.identity,
                self.revision,
            )
        };
        match result {
            Ok(path) => evidence.run.emit(
                &evidence.dir,
                evidence.account,
                "info",
                "automacao.evidencia",
                &format!("Falha em {stage} · captura local salva: {}", path.display()),
            ),
            Err(reason) => evidence.run.emit(
                &evidence.dir,
                evidence.account,
                "aviso",
                "automacao.evidencia",
                &format!("Falha em {stage} · captura ignorada: {reason}."),
            ),
        }
    }

    fn exchange(&mut self, request: &Value) -> Result<Value, String> {
        self.require_identity()?;
        self.write_request(request)?;
        self.read_reply(request)
    }

    fn write_request(&mut self, request: &Value) -> Result<(), String> {
        self.sequence += 1;
        write_frame(
            &mut self.output,
            &json!({"id": self.sequence, "character": self.character, "request": request}),
        )
        .map_err(|_| "A extensão foi desconectada.".to_owned())
    }

    fn read_reply(&self, request: &Value) -> Result<Value, String> {
        let timeout = if request["action"] == "sale" {
            Duration::from_secs(90)
        } else if request["action"] == "summary_effects"
            && matches!(request["step"].as_str(), Some("open" | "continue" | "boosts" | "close" | "verify")) {
            // Reading a page or waiting for a background click can take longer than locating a control.
            Duration::from_secs(8)
        } else if request["action"] == "live_discovery" || request["action"] == "recover_game"
            || request["action"] == "summary_effects" {
            Duration::from_secs(2)
        } else {
            REPLY_TIMEOUT
        };
        let deadline = Instant::now() + timeout;
        loop {
            let response = self
                .replies
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|error| match error {
                    RecvTimeoutError::Disconnected if request["action"] == "live_discovery" =>
                        "A extensão foi desconectada.",
                    _ => "O painel não respondeu. Confira o resultado no jogo antes de repetir.",
                })?;
            if response.id == self.sequence {
                self.require_identity()?;
                return response.ok.ok_or_else(|| {
                    response
                        .error
                        .unwrap_or_else(|| "A loja não retornou um resultado.".into())
                });
            }
        }
    }

    fn market_step(
        &mut self,
        request: Value,
        hunt_pointer: &Cell<Option<(Value, Instant)>>,
    ) -> Result<Value, String> {
        if request["action"] != "leave" || request["desktop"] != "after_close"
            || (request["resume"] != "hunt" && request["return_to"]["name"] != "hunt")
        {
            return self.send(request);
        }
        let target = request["return_to"].clone();
        let reply = self.send(request)?;
        if reply.get("pointer").is_some() {
            hunt_pointer.set(Some((target, Instant::now())));
        }
        Ok(reply)
    }

    fn continue_after_away(
        &mut self,
        dir: &Path,
        account: u8,
        mut request: Value,
    ) -> Result<Value, String> {
        let opening = request["action"] == "open";
        let identity = self.identity;
        let live = identity.lock().map_err(|e| e.to_string())?;
        let guard = try_lock_control(dir).map_err(|e| e.to_string())?;
        let status = load_status(dir, account);
        let saved = read_controls(dir).map_err(|e| e.to_string())?;
        let control = control_for(dir, account, saved.get(&self.character));
        if !live.matches_binding(self.revision, &status)
            || live.character() != Some(self.character.as_str())
            || live.manual.is_some()
            || status.document_token.is_none()
            || status.document_href.is_none()
            || !status.busy
            || !control.return_pending
            || control.return_activity != (!opening).then_some(ActivityKind::Hunt)
            || (opening && control.queue_waiting.is_some())
            || control.paused
            || control.review.is_some()
            || test_file(dir, account).try_exists().map_err(|e| e.to_string())?
            || vote_file(dir, account).try_exists().map_err(|e| e.to_string())?
        {
            return Err(SCREEN_PANEL.into());
        }
        if opening {
            request["desktop"] = json!("locate_after_panel_close");
        }
        request["origin"] = json!(GAME);
        self.write_request(&request)?;
        drop(guard);
        drop(live);
        let reply = self.read_reply(&request)?;
        if !identity.lock().map_err(|e| e.to_string())?.matches_binding(self.revision, &status)
            || (opening && (!reply["pointer"].is_object() || reply.get("close_panel").is_some()))
            || (!opening && reply != json!({"restored":false}))
        {
            return Err(SCREEN_PANEL.into());
        }
        Ok(reply)
    }

    fn recover_game(
        &mut self,
        dir: &Path,
        account: u8,
        status: &Status,
        control: Control,
    ) -> Result<bool, String> {
        let identity = self.identity;
        let live = identity.lock().map_err(|e| e.to_string())?;
        let guard = lock_control(dir).map_err(|e| e.to_string())?;
        let saved = read_controls(dir).map_err(|e| e.to_string())?;
        if !live.matches_binding(self.revision, status)
            || live.character() != Some(self.character.as_str())
            || live.manual.is_some()
            || !status.busy
            || status.document_token.is_none()
            || status.document_href.is_none()
            || !control.return_pending
            || control.paused
            || control.review.is_some()
            || control_for(dir, account, saved.get(&self.character)) != control
        {
            return Ok(false);
        }
        let request = json!({
            "action": "recover_game", "origin": GAME,
            "document_href": status.document_href, "document_token": status.document_token
        });
        self.write_request(&request)?;
        drop(guard);
        drop(live);
        match self.read_reply(&request) {
            Ok(reply) if reply == json!({"reloading":true}) => Ok(true),
            Ok(reply) if reply == json!({"reloading":false}) => Ok(false),
            Err(error) if error == "game_recovery_refused" => Ok(false),
            _ => Err("Recarga do jogo não confirmada.".into()),
        }
    }
}

#[cfg(feature = "dev-logs")]
fn no_failure_image_for(error: &str) -> bool {
    error.contains("Saldo insuficiente")
        || error.contains(LIMITED_AT_CHECKOUT)
        || error.ends_with(MARKET_UNAVAILABLE)
        // Keep the short-lived reload proof out of the screenshot path.
        || error == GAME_LOAD_STALLED
        || error.ends_with(GAME_LOAD_NOTICE)
}

#[cfg(feature = "dev-logs")]
fn game_panel_block(error: &str) -> bool {
    matches!(
        error,
        SCREEN_PANEL | SCREEN_COVERED | SCREEN_PENDING | SCREEN_NOT_CLOSED | NOTICE_COVERED
    )
}

#[cfg(feature = "dev-logs")]
fn failure_capture_allowed(request: &Value, error: &str) -> bool {
    request["phase"] != "pc_collection" && !no_failure_image_for(error)
}

#[cfg(feature = "dev-logs")]
const MAX_FAILURE_PNG_BYTES: u64 = 8 * 1024 * 1024;
#[cfg(feature = "dev-logs")]
const MAX_FAILURE_PNGS: usize = 12;

#[cfg(feature = "dev-logs")]
#[derive(Deserialize)]
struct CaptureOutput {
    active: bool,
    rect: crate::Rect,
}

#[cfg(feature = "dev-logs")]
fn capture_target(tree: &Node, pid: u32) -> Result<&Node, &'static str> {
    if tree
        .descendants()
        .any(|node| node.app_id.as_deref().is_some_and(|id| id != APP_ID))
    {
        return Err("há uma janela que não pertence ao jogo do Hub");
    }
    let mut matches = tree.chrome().filter(|node| node.pid == Some(pid));
    let target = matches
        .next()
        .ok_or("a janela da conta não está disponível")?;
    if matches.next().is_some() {
        return Err("há mais de uma janela para a conta");
    }
    if target.visible != Some(true) {
        return Err("a janela da conta não está visível");
    }
    if target.rect.width <= 0 || target.rect.height <= 0 {
        return Err("a região da janela é inválida");
    }
    target
        .foreign_toplevel_identifier
        .as_deref()
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
        })
        .ok_or("o compositor não confirmou a superfície isolada")?;
    if game_quadrant_is_overlapped(tree, target) {
        return Err("outra janela visível sobrepõe a região do jogo");
    }
    Ok(target)
}

fn overlaps(left: crate::Rect, right: crate::Rect) -> bool {
    let left_right = i64::from(left.x) + i64::from(left.width);
    let left_bottom = i64::from(left.y) + i64::from(left.height);
    let right_right = i64::from(right.x) + i64::from(right.width);
    let right_bottom = i64::from(right.y) + i64::from(right.height);
    i64::from(left.x) < right_right
        && i64::from(right.x) < left_right
        && i64::from(left.y) < right_bottom
        && i64::from(right.y) < left_bottom
}

#[cfg(feature = "dev-logs")]
fn contains(outer: crate::Rect, inner: crate::Rect) -> bool {
    outer.width > 0
        && outer.height > 0
        && inner.width > 0
        && inner.height > 0
        && i64::from(inner.x) >= i64::from(outer.x)
        && i64::from(inner.y) >= i64::from(outer.y)
        && i64::from(inner.x) + i64::from(inner.width)
            <= i64::from(outer.x) + i64::from(outer.width)
        && i64::from(inner.y) + i64::from(inner.height)
            <= i64::from(outer.y) + i64::from(outer.height)
}

#[cfg(feature = "dev-logs")]
fn png_dimensions(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 24 || !png.starts_with(b"\x89PNG\r\n\x1a\n") || &png[12..16] != b"IHDR" {
        return None;
    }
    Some((
        u32::from_be_bytes(png[16..20].try_into().ok()?),
        u32::from_be_bytes(png[20..24].try_into().ok()?),
    ))
}

#[cfg(feature = "dev-logs")]
fn matches_capture_size(png: &[u8], rect: crate::Rect) -> bool {
    // Chromium's attached surface buffers can extend a few pixels beyond the tile.
    png_dimensions(png).is_some_and(|(width, height)| {
        width > 0
            && height > 0
            && width.abs_diff(rect.width as u32) <= 8
            && height.abs_diff(rect.height as u32) <= 8
    })
}

#[cfg(feature = "dev-logs")]
fn private_directory(path: &Path, owner: u32) -> Result<(), &'static str> {
    match fs::create_dir(path) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
        Err(_) => return Err("o diretório privado não está disponível"),
    }
    let metadata =
        fs::symlink_metadata(path).map_err(|_| "o diretório privado não está disponível")?;
    if !metadata.file_type().is_dir() || metadata.uid() != owner {
        return Err("o caminho privado não é um diretório");
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        .map_err(|_| "não foi possível proteger o diretório de evidências")
}

#[cfg(feature = "dev-logs")]
fn trim_failure_pngs(dir: &Path, keep: usize) -> io::Result<()> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry
            .path()
            .extension()
            .is_some_and(|extension| extension == "png")
        {
            let metadata = fs::symlink_metadata(entry.path())?;
            if metadata.file_type().is_file() {
                files.push((metadata.modified().unwrap_or(UNIX_EPOCH), entry.path()));
            }
        }
    }
    files.sort_by_key(|(modified, _)| *modified);
    let excess = files.len().saturating_sub(keep);
    for (_, path) in files.into_iter().take(excess) {
        fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(feature = "dev-logs")]
fn capture_failure_png(
    dir: &Path,
    account: u8,
    run_id: &str,
    identity: &Mutex<LiveIdentity>,
    revision: u64,
) -> Result<PathBuf, &'static str> {
    if run_id.is_empty()
        || run_id.len() > 48
        || !run_id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    {
        return Err("o identificador local da rodada é inválido");
    }
    identity
        .lock()
        .map_err(|_| "a identidade da conta não pôde ser confirmada")?
        .require_revision(revision)
        .map_err(|_| "a conta mudou durante a captura")?;
    let pointer = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join("ponteiro.lock"))
        .map_err(|_| "o controle de ponteiro está indisponível")?;
    pointer
        .try_lock()
        .map_err(|_| "há uma interação do jogo em andamento")?;
    let overlay = chrome_dashboard::overlay_access(dir)
        .map_err(|_| "o bloqueio das telas do Hub está indisponível")?;
    overlay
        .try_lock()
        .map_err(|_| chrome_dashboard::overlay_capture_blocked(&overlay))?;

    let png = capture_game_surface(dir, account, || {
        identity.lock().map_err(|_| "a identidade da conta não pôde ser confirmada")?
            .require_revision(revision).map_err(|_| "a conta mudou durante a captura")
    })?;
    let owner = fs::symlink_metadata(dir)
        .map_err(|_| "o diretório privado da conta não está disponível")?.uid();
    let activity = dir.join("atividade");
    private_directory(&activity, owner)?;
    let captures = activity.join("falhas");
    private_directory(&captures, owner)?;
    let file_name = format!("{run_id}.png");
    let path = captures.join(file_name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(|_| "não foi possível criar o arquivo privado")?;
    let written = file.write_all(&png).and_then(|()| file.sync_all());
    if written.is_err()
        || file
            .set_permissions(fs::Permissions::from_mode(0o600))
            .is_err()
    {
        drop(file);
        let _ = fs::remove_file(&path);
        return Err("não foi possível proteger o PNG privado");
    }
    drop(file);
    if trim_failure_pngs(&captures, MAX_FAILURE_PNGS).is_err() {
        let _ = fs::remove_file(&path);
        return Err("não foi possível limitar o armazenamento local");
    }
    Ok(PathBuf::from("falhas").join(format!("{run_id}.png")))
}

#[cfg(feature = "dev-logs")]
fn capture_game_surface(
    dir: &Path,
    account: u8,
    verify_account: impl Fn() -> Result<(), &'static str>,
) -> Result<Vec<u8>, &'static str> {
    verify_account()?;
    let state_meta = fs::symlink_metadata(dir)
        .map_err(|_| "o diretório privado da conta não está disponível")?;
    if !state_meta.file_type().is_dir() || state_meta.permissions().mode() & 0o077 != 0 {
        return Err("o diretório privado da conta não é seguro");
    }
    let owner = state_meta.uid();
    if fs::metadata("/proc/self")
        .map_err(|_| "o usuário do processo não pôde ser confirmado")?
        .uid()
        != owner
    {
        return Err("o diretório privado pertence a outro usuário");
    }
    let desktop_path = dir.join("desktop.json");
    let desktop_meta =
        fs::symlink_metadata(&desktop_path).map_err(|_| "a sessão Wayland não está disponível")?;
    if !desktop_meta.file_type().is_file()
        || desktop_meta.uid() != owner
        || desktop_meta.permissions().mode() & 0o022 != 0
    {
        return Err("os dados privados da sessão Wayland não são seguros");
    }
    let desktop: Desktop = serde_json::from_slice(
        &fs::read(&desktop_path).map_err(|_| "a sessão Wayland não está disponível")?,
    )
    .map_err(|_| "os dados da sessão Wayland são inválidos")?;
    let session = desktop
        .socket
        .parent()
        .ok_or("o socket não pertence à sessão do Hub")?;
    let server_pid = session
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("sway-"))
        .and_then(|pid| pid.parse::<u32>().ok())
        .filter(|pid| *pid > 0)
        .ok_or("o socket não pertence à sessão do Hub")?;
    let runtime_root = session
        .parent()
        .filter(|path| path.file_name().and_then(|name| name.to_str()) == Some("pokeafk-hub"))
        .ok_or("o diretório de runtime do Hub é inválido")?;
    let runtime_meta = fs::symlink_metadata(runtime_root)
        .map_err(|_| "o diretório de runtime do Hub não está disponível")?;
    if !runtime_meta.file_type().is_dir()
        || runtime_meta.uid() != owner
        || runtime_meta.permissions().mode() & 0o777 != 0o700
    {
        return Err("o diretório de runtime do Hub não é privado");
    }
    let server_meta = fs::metadata(Path::new("/proc").join(server_pid.to_string()))
        .map_err(|_| "o processo da sessão do Hub não está ativo")?;
    if server_meta.uid() != owner {
        return Err("a sessão do Hub pertence a outro usuário");
    }
    let session_meta =
        fs::symlink_metadata(session).map_err(|_| "a sessão privada do Hub não está disponível")?;
    if !session_meta.file_type().is_dir()
        || session_meta.uid() != owner
        || session_meta.permissions().mode() & 0o777 != 0o700
    {
        return Err("a sessão Wayland não é privada");
    }
    let socket_name = desktop
        .socket
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("o socket do Hub é inválido")?;
    let socket_meta =
        fs::symlink_metadata(&desktop.socket).map_err(|_| "o socket do Hub é inválido")?;
    if !socket_name.starts_with("sway-ipc.")
        || !socket_name.ends_with(&format!(".{}.sock", desktop.pid))
        || !socket_meta.file_type().is_socket()
        || socket_meta.uid() != owner
    {
        return Err("o socket não pertence à sessão do Hub");
    }
    let compositor_meta = fs::metadata(Path::new("/proc").join(desktop.pid.to_string()))
        .map_err(|_| "o compositor interno não está ativo")?;
    let compositor_exe =
        fs::read_link(Path::new("/proc").join(desktop.pid.to_string()).join("exe"))
            .map_err(|_| "o compositor interno não pôde ser confirmado")?;
    let configured_exe = fs::canonicalize(&desktop.runtime.sway)
        .map_err(|_| "o runtime do Hub não pôde ser confirmado")?;
    if compositor_meta.uid() != owner || compositor_exe != configured_exe {
        return Err("o socket não pertence ao compositor interno do Hub");
    }
    let mut displays = fs::read_dir(session)
        .map_err(|_| "a sessão privada do Hub não está disponível")?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_prefix("wayland-"))
                .is_some_and(|suffix| {
                    !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit())
                })
                && fs::symlink_metadata(entry.path()).is_ok_and(|metadata| {
                    metadata.file_type().is_socket() && metadata.uid() == owner
                })
        });
    let display = displays
        .next()
        .ok_or("o socket Wayland interno não está disponível")?;
    if displays.next().is_some() {
        return Err("a sessão Wayland tem mais de um socket interno");
    }

    let profile = dir
        .with_file_name("chrome-app")
        .join(format!("conta-{account}"));
    let profile_meta = fs::symlink_metadata(&profile)
        .map_err(|_| "a identidade da janela não pôde ser confirmada")?;
    if !profile_meta.file_type().is_dir()
        || profile_meta.uid() != owner
        || profile_meta.permissions().mode() & 0o077 != 0
    {
        return Err("o perfil da conta não é privado");
    }
    let pid = crate::profile_pid(&profile)
        .map_err(|_| "a identidade da janela não pôde ser confirmada")?
        .ok_or("a janela da conta não está disponível")?;
    let process_meta = fs::metadata(Path::new("/proc").join(pid.to_string()))
        .map_err(|_| "o processo da conta não está disponível")?;
    if process_meta.uid() != owner {
        return Err("o processo pertence a outra conta do sistema");
    }
    let tree: Node = desktop
        .runtime
        .msg(&desktop.socket, &["-t", "get_tree"])
        .map_err(|_| "não foi possível consultar as janelas do Hub")?;
    let target = capture_target(&tree, pid)?;
    let target_id = target
        .foreign_toplevel_identifier
        .as_deref()
        .ok_or("o compositor não confirmou a superfície isolada")?;
    let target_rect = target.rect;
    let outputs: Vec<CaptureOutput> = desktop
        .runtime
        .msg(&desktop.socket, &["-t", "get_outputs"])
        .map_err(|_| "não foi possível confirmar a saída do Hub")?;
    let outputs = outputs
        .iter()
        .filter(|output| output.active && contains(output.rect, target_rect))
        .count();
    if outputs != 1 {
        return Err("a região não pertence a uma única saída ativa do Hub");
    }
    verify_account()?;

    let mut child = Command::new("/usr/bin/timeout")
        .args([
            "--foreground",
            "--signal=TERM",
            "--kill-after=1s",
            "5s",
            "/usr/bin/grim",
            "-s",
            "1",
            "-t",
            "png",
            "-T",
            target_id,
            "-",
        ])
        .env_clear()
        .env("XDG_RUNTIME_DIR", session)
        .env("WAYLAND_DISPLAY", display.file_name())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "o capturador Wayland não está disponível")?;
    let mut png = Vec::new();
    let read = child
        .stdout
        .take()
        .ok_or("a saída PNG não foi aberta")?
        .take(MAX_FAILURE_PNG_BYTES + 1)
        .read_to_end(&mut png);
    if read.is_err() || png.len() as u64 > MAX_FAILURE_PNG_BYTES {
        let _ = child.kill();
        let _ = child.wait();
        return Err("a captura excedeu o limite de tamanho");
    }
    if !child.wait().is_ok_and(|status| status.success()) {
        return Err("o compositor não forneceu a superfície isolada");
    }
    if !matches_capture_size(&png, target_rect) {
        return Err("a região PNG não corresponde ao retângulo verificado");
    }
    verify_account()?;

    let profile_pid_after = crate::profile_pid(&profile)
        .map_err(|_| "a identidade da janela não pôde ser confirmada")?;
    let tree_after: Node = desktop
        .runtime
        .msg(&desktop.socket, &["-t", "get_tree"])
        .map_err(|_| "não foi possível confirmar a janela após a captura")?;
    let target_after = capture_target(&tree_after, pid)?;
    if profile_pid_after != Some(pid)
        || target_after.foreign_toplevel_identifier.as_deref() != Some(target_id)
        || !contains(target_rect, target_after.rect)
        || !contains(target_after.rect, target_rect)
    {
        return Err("a janela da conta mudou durante a captura");
    }
    verify_account()?;

    Ok(png)
}

#[derive(Default)]
struct MarketVisit {
    resume: Value,
    return_to: Value,
    pending: Value,
    returned: bool,
    closed: bool,
    load_stalled: bool,
}

impl MarketVisit {
    fn activity(&self) -> Option<ActivityKind> {
        self.resume
            .as_str()
            .and_then(ActivityKind::from_str)
            .or_else(|| {
                self.return_to["name"]
                    .as_str()
                    .and_then(ActivityKind::from_str)
            })
    }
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
    let character = bridge.character.clone();
    let hunt_pointer = Cell::new(None::<(Value, Instant)>);
    let authorize = || {
        let live = identity.lock().map_err(|e| e.to_string())?;
        live.require_revision(revision)?;
        // Overlay and pointer checks in click_inside_hub must succeed before claiming a return.
        if let Some((target, located)) = hunt_pointer.take() {
            edit_control(dir, account, &character, |current| {
                if located.elapsed() > Duration::from_millis(500)
                    || live.character() != Some(character.as_str())
                    || !live.matches_binding(revision, &load_status(dir, account))
                {
                    return Err(SCREEN_PANEL.into());
                }
                current.claim_hunt_return(&target, false)
            })?;
            if located.elapsed() > Duration::from_millis(500) {
                return Err(SCREEN_PANEL.into());
            }
        }
        Ok(())
    };
    if matches!(request["action"].as_str(), Some("open" | "reopen")) {
        let temporary = request["action"] == "reopen";
        let initial = !temporary && !visit.closed && visit.pending.is_null() && !unconfirmed.get();
        let after_away = Cell::new(None);
        request["action"] = json!("open");
        let mut resume = Value::Null;
        let reply = open_shop(
            request,
            &mut resume,
            (!temporary).then_some(&mut visit.load_stalled),
            |resume, return_to| {
                if !temporary {
                    if let Some(activity) = resume
                        .as_str()
                        .and_then(ActivityKind::from_str)
                        .or_else(|| return_to["name"].as_str().and_then(ActivityKind::from_str))
                    {
                        edit_control(dir, account, &character, |control| {
                            control.remember_return(activity, return_to)
                        })?;
                    }
                    visit.resume = resume.clone();
                    visit.return_to = return_to.clone();
                }
                Ok(())
            },
            |returned| {
                if !temporary {
                    visit.closed = true;
                    visit.returned = returned;
                }
            },
            |request| {
                if request["desktop"] != "locate" {
                    return bridge.market_step(request, &hunt_pointer);
                }
                match bridge.send(request.clone()) {
                    Err(error) if error == AWAY_REPORT_BLOCKING && initial => {
                        let entry = bridge.continue_after_away(dir, account, request)?;
                        after_away.set(Some(Instant::now()));
                        Ok(entry)
                    }
                    Err(error) if error == AWAY_REPORT_BLOCKING => Err(SCREEN_PANEL.into()),
                    result => result,
                }
            },
            |pointer| click_inside_hub(dir, account, pointer, || {
                let Some(at) = after_away.take() else { return authorize() };
                let live = identity.lock().map_err(|e| e.to_string())?;
                let _guard = try_lock_control(dir).map_err(|e| e.to_string())?;
                let saved = read_controls(dir).map_err(|e| e.to_string())?;
                let current = saved.get(&character).ok_or(SCREEN_PANEL)?;
                if !live.matches_binding(revision, &load_status(dir, account))
                    || live.character() != Some(character.as_str())
                    || live.manual.is_some()
                    || !current.return_pending || current.paused || current.review.is_some()
                    || at.elapsed() > Duration::from_millis(500)
                {
                    return Err(SCREEN_PANEL.to_owned());
                }
                Ok(())
            }),
        )?;
        if !temporary {
            *visit = MarketVisit {
                resume,
                return_to: reply["return_to"].clone(),
                pending: Value::Null,
                returned: false,
                closed: false,
                load_stalled: false,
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
        visit.returned = leave_shop(
            request,
            |request| bridge.market_step(request, &hunt_pointer),
            |pointer| click_inside_hub(dir, account, pointer, authorize),
        )?;
        visit.closed = true;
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

fn temporary_market_block(error: &str) -> bool {
    !error.contains("Falha ao voltar ao jogo")
        && [MARKET_UNAVAILABLE, NOTICE_COVERED, SCREEN_PANEL, SCREEN_COVERED]
            .iter()
            .any(|reason| error.ends_with(reason))
}

impl Status {
    fn show_return_notice(&mut self, routine: Routine, toast: &ToastDraft, origin: Option<ActivityKind>) {
        let activity = origin.unwrap_or(ActivityKind::Hunt);
        let detail = match activity {
            ActivityKind::Fish => "Retorno à pesca pendente.",
            ActivityKind::Hunt => "Retorno à Hunt pendente.",
        };
        self.failed = true;
        self.return_notice = Some(ReturnNotice { routine, variant: toast.variant, activity });
        self.message = format!("{}. {detail}", toast.title);
    }

    fn clear_verified_return(&mut self, control: Control, verified: bool) {
        if self.return_notice.is_some() && verified && !control.return_pending
            && control.review.is_none() && !control.paused && self.failure_notice.is_none()
        {
            self.return_notice = None;
            self.failed = false;
        }
    }
}

fn after_market(
    result: Result<OperationResult, String>,
    restored: Result<(), String>,
) -> Result<OperationResult, String> {
    match (result, restored) {
        (result, Ok(())) => result,
        (Ok(mut outcome), Err(restore)) if outcome.toast.is_some() => {
            // Only a validated receipt can survive a failed return as a completed trade.
            outcome.return_error = Some(restore);
            Ok(outcome)
        }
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
    initial_stall: Option<&mut bool>,
    mut before_open: impl FnMut(&Value, &Value) -> Result<(), String>,
    mut after_leave: impl FnMut(bool),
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
        *resume = located["resume"].clone();
        before_open(resume, &located["return_to"])?;
        click(pointer.clone())?;
        true
    } else if located["opened"] == false {
        false
    } else {
        return Err("O painel não localizou o Poké Mart.".into());
    };
    request["desktop"] = json!("wait");
    let observed = match send(request.clone()) {
        Err(error) if error == GAME_LOAD_STALLED => {
            if let Some(stalled) = initial_stall {
                *stalled = true;
                return Err(GAME_LOAD_NOTICE.into());
            }
            // A reopen must still use normal cleanup and must never reload the game.
            Err(MARKET_UNAVAILABLE.to_owned())
        }
        result => result,
    };
    let mut return_to = located["return_to"].clone();
    let stock = (|| {
        let observed = observed?;
        let offered = &observed["return_to"];
        if !return_to.is_null() && *offered != return_to {
            return Err("O retorno original do Poké Mart mudou.".into());
        }
        if return_to.is_null() && !offered.is_null() {
            before_open(resume, offered)?;
            return_to = offered.clone();
        }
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
                Ok(returned) => {
                    after_leave(returned);
                    Err(error)
                }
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
) -> Result<bool, String> {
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
    } else if (!request["resume"].is_null() || !request["return_to"].is_null())
        && back["restored"] != true
    {
        return Err("O painel não localizou o botão de retorno à atividade.".into());
    }
    let return_verified = if let Some(activity) = request["resume"]
        .as_str()
        .or_else(|| request["return_to"]["name"].as_str())
        .and_then(ActivityKind::from_str)
    {
        verify_return_activity(activity, request["return_to"].clone(), &mut send)?;
        true
    } else {
        false
    };
    Ok(return_verified)
}

fn verify_return_activity(
    expected: ActivityKind,
    return_to: Value,
    mut send: impl FnMut(Value) -> Result<Value, String>,
) -> Result<(), String> {
    let response = send(json!({
        "action":"leave",
        "desktop":"verify",
        "resume":expected,
        "return_to":return_to
    }))?;
    let verified: ReturnVerification = serde_json::from_value(response)
        .map_err(|_| "O retorno à atividade não pôde ser verificado.")?;
    if !verified.restored
        || verified.activity != expected
        || verified.market_open
        || verified.return_visible
    {
        return Err("O retorno à atividade não foi confirmado.".into());
    }
    Ok(())
}

fn resume_pending_hunt(
    dir: &Path,
    account: u8,
    status: &Status,
    control: Control,
    bridge: &mut Bridge<'_, impl Write>,
    attempted_away: &mut HashSet<String>,
    away: bool,
) -> Result<(), String> {
    let character = status.character.as_deref().ok_or(SCREEN_PANEL)?;
    if !status.busy
        || bridge.character != character
        || !control.return_pending
        || control.return_activity != Some(ActivityKind::Hunt)
        || control.paused
        || control.review.is_some()
        // Pending return excludes both scheduled trades, including while closing an away report.
        || (away && attempted_away.contains(character))
        || (!away && (control.return_title.is_none() || control.hunt_return_fallback_attempted))
        || status.document_token.is_none()
        || status.document_href.is_none()
    {
        return Err(SCREEN_PANEL.into());
    }
    let seat = try_seat_job(dir)
        .map_err(|e| e.to_string())?
        .ok_or(SCREEN_PANEL)?;
    let identity = bridge.identity;
    let revision = bridge.revision;
    let authorize = |dispatch: bool| {
        let live = identity.lock().map_err(|e| e.to_string())?;
        let _guard = try_lock_control(dir).map_err(|e| e.to_string())?;
        let mut saved = read_controls(dir).map_err(|e| e.to_string())?;
        if !live.matches_binding(revision, status)
            || live.manual.is_some()
            || control_for(dir, account, saved.get(character)) != control
            || test_file(dir, account).try_exists().map_err(|e| e.to_string())?
            || vote_file(dir, account).try_exists().map_err(|e| e.to_string())?
        {
            return Err(SCREEN_PANEL.to_owned());
        }
        if dispatch {
            saved.get_mut(character).ok_or(SCREEN_PANEL)?
                .claim_hunt_return(&control.return_target(), control.hunt_return_attempted)?;
            atomic_write(&dir.join("identidades.json"), &saved).map_err(|e| e.to_string())?;
        }
        Ok(())
    };
    authorize(false)?;
    let request = json!({
        "action":"leave", "desktop":"after_close", "resume":"hunt", "return_to":control.return_target()
    });
    if away {
        // The content script closes only the offered report, never the control behind it.
        attempted_away.insert(character.to_owned());
        bridge.continue_after_away(dir, account, request)?;
    } else {
        let started = Instant::now();
        let back = bridge.send(request)?;
        let pointer = back
            .get("pointer")
            .filter(|_| back.as_object().is_some_and(|v| v.len() == 1))
            .ok_or(SCREEN_PANEL)?;
        click_inside_hub(dir, account, pointer.clone(), || {
            if started.elapsed() > Duration::from_millis(500) {
                return Err(SCREEN_PANEL.into());
            }
            authorize(true)?;
            if started.elapsed() > Duration::from_millis(500) {
                return Err(SCREEN_PANEL.into());
            }
            Ok(())
        })?;
    }
    drop(seat);
    verify_return_activity(ActivityKind::Hunt, control.return_target(), |request| {
        bridge.send(request)
    })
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
            return_error: None,
            completed_sale: false,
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

#[cfg(feature = "dev-logs")]
fn ask_test_loot(
    id: &str,
    mut request: Value,
    unconfirmed: &Cell<bool>,
    mut ask: impl FnMut(Value) -> Result<Value, String>,
) -> Result<Value, String> {
    let confirming = request["phase"] == "loot_confirm";
    if confirming || request["phase"] == "loot_prepare" {
        request["testId"] = json!(id);
    }
    let result = ask(request);
    if confirming && !unconfirmed.get() && let Err(error) = &result {
        // The sheet opened, but no confirmation was dispatched. Cancel only our own dialog.
        match ask(json!({"action":"sale", "phase":"loot_cancel", "testId":id})) {
            Ok(reply) if reply == json!({"cancelled":true}) => {}
            _ => {
                unconfirmed.set(true);
                return Err(format!("{error} · O cancelamento do loot não foi confirmado."));
            }
        }
    }
    result
}

#[cfg(feature = "dev-logs")]
fn loot_test_preview(count: &Value, cap: u8) -> Result<Option<Value>, String> {
    let count = count.as_u64().filter(|&n| n <= MAX_SAFE_JS_INTEGER && cap <= MAX_TEST_LOOT)
        .ok_or("A cotação do loot não foi confirmada.")?;
    Ok((count == 0 || count > u64::from(cap)).then(|| json!({"count":count, "preview":true})))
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
            let message = if offer["preview"] == true {
                format!("{count} itens de loot · venda não realizada")
            } else if count == 0 {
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
            return_error: None,
            message: messages.join(" · "),
            completed_sale: sold && complete && !preview,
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
    Review(Routine),
    Refill,
    Sale,
    VerifyReturn,
    TestPurchase,
    #[cfg(feature = "dev-logs")]
    TestLoot(u8),
    SalePreview,
    Vote,
}

impl Job {
    #[cfg(feature = "dev-logs")]
    fn name(self) -> &'static str {
        match self {
            Self::Inspect => "Checar compras",
            Self::Review(_) => "Conferir revisão",
            Self::Refill => "Reabastecimento",
            Self::Sale => "Vendas",
            Self::VerifyReturn => "Conferência do retorno",
            Self::TestPurchase => "Compra de teste",
            Self::TestLoot(_) => "Teste de loot",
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
    let stage = match job {
        #[cfg(feature = "dev-logs")]
        Job::TestLoot(_) => CycleStage::Sales,
        Job::Sale | Job::SalePreview => CycleStage::Sales,
        Job::Inspect | Job::Review(_) | Job::TestPurchase | Job::Refill => CycleStage::Purchase,
        Job::VerifyReturn | Job::Vote => return Ok(String::new()),
    };
    run(stage)
}

fn epoch_seconds() -> u64 {
    UNIX_EPOCH.elapsed().unwrap_or_default().as_secs()
}

fn epoch_milliseconds() -> u64 {
    UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(u64::MAX)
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
            Self::Sale => Some(Routine::Sale),
            Self::Refill => Some(Routine::Purchase),
            _ => None,
        }
    }

    fn requires_hunt_return(self) -> bool {
        !matches!(self, Self::Vote | Self::VerifyReturn)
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
        GAME_LOAD_STALLED => "Carregamento do jogo interrompido",
        HUNT_RETURN_AVAILABLE => "O jogo ainda oferece o retorno à Hunt",
        SCREEN_COVERED => "Controle coberto",
        "O Resumo ou o Log está cobrindo os controles do jogo."
        | "O Resumo está cobrindo os controles do jogo." => "O Hub não liberou a entrada do jogo",
        NOTICE_COVERED => "Aviso persistente",
        SCREEN_PENDING => "Confirmação pendente",
        SCREEN_PANEL => "Painel aberto",
        "O painel do jogo não fechou com Escape."
        | SCREEN_NOT_CLOSED => "Painel não fechou",
        "shop_return_interrupted" => "Interação durante a volta à caça",
        "shop_return_market_unavailable" => "Loja indisponível na volta à caça",
        "shop_return_activity_active" => "Atividade já iniciada na volta à caça",
        "shop_return_panel_open" => "Painel aberto na volta à caça",
        "shop_return_confirmation_pending" => "Confirmação pendente na volta à caça",
        "shop_return_report_open" => "Relatório ou aviso sobre o retorno",
        "shop_return_control_moved" => "Controle de retorno mudou de posição",
        "shop_return_transition_active" => "Troca de área em andamento",
        "shop_return_cooldown_active" => "Contagem para voltar à caça em andamento",
        "shop_return_offer_stale" => "Opção de retorno desatualizada",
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
            Some("locate") => "Localizar Poké Mart",
            Some("locate_after_panel_close") => "Localizar Poké Mart após fechar painel",
            Some("wait") => "Aguardar abertura do Poké Mart",
            Some("buy_tab" | "stock") => "Estoque",
            _ => "Abrir Poké Mart",
        },
        "buy" => match request["desktop"].as_str() {
            Some("cart" | "confirm") => "Confirmar compra",
            Some("receipt") => "Conferir recibo da compra",
            _ => "Preparar compra",
        },
        "sale" => match request["phase"].as_str() {
            Some("pc_locate") => "Localizar PC",
            Some("protect") => "Verificar proteções do PC",
            Some("pc_step") => "Aplicar filtros do PC",
            Some("pc_closed") => "Confirmar fechamento do PC",
            Some("pc_cleanup") => "Fechar PC",
            Some("pc_collection") => "Conferir totais do PC",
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
    if let Some(code) = message
        .strip_prefix("O PC não confirmou os filtros de proteção. [")
        .and_then(|value| value.strip_suffix(']'))
    {
        return Some(match code {
            "PH-SALE-PC-FILTER-COUNT" => "Contagem dos filtros do PC inválida",
            "PH-SALE-PC-FILTER-PANEL-OPEN" => "Painel de filtros do PC não abriu",
            "PH-SALE-PC-FILTER-PANEL-CLOSE" => "Painel de filtros do PC não fechou",
            "PH-SALE-PC-FILTER-CLEAR" => "Limpeza dos filtros do PC não foi confirmada",
            "PH-SALE-PC-FILTER-CONTROL" => "Controle de filtro do PC indisponível",
            "PH-SALE-PC-FILTER-OPTION" => "Opção de filtro do PC indisponível",
            "PH-SALE-PC-FILTER-TIER" => "Filtro de tier não confirmado",
            "PH-SALE-PC-FILTER-IV" => "Filtro de IV não confirmado",
            "PH-SALE-PC-FILTER-SHINY" => "Filtro de brilho não confirmado",
            "PH-SALE-PC-FILTER-FAVORITE" => "Filtro de favorito não confirmado",
            "PH-SALE-PC-PAGINATION" => "Paginação do PC não foi confirmada",
            "PH-SALE-PC-ROSTER" => "Leitura da caixa do PC inconsistente",
            "PH-SALE-PC-ROSTER-SIZE" => "Lote local de Pokémon excedeu o limite",
            _ => return None,
        });
    }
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
        SCREEN_COVERED,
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

#[cfg(test)]
static LIVE_PUBLISH_TEST_EVENTS: Mutex<BTreeMap<PathBuf, std::sync::mpsc::Sender<u8>>> = Mutex::new(BTreeMap::new());

#[cfg(test)]
static LIVE_SAVE_GATE: Mutex<BTreeMap<PathBuf, (std::sync::mpsc::Sender<u8>, std::sync::mpsc::Receiver<()>)>> = Mutex::new(BTreeMap::new());

#[cfg(test)]
static LIVE_CLAIM_STARTED: Mutex<BTreeMap<PathBuf, std::sync::mpsc::Sender<()>>> = Mutex::new(BTreeMap::new());

#[cfg(test)]
static LIVE_CLAIM_TEST_EVENTS: Mutex<BTreeMap<PathBuf, std::sync::mpsc::Sender<u8>>> = Mutex::new(BTreeMap::new());

fn offline_safe_to_park(
    dir: &Path,
    account: u8,
    character: &str,
    status: &Status,
    control: Control,
    offline: Option<&chrome_restock_offline::AccountState>,
    live: &LiveIdentity,
    now: u64,
) -> bool {
    let cycle_complete = offline.is_none_or(|state| {
        state.phase != chrome_restock_offline::Phase::RunningAutomatic
            || ((state.purchase_due.is_some() || state.sale_due.is_some())
                && state.purchase_due.is_none_or(|_| {
                    control.enabled && control.purchase_due.is_some_and(|due| due > now)
                })
                && state.sale_due.is_none_or(|_| {
                    control.runs_sales() && control.sale_due.is_some_and(|due| due > now)
                }))
    });
    cycle_complete
        && status.connected
        && status.character.as_deref() == Some(character)
        && !status.busy
        && !status.failed
        && !control.paused
        && control.review.is_none()
        && !control.return_pending
        && control.queue_waiting.is_none()
        && control.scheduled(now).is_none()
        && live.manual.is_none()
        && !test_file(dir, account).exists()
        && !vote_file(dir, account).exists()
        && !identity_busy(dir, character)
        && !(1..=4).filter(|slot| *slot != account).any(|slot| {
            let other = load_status(dir, slot);
            other.connected && other.character.as_deref() == Some(character)
        })
}

fn should_repark_manual_online(
    state: &chrome_restock_offline::AccountState,
    offline_ready: bool,
    profile_character: Option<&str>,
) -> bool {
    offline_ready
        && state.phase == chrome_restock_offline::Phase::ManualOnline
        && profile_character != Some(state.character.as_str())
}

fn effects_idle(control: Control, now: u64) -> bool {
    !control.paused && !control.return_pending && control.review.is_none()
        && control.scheduled(now + 2).is_none()
}

fn locate_effects_control(
    bridge: &mut Bridge<'_, impl Write>, status: &Status, step: &str,
) -> Result<(Instant, Value), String> {
    let request = json!({
        "action": "summary_effects", "origin": GAME, "step": step,
        "document_href": status.document_href, "document_token": status.document_token
    });
    let started = Instant::now();
    let reply = bridge.exchange(&request)?;
    // Waiting for the previous click must never extend the life of a pointer.
    if matches!(step, "boosts" | "close") && reply == json!({"locate":true}) {
        let started = Instant::now();
        return Ok((started, bridge.exchange(&request)?));
    }
    Ok((started, reply))
}

fn inspect_effects(
    dir: &Path, account: u8, status: &Status, bridge: &mut Bridge<'_, impl Write>,
) -> Result<(), String> {
    let mut step = "open";
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        let report = |phase: &str, error: &str| {
            #[cfg(feature = "dev-logs")]
            {
                let cause = match error {
                    "summary_pointer_expired" => "Posição vencida",
                    "summary_control_busy" => "Controle ocupado",
                    "summary_effects_game_busy" => "Interação não confirmada",
                    "A página do jogo retornou uma resposta inválida." => "Resposta inválida",
                    "O painel não respondeu. Confira o resultado no jogo antes de repetir." => "Tempo esgotado",
                    _ => screen_failure(error).unwrap_or("Leitura interrompida"),
                };
                activity(dir, account, "aviso", "Resumo", &format!("Consulta · {step} · {phase} · {cause}"));
            }
            #[cfg(not(feature = "dev-logs"))]
            let _ = (phase, error);
        };
        // Yield the overlay before measuring an in-flight control. The initial
        // probe and passive waits must leave the Hub interactive.
        let lease = matches!(step, "point" | "boosts" | "close")
            .then(|| reserve_game_pointer(dir))
            .transpose()
            .inspect_err(|error| report("liberar", error))?;
        let (started, reply) = locate_effects_control(bridge, status, step)
            .inspect_err(|error| report("localizar", error))?;
        if reply == json!({"done":true}) {
            return Ok(());
        }
        if matches!(step, "open" | "continue") && reply == json!({"locate":true}) {
            step = "point";
            continue;
        }
        if step == "boosts" && reply == json!({"skip":true}) {
            step = "close";
            continue;
        }
        if matches!(step, "verify" | "continue") || reply.as_object().is_none_or(|v| v.len() != 1) {
            return Err(SCREEN_PANEL.into());
        }
        let pointer = reply.get("pointer").ok_or(SCREEN_PANEL)?;
        let lease = match lease {
            Some(lease) => lease,
            None => reserve_game_pointer(dir).inspect_err(|error| report("liberar", error))?,
        };
        dispatch_game_click(&lease, dir, account, pointer.clone(), || {
            let live = bridge.identity.lock().map_err(|e| e.to_string())?;
            let _guard = try_lock_control(dir).map_err(|_| "summary_control_busy")?;
            let saved = read_controls(dir).map_err(|e| e.to_string())?;
            if !live.matches_binding(bridge.revision, status)
                || live.manual.is_some()
                || !effects_idle(control_for(dir, account, saved.get(&bridge.character)), epoch_seconds())
                || test_file(dir, account).try_exists().unwrap_or(true)
                || vote_file(dir, account).try_exists().unwrap_or(true)
            {
                return Err(SCREEN_PANEL.into());
            }
            if started.elapsed() > Duration::from_millis(500) {
                return Err("summary_pointer_expired".into());
            }
            Ok(())
        }).inspect_err(|error| report("acionar", error))?;
        drop(lease);
        step = match step {
            "open" => "boosts",
            "boosts" => "close",
            "close" => "verify",
            "point" => "continue",
            _ => return Err(SCREEN_PANEL.into()),
        };
        thread::sleep(Duration::from_millis(if step == "continue" { 120 } else { 250 }));
    }
    Err(SCREEN_PANEL.into())
}

fn report_offline_failure(dir: &Path, diagnostic: crate::chrome_telemetry::Diagnostic) {
    if let Some(state) = dir.parent() {
        crate::chrome_telemetry::report_failure(state, diagnostic);
    }
}

fn serve_bridge(
    dir: &Path,
    account: u8,
    bridge: &mut Bridge<'_, impl Write>,
) -> Result<(), String> {
    let path = status_file(dir, account);
    let mut status = Status::default();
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
    let mut next_effects = Instant::now();
    let mut last_return_probe: Option<Instant> = None;
    let mut idle_return_delay = RETURN_CHECK_DELAY;
    let mut stalled_documents = BTreeMap::<String, (String, FailureNotice)>::new();
    let mut last_reload = BTreeMap::<String, Instant>::new();
    let mut attempted_away_closes = HashSet::new();
    let mut claim_failure_logged = false;
    let mut publication_failure_logged = false;
    let mut offline_settings_error_logged = false;
    let mut offline_state_error_logged = false;
    let mut offline_state_write_error_logged = false;
    let mut offline_wake_sent: Option<String> = None;
    let mut offline_wake_attempts = 0_u8;
    let mut offline_wake_last: Option<Instant> = None;
    let mut pending_discovery: Option<(LiveDiscoveryTicket, Option<LiveDiscoveryResult>)> = None;
    loop {
        let before = status.clone();
        let (revision, session, profile) = {
            let live = bridge.identity.lock().map_err(|e| e.to_string())?;
            (live.revision, live.session(), live.profile.clone())
        };
        let profile_character = profile.as_ref().and_then(|profile| profile.character.clone());
        let profile_token = profile.as_ref().and_then(|profile| profile.token.clone());
        let profile_href = profile.as_ref().and_then(|profile| profile.href.clone());
        let now_instant = Instant::now();
        let offline_settings = match chrome_restock_offline::snapshot(dir) {
            Ok(settings) => Some(settings),
            Err(_) => {
                if !offline_settings_error_logged {
                    activity(dir, account, "aviso", "Conta offline", "Preferência offline indisponível.");
                    report_offline_failure(
                        dir,
                        crate::chrome_telemetry::Diagnostic::OfflineReadFailed,
                    );
                    offline_settings_error_logged = true;
                }
                None
            }
        };
        let (mut offline_state, offline_state_invalid) = match
            chrome_restock_offline::read_account_state(dir, account)
        {
            Ok(state) => (state, false),
            Err(_) => {
                if !offline_state_error_logged {
                    activity(dir, account, "aviso", "Conta offline", "Estado offline inválido; aguardando recuperação segura.");
                    report_offline_failure(
                        dir,
                        crate::chrome_telemetry::Diagnostic::OfflineReadFailed,
                    );
                    offline_state_error_logged = true;
                }
                (None, true)
            }
        };
        let mut offline_ready = false;
        let mut offline_manual = false;
        if let Some(state) = &offline_state {
            let art = chrome_restock_offline::art(account).unwrap_or_default();
            let mut live = bridge.identity.lock().map_err(|e| e.to_string())?;
            offline_ready = live.offline_page_ready(&state.ticket, art, now_instant);
            offline_manual = live.take_offline_manual(&state.ticket, art, now_instant);
        }
        if let Some(state) = &mut offline_state {
            let previous = state.clone();
            if offline_manual
                && matches!(previous.phase, chrome_restock_offline::Phase::Parking
                    | chrome_restock_offline::Phase::Parked
                    | chrome_restock_offline::Phase::WakingAutomatic
                    | chrome_restock_offline::Phase::WakingManual
                    | chrome_restock_offline::Phase::ManualPending
                    | chrome_restock_offline::Phase::ManualOnline)
            {
                state.phase = chrome_restock_offline::Phase::ManualPending;
                state.visit = offline_settings.map_or(state.visit, |settings| settings.visit.max(state.visit));
            } else if offline_ready && previous.phase == chrome_restock_offline::Phase::Parking {
                state.phase = chrome_restock_offline::Phase::Parked;
            // The offline heartbeat can outlive its document after a manual wake.
            } else if should_repark_manual_online(state, offline_ready, profile_character.as_deref()) {
                state.phase = chrome_restock_offline::Phase::Parked;
            }
            if !matches!(state.phase, chrome_restock_offline::Phase::ManualOnline | chrome_restock_offline::Phase::Parking)
                && offline_settings.is_some_and(|settings| settings.visit > state.visit)
            {
                state.visit = offline_settings.map_or(state.visit, |settings| settings.visit);
            }
            if *state != previous {
                match chrome_restock_offline::write_account_state(dir, account, state) {
                    Ok(()) => offline_state_write_error_logged = false,
                    Err(_) => {
                        *state = previous;
                        if !offline_state_write_error_logged {
                            activity(dir, account, "erro", "Conta offline", "Não foi possível salvar o estado offline.");
                            report_offline_failure(
                                dir,
                                crate::chrome_telemetry::Diagnostic::OfflineWriteFailed,
                            );
                            offline_state_write_error_logged = true;
                        }
                    }
                }
            }
        }
        let mut reconnecting_offline_automatic = false;
        let mut reconnecting_offline_manual = false;
        if let (Some(state), Some(character)) = (&mut offline_state, profile_character.as_deref()) {
            let previous = state.phase;
            if character == state.character {
                if state.phase == chrome_restock_offline::Phase::WakingAutomatic {
                    state.phase = chrome_restock_offline::Phase::RunningAutomatic;
                    reconnecting_offline_automatic = true;
                } else if state.phase == chrome_restock_offline::Phase::WakingManual {
                    state.phase = chrome_restock_offline::Phase::ManualOnline;
                    reconnecting_offline_manual = true;
                } else if state.phase == chrome_restock_offline::Phase::RunningAutomatic {
                    reconnecting_offline_automatic = true;
                } else if state.phase == chrome_restock_offline::Phase::ManualOnline {
                    reconnecting_offline_manual = true;
                }
            }
            if state.phase != previous {
                match chrome_restock_offline::write_account_state(dir, account, state) {
                    Ok(()) => {
                        offline_state_write_error_logged = false;
                        if matches!(previous, chrome_restock_offline::Phase::WakingAutomatic
                            | chrome_restock_offline::Phase::WakingManual)
                        {
                            offline_wake_sent = None;
                            offline_wake_attempts = 0;
                            offline_wake_last = None;
                        }
                    }
                    Err(_) => {
                        state.phase = previous;
                        reconnecting_offline_automatic = false;
                        reconnecting_offline_manual = false;
                        if !offline_state_write_error_logged {
                            activity(dir, account, "erro", "Conta offline", "Não foi possível salvar o estado offline.");
                            report_offline_failure(
                                dir,
                                crate::chrome_telemetry::Diagnostic::OfflineWriteFailed,
                            );
                            offline_state_write_error_logged = true;
                        }
                    }
                }
            }
        }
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
        let mut offline_blocked = offline_state_invalid
            && offline_settings.is_some_and(|settings| settings.enabled[usize::from(account - 1)])
            || offline_state.as_ref().is_some_and(|state| match state.phase {
                chrome_restock_offline::Phase::Parking
                | chrome_restock_offline::Phase::Parked
                | chrome_restock_offline::Phase::WakingAutomatic
                | chrome_restock_offline::Phase::ManualPending
                | chrome_restock_offline::Phase::WakingManual => true,
                chrome_restock_offline::Phase::RunningAutomatic
                | chrome_restock_offline::Phase::ManualOnline => {
                    profile_character.as_deref() != Some(state.character.as_str())
                }
            });
        if offline_blocked && let Some(character) = profile_character.as_deref() {
            status.character = Some(character.to_owned());
            status.message = "Aguardando a identificação correta da conta offline.".into();
        }
        if offline_state.as_ref().is_some_and(|state| state.phase == chrome_restock_offline::Phase::Parked) {
            status.connected = false;
            status.character = None;
            status.email = None;
            status.avatar = None;
            status.level = None;
            status.message = "Conta offline".into();
        }
        if offline_ready
            && !offline_state_invalid
            && let (Some(settings), Some(mut state)) = (offline_settings, offline_state.clone())
            && (offline_wake_sent.as_deref() != Some(state.ticket.as_str())
                || (offline_wake_attempts < 3
                    && offline_wake_last.is_some_and(|last| last.elapsed() >= Duration::from_secs(8))))
            && profile_character
                .as_deref()
                .is_none_or(|character| character == state.character)
        {
            let manual = matches!(
                state.phase,
                chrome_restock_offline::Phase::ManualPending
                    | chrome_restock_offline::Phase::WakingManual
            );
            let automatic = matches!(
                state.phase,
                chrome_restock_offline::Phase::Parked
                    | chrome_restock_offline::Phase::WakingAutomatic
            ) && settings.enabled[usize::from(account - 1)];
            if manual || automatic {
                let live_manual = bridge
                    .identity
                    .lock()
                    .map_err(|error| error.to_string())?
                    .manual
                    .is_some();
                let now = epoch_seconds();
                let ticket = state.ticket.clone();
                let character = state.character.clone();
                let (control, (permitted, purchase_due, sale_due)) = edit_control(dir, account, &character, |control| {
                    let permitted = !status.busy
                        && !control.return_pending
                        && if automatic {
                            !status.failed
                                && !control.paused
                                && control.review.is_none()
                                && control.scheduled(now).is_some()
                                && !live_manual
                                && !test_file(dir, account).exists()
                                && !vote_file(dir, account).exists()
                                && !identity_busy(dir, &character)
                        } else {
                            true
                        };
                    let purchase_due = control
                        .purchase_due
                        .filter(|due| control.enabled && *due <= now);
                    let sale_due = control
                        .sale_due
                        .filter(|due| control.runs_sales() && *due <= now);
                    if permitted
                        && !control.paused
                        && !control.return_pending
                        && let Some(waiting) = control.queued_for_return(now)
                    {
                        let _ = control.note_queue_transition(Some(waiting));
                    }
                    Ok((permitted, purchase_due, sale_due))
                })?;
                let _ = control;
                if permitted {
                    let previous = state.phase;
                    state.phase = if manual {
                        chrome_restock_offline::Phase::WakingManual
                    } else {
                        chrome_restock_offline::Phase::WakingAutomatic
                    };
                    if automatic {
                        state.purchase_due = purchase_due.or(state.purchase_due);
                        state.sale_due = sale_due.or(state.sale_due);
                    }
                    if chrome_restock_offline::write_account_state(dir, account, &state).is_ok() {
                        let frame = json!({
                            "type": OFFLINE_TYPE,
                            "action": "wake",
                            "ticket": ticket,
                            "art": chrome_restock_offline::art(account).unwrap_or_default(),
                        });
                        write_frame(&mut bridge.output, &frame)
                            .map_err(|error| error.to_string())?;
                        offline_state = Some(state);
                        if offline_wake_sent.as_deref() != Some(ticket.as_str()) {
                            offline_wake_attempts = 0;
                        }
                        offline_wake_sent = Some(ticket);
                        offline_wake_attempts = offline_wake_attempts.saturating_add(1);
                        offline_wake_last = Some(Instant::now());
                        offline_state_write_error_logged = false;
                    } else {
                        state.phase = previous;
                        if !offline_state_write_error_logged {
                            activity(dir, account, "erro", "Conta offline", "Não foi possível salvar a retomada.");
                            report_offline_failure(
                                dir,
                                crate::chrome_telemetry::Diagnostic::OfflineWriteFailed,
                            );
                            offline_state_write_error_logged = true;
                        }
                    }
                }
            }
        }
        if offline_wake_attempts >= 3
            && offline_state.as_ref().is_some_and(|state| {
                matches!(state.phase, chrome_restock_offline::Phase::WakingAutomatic
                    | chrome_restock_offline::Phase::WakingManual)
            })
        {
            status.message = "Entre no jogo para continuar a rotina.".into();
        }
        let park_now_ms = epoch_milliseconds();
        if let (Some(settings), Some(mut state)) = (offline_settings, offline_state.clone())
            && let Some(character) = profile_character.as_deref()
        {
            let same_live_character = character == state.character;
            let cancelled = !settings.enabled[usize::from(account - 1)]
                || !settings.away
                || settings.visit > state.visit;
            let due = read_controls(dir).ok().is_some_and(|controls| {
                control_for(dir, account, controls.get(character))
                    .scheduled(epoch_seconds())
                    .is_some()
            });
            if chrome_restock_offline::should_release_park(
                &state,
                park_now_ms,
                same_live_character,
                offline_ready,
                cancelled,
                due,
            ) {
                let next_visit_is_active = settings.enabled[usize::from(account - 1)]
                    && settings.away
                    && settings.visit > state.visit;
                state.phase = chrome_restock_offline::Phase::ManualOnline;
                if !next_visit_is_active {
                    state.visit = settings.visit.max(state.visit);
                }
                match chrome_restock_offline::write_account_state(dir, account, &state) {
                    Ok(()) => {
                        offline_state = Some(state);
                        reconnecting_offline_manual = true;
                        offline_blocked = false;
                        status.message = "A conta permaneceu online. A rotina pode continuar.".into();
                    }
                    Err(_) => {
                        if !offline_state_write_error_logged {
                            activity(dir, account, "erro", "Conta offline", "Não foi possível salvar o estado offline.");
                            report_offline_failure(
                                dir,
                                crate::chrome_telemetry::Diagnostic::OfflineWriteFailed,
                            );
                            offline_state_write_error_logged = true;
                        }
                    }
                }
            }
        }
        let mut admission = None;
        let mut seat_job_guard = None;
        let mut intervals = None;
        let mut probe_effects = false;
        let mut live_discovery = None;
        let work = if !offline_blocked && let Some(profile) = profile
            && let Some(character) = profile.character
        {
            if changed || status.document_token != profile.token || status.document_href != profile.href {
                last_return_probe = None;
                idle_return_delay = RETURN_CHECK_DELAY;
            }
            status.character = Some(character.clone());
            status.email = profile.email;
            status.avatar = profile.avatar;
            status.level = profile.level;
            status.live = profile.lives;
            status.document_href = profile.href.clone();
            status.document_token = profile.token.clone();
            status.connected = true;
            bridge.revision = revision;
            bridge.character.clone_from(&character);
            if changed {
                edit_control(dir, account, &character, |control| {
                    if !(1..=4).filter(|slot| *slot != account).any(|slot| {
                        let other = load_status(dir, slot);
                        other.connected && other.character.as_deref() == Some(&character)
                    }) {
                        let now = epoch_seconds();
                        if (reconnecting_offline_automatic || reconnecting_offline_manual)
                            && !control.paused
                            && !control.return_pending
                            && let Some(waiting) = control.queued_for_return(now)
                        {
                            let _ = control.note_queue_transition(Some(waiting));
                        }
                        control.reconnect(now);
                    }
                    Ok(())
                })?;
                atomic_write(&path, &status).map_err(|e| e.to_string())?;
            }
            admission = chrome_update::try_job(dir).map_err(|e| e.to_string())?;
            let (control, (test, job, queue_notice)) = {
                let mut live = bridge.identity.lock().map_err(|e| e.to_string())?;
                edit_control(dir, account, &character, |control| {
                    let now = epoch_seconds();
                    let has_test = test_file(dir, account).exists();
                    let has_vote = vote_file(dir, account).exists();
                    #[cfg(test)]
                    if let Some(sender) = LIVE_CLAIM_STARTED.lock().unwrap().get(dir) { let _ = sender.send(()); }
                    let claim = if pending_discovery.is_none() { claim_live_discovery(dir, account, &session) } else { Ok(None) };
                    #[cfg(test)]
                    if let Some(sender) = LIVE_CLAIM_TEST_EVENTS.lock().unwrap().get(dir) {
                        let _ = sender.send(match &claim { Err(_) => 0, Ok(None) => 1, Ok(Some(_)) => 2 });
                    }
                    let claimed = match claim {
                        Ok(claimed) => { claim_failure_logged = false; claimed }
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => None,
                        Err(_) => {
                            if !claim_failure_logged {
                                log_live_discovery_failure(dir, account, "live_discovery.claim.read_failed");
                                claim_failure_logged = true;
                            }
                            None
                        }
                    };
                    if let Some(ticket) = claimed {
                        let blocked = admission.is_none()
                            || live.revision != revision
                            || live.manual.is_some()
                            || identity_busy(dir, &character)
                            || status.busy
                            || control.paused
                            || control.return_pending
                            || control.scheduled(now).is_some()
                            || has_test
                            || has_vote;
                        if blocked {
                            #[cfg(test)]
                            if let Some((ready, resume)) = {
                                LIVE_SAVE_GATE.lock().unwrap().remove(dir)
                            } { let _ = ready.send(1); let _ = resume.recv_timeout(Duration::from_secs(3)); }
                            pending_discovery = Some((ticket, None));
                            return Ok((None, None, None));
                        }
                        seat_job_guard = try_seat_job(dir).map_err(|error| error.to_string())?;
                        if seat_job_guard.is_none() {
                            #[cfg(test)]
                            if let Some((ready, resume)) = {
                                LIVE_SAVE_GATE.lock().unwrap().remove(dir)
                            } { let _ = ready.send(2); let _ = resume.recv_timeout(Duration::from_secs(3)); }
                            pending_discovery = Some((ticket, None));
                            return Ok((None, None, None));
                        }
                        live_discovery = Some(ticket);
                        status.busy = true;
                        if !status.failed {
                            status.message = "Buscando lives parceiras…".into();
                        }
                        atomic_write(&path, &status).map_err(|error| error.to_string())?;
                        return Ok((None, None, None));
                    }
                    if admission.is_none() || live.revision != revision {
                        return Ok((None, None, None));
                    }
                    if identity_busy(dir, &character) {
                        return Ok((None, None, None));
                    }
                    let mut queue_notice = if control.paused || control.return_pending {
                        control.note_return_wait(now)
                    } else {
                        None
                    };
                    if control.return_pending
                        && let Some((old, notice)) = stalled_documents.get(&character)
                    {
                        status.failed = true;
                        status.return_notice = None;
                        status.failure_notice = Some(*notice);
                        status.message = notice.title().into();
                        if status.document_token.as_ref().is_none_or(|token| token == old) {
                            return Ok((None, None, queue_notice));
                        }
                    }
                    let elapsed = last_return_probe.map_or(Duration::MAX, |last| last.elapsed());
                    if control.return_check_due(now, live.manual, has_test, elapsed >= idle_return_delay) {
                        if has_vote {
                            seat_job_guard = try_seat_job(dir).map_err(|e| e.to_string())?;
                            if seat_job_guard.is_none() {
                                return Ok((None, None, queue_notice));
                            }
                            if claim_vote(dir, account, &session).map_err(|e| e.to_string())? {
                                status.busy = true;
                                atomic_write(&path, &status).map_err(|e| e.to_string())?;
                                return Ok((None, Some(Job::Vote), queue_notice));
                            }
                        }
                        if elapsed < RETURN_CHECK_DELAY {
                            return Ok((None, None, queue_notice));
                        }
                        queue_notice = control.note_return_wait(now).or(queue_notice);
                        status.busy = true;
                        atomic_write(&path, &status).map_err(|e| e.to_string())?;
                        return Ok((None, Some(Job::VerifyReturn), queue_notice));
                    }
                    let scheduled = control.scheduled(now);
                    if scheduled.is_some() || live.manual.is_some() || has_test || has_vote {
                        seat_job_guard = try_seat_job(dir).map_err(|e| e.to_string())?;
                        if seat_job_guard.is_none() {
                            let blocked = scheduled
                                .and_then(Job::auto_routine)
                                .and_then(|routine| control.note_queue_transition(Some(routine)));
                            return Ok((None, None, blocked.or(queue_notice)));
                        }
                    }
                    if scheduled.is_none() && live.manual.is_none() && !has_test && !has_vote {
                        if now_instant >= next_effects && effects_idle(*control, now)
                            && status.connected && !status.busy && status.document_token.is_some()
                            && status.document_href.is_some() && dir.join("desktop.json").is_file()
                        {
                            next_effects = now_instant + Duration::from_secs(5);
                            seat_job_guard = try_seat_job(dir).map_err(|e| e.to_string())?;
                            probe_effects = seat_job_guard.is_some();
                        }
                        return Ok((None, None, queue_notice));
                    }
                    let test = if live.manual.is_none() && has_test {
                        claim_test(dir, account, &character, &session)
                            .map_err(|e| e.to_string())?
                            .filter(|test| test.allowed(*control))
                    } else {
                        None
                    };
                    let mut job = test.map(TestRequest::job).or_else(|| live.manual.take());
                    if job.is_none()
                        && has_vote
                        && claim_vote(dir, account, &session).map_err(|e| e.to_string())?
                    {
                        job = Some(Job::Vote);
                    }
                    let job = job.or(scheduled);
                    if let Some(job) = job {
                        if job.requires_hunt_return() && !control.return_pending {
                            control.return_pending = true;
                            control.return_activity = None;
                            control.return_title = None;
                            control.hunt_return_attempted = false;
                            control.hunt_return_fallback_attempted = false;
                        }
                        if let Some(review) = test.and_then(TestRequest::review) {
                            control.paused = true;
                            control.review = Some(review);
                        } else if let Some(routine) = job.auto_routine() {
                            // An interrupted round must keep its identity and routine blocked.
                            control.paused = true;
                            control.review = Some(routine.into());
                            queue_notice = control.admit(job, now).or(queue_notice);
                        }
                        status.busy = true;
                        atomic_write(&path, &status).map_err(|e| e.to_string())?;
                    }
                    Ok((test, job, queue_notice))
                })?
            };
            intervals = Some((control.prefs.hours, control.sales_hours()));
            control.publish(&mut status);
            if let Some(waiting) = queue_notice {
                log_queue_wait(
                    dir,
                    account,
                    waiting,
                    control.return_pending,
                    control.review,
                );
            }
            if control.return_pending && job.is_none() && !status.failed {
                status.message = if control.review.is_some() {
                    "Aguardando retorno à Hunt e conferência do resultado.".into()
                } else {
                    "Aguardando confirmação do retorno à Hunt.".into()
                };
            } else if changed && status.paused {
                status.message = control.review_instruction().into();
                activity(dir, account, "aviso", "Automação", &status.message);
            }
            job.map(|job| (character, control, test, job))
        } else {
            None
        };
        if probe_effects && inspect_effects(dir, account, &status, bridge).is_err() {
            activity(dir, account, "aviso", "Resumo", "Leitura de Mecânicas interrompida.");
            next_effects = Instant::now() + Duration::from_secs(10);
        }
        if let Some(ticket) = live_discovery.take() {
            let character = bridge.character.clone();
            let result = match run_live_discovery(dir, account, &character, &ticket, bridge) {
                Ok(result) => Some(result),
                Err(error) => {
                    if let Some(code) = live_discovery_log_code(&error) {
                        log_live_discovery_failure(dir, account, code);
                    }
                    None
                }
            };
            pending_discovery = Some((ticket, result));
            status.busy = false;
            if status.connected && !status.failed { status.message = "Pronto para consultar".into(); }
            atomic_write(&path, &status).map_err(|error| error.to_string())?;
        }
        if let Some((ticket, result)) = pending_discovery.as_ref() {
            let document = result.as_ref().map(|result| LiveDiscoveryDocument {
                href: result.document_href.clone(), token: result.document_token.clone(),
            });
            let saved = try_save_live_discovery_result(
                dir, ticket,
                result.as_ref().map_or(LiveDiscoveryStatus::Failed, |r| r.status),
                result.as_ref().is_some_and(|r| r.restored), document.as_ref(),
                result.as_ref().map_or_else(Vec::new, |r| r.twitch.clone()),
                result.as_ref().map_or_else(Vec::new, |r| r.kick.clone()),
                result.as_ref().map_or_else(BTreeMap::new, |r| r.viewers.clone()),
                result.as_ref().map_or_else(LiveCatalogTimes::default, |r| r.platform_captured_at.clone()),
            );
            #[cfg(test)]
            if let Some(sender) = LIVE_PUBLISH_TEST_EVENTS.lock().unwrap().get(dir) {
                let _ = sender.send(match &saved { Ok(()) => 2, Err(error) if error.kind() == io::ErrorKind::WouldBlock => 1, Err(_) => 0 });
            }
            match saved {
                Ok(()) => { let _ = clear_live_discovery_cancel(dir, ticket); pending_discovery = None; publication_failure_logged = false; }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(_) => {
                    if !publication_failure_logged {
                        log_live_discovery_failure(dir, account, "live_discovery.result.persist_failed");
                        publication_failure_logged = true;
                    }
                }
            }
        }
        let ran_job = work.is_some();
        if let Some((character, control, test, job)) = work {
            let verifying_return = job == Job::VerifyReturn;
            status.busy = true;
            if !verifying_return {
                status.operation_id += 1;
                status.return_notice = None;
                status.failed = false;
                status.failure_notice = None;
                status.quotes.clear();
            }
            status.message = match job {
                Job::Inspect | Job::Review(_) => "Consultando estoque…",
                Job::Sale => "Processando vendas…",
                Job::VerifyReturn if status.failed => status.message.as_str(),
                Job::VerifyReturn => "Conferindo retorno à Hunt…",
                Job::Refill => "Verificando reposição…",
                Job::TestPurchase => "Testando a compra de uma unidade…",
                #[cfg(feature = "dev-logs")]
                Job::TestLoot(_) => "Conferindo o lote de loot…",
                Job::SalePreview => "Conferindo proteção e favoritos…",
                Job::Vote => "Abrindo a tela de votação…",
            }
            .into();
            atomic_write(&path, &status).map_err(|e| e.to_string())?;
            #[cfg(feature = "dev-logs")]
            let log_run = chrome_activity::AutomationRun::new(status.character.as_deref());
            #[cfg(feature = "dev-logs")]
            {
                if !verifying_return {
                    bridge.failure = None;
                    bridge.last_stage = None;
                }
                bridge.failure_evidence = job.auto_routine().map(|_| FailureEvidence {
                    dir: dir.to_path_buf(),
                    account,
                    run: log_run.clone(),
                    operation_visible: false,
                    attempted: false,
                });
            }
            #[cfg(feature = "dev-logs")]
            if !verifying_return {
                log_run.emit(
                    dir,
                    account,
                    "info",
                    "automacao.inicio",
                    &format!("{} · {}", job.name(), status.message),
                );
            }
            let mut visit = MarketVisit::default();
            let unconfirmed = Cell::new(false);
            let history_error = Cell::new(false);
            let confirmed_transaction = Cell::new(false);
            let recorded = || confirmed_transaction.get() && !unconfirmed.get() && !history_error.get();
            let mut current_routine = None;
            let can_buy = || {
                let Ok(controls) = read_controls(dir) else {
                    return false;
                };
                let current = control_for(dir, account, controls.get(&character));
                match test {
                    Some(test) => test.purchase().is_some() && test.running(current),
                    None => current.enabled && current.prefs == control.prefs,
                }
            };
            let sales_unchanged = || {
                let Ok(controls) = read_controls(dir) else {
                    return false;
                };
                let current = control_for(dir, account, controls.get(&character));
                current.sales == control.sales && match test {
                    #[cfg(feature = "dev-logs")]
                    Some(test @ TestRequest::Loot { .. }) => test.running(current),
                    Some(_) => false,
                    None => job == Job::SalePreview || current.runs_sales(),
                }
            };
            let mut prefs = control.prefs;
            let purchase = test.and_then(TestRequest::purchase);
            if let Some(test) = purchase {
                prefs.ball_target = 0;
                prefs.potion_target = 0;
                prefs.revive_target = 0;
                test.item.set_target(&mut prefs, test.stock + 1);
            }
            #[cfg(feature = "dev-logs")]
            if let Some(TestRequest::Quote { item, .. }) = test {
                prefs = Preferences::default();
                item.set_target(&mut prefs, 1);
            }
            let mut spent = None;
            let mut pending_toasts = Vec::new();
            let mut confirmed_before_return = None;
            let mut completed_sale = false;
            let mut return_verified = false;
            #[cfg(feature = "dev-logs")]
            let mut bought_items = false;
            let mut answer = if job == Job::VerifyReturn {
                let proof = verify_return_activity(
                    control.return_activity.unwrap_or(ActivityKind::Hunt),
                    control.return_target(),
                    |request| bridge.send(request),
                );
                return_verified = match proof {
                    // A reconnect may have lost the first click's reply. Observe once before acting.
                    Err(error) if error == HUNT_RETURN_AVAILABLE && control.hunt_return_attempted
                        && last_return_probe.is_none() => false,
                    Err(error) if error == HUNT_RETURN_AVAILABLE || error == AWAY_REPORT_BLOCKING => resume_pending_hunt(
                        dir, account, &status, control, bridge, &mut attempted_away_closes,
                        error == AWAY_REPORT_BLOCKING,
                    ).is_ok(),
                    result => result.is_ok(),
                };
                Ok(String::new())
            } else if job == Job::Vote {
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
                                let cleanup = matches!(phase, "pc_cleanup" | "pc_closed" | "loot_cancel");
                                let receipt = phase == "loot_result" && test.is_some();
                                if !cleanup && !receipt && !sales_unchanged() {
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
                                #[cfg(feature = "dev-logs")]
                                if let Some(TestRequest::Loot { cap, .. }) = test {
                                    if phase == "loot_prepare" {
                                        // Check the entire batch before clicking Sell All.
                                        if let Some(preview) = loot_test_preview(&result["count"], cap)? {
                                            return Ok(preview);
                                        }
                                        prepared_count = result["count"].as_u64();
                                    } else if receipt && (prepared_count.is_none()
                                        || result["quantity"].as_u64() != prepared_count
                                        || result["partial"] == true
                                        || !result["amount"].as_u64().is_some_and(|n| (1..=MAX_SAFE_JS_INTEGER).contains(&n)))
                                    {
                                        return Err("Faltou conferir a venda de loot.".into());
                                    }
                                }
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
                                    && result["quantity"]
                                        .as_u64()
                                        .is_some_and(|quantity| quantity > 0)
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
                        let sales = if test.is_some() {
                            Sales { loot: true, ..Sales::default() }
                        } else {
                            control.sales
                        };
                        #[cfg(feature = "dev-logs")]
                        let loot_id = matches!(job, Job::TestLoot(1..))
                            .then(|| format!("{}-{revision}-{}", std::process::id(), bridge.sequence));
                        run_sales(
                            sales,
                            job == Job::SalePreview,
                            &unconfirmed,
                            |request| {
                                #[cfg(feature = "dev-logs")]
                                if let Some(id) = &loot_id {
                                    return ask_test_loot(id, request, &unconfirmed, |step| ask(bridge, step));
                                }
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
                        !matches!(job, Job::Inspect | Job::Review(_)),
                        |request| {
                            let quoted = if let Some(test) = purchase
                                && request["action"] == "buy"
                            {
                                Some(test.quote(&request)?)
                            } else {
                                None
                            };
                            let quoting = matches!(job, Job::Inspect | Job::Review(_)) && request["action"] == "open";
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
                                if test.is_none() && chrome_dashboard::record_market(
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
                            if quoting && (control.review == Some(Review::Purchase)
                                || matches!(job, Job::Review(_)))
                            {
                                // Probe checks for an open confirmation without clicking it.
                                let ready = bridge
                                    .send(json!({"action":"leave","desktop":"probe",
                                    "resume":visit.resume,"return_to":visit.return_to}))?;
                                if ready["ready"] != true {
                                    return Err("O Poké Mart ainda não está disponível.".into());
                                }
                            }
                            if quoted.is_some() && result["quantity"] != 0 {
                                if result["quantity"] != 1 {
                                    return Err("A loja não confirmou o resultado da operação.".into());
                                }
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
                    current_routine = Some(match job { Job::Review(review) => review, _ => routine });
                    confirmed_transaction.set(false);
                    let result = perform(stage).and_then(|outcome| {
                        let outcome = outcome.finish_trade(recorded(), &mut confirmed_before_return)?;
                        completed_sale = outcome.completed_sale;
                        if !history_error.get() {
                            pending_toasts.extend(outcome.toast);
                        }
                        Ok(outcome.message)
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
            #[cfg(feature = "dev-logs")]
            if let Some(TestRequest::Quote { item, .. }) = test && answer.is_ok() {
                answer = status.quotes.get(item.name())
                    .map(|quote| format!("{} · estoque {} · ₽{} por unidade", item.name(), quote.stock, quote.price))
                    .ok_or_else(|| "A cotação do item não foi confirmada.".to_owned());
            }
            if job == Job::TestPurchase && spent.is_none()
                && answer.as_ref().is_ok_and(|message| !message.contains("Saldo insuficiente")
                    && !message.starts_with(LIMITED_AT_CHECKOUT))
            {
                answer = Err(format!(
                    "Compra de teste não realizada · {}",
                    answer.unwrap_or_default()
                ));
            }
            #[cfg(feature = "dev-logs")]
            if job.auto_routine().is_some()
                && !visit.load_stalled
                && let Err(error) = &answer
            {
                let stage = bridge.last_stage.unwrap_or("Operação automática");
                bridge.capture_failure_evidence(stage, Some(error), false);
            }
            if job.requires_hunt_return() && !visit.load_stalled {
                let expected = visit
                    .activity()
                    .or(control.return_activity)
                    .unwrap_or(ActivityKind::Hunt);
                return_verified = visit.returned
                    || verify_return_activity(expected, visit.return_to.clone(), |request| {
                        bridge.send(request)
                    })
                    .is_ok();
            }
            let proof_identity = if return_verified || matches!(job, Job::Review(_)) {
                Some(bridge.identity.lock().map_err(|e| e.to_string())?)
            } else {
                None
            };
            if proof_identity.as_ref().is_some_and(|live| !live.matches_binding(revision, &status)) {
                return_verified = false;
                if matches!(job, Job::Review(_)) {
                    answer = Err("A conta mudou durante a conferência.".into());
                }
            }
            // Scheduling and transaction telemetry depend on the trade, not the return probe.
            let failed_routine = current_routine.filter(|_| answer.is_err());
            if !verifying_return {
                status.failed = answer.is_err();
                if status.failed {
                    confirmed_before_return = None;
                } else if !return_verified && confirmed_before_return.is_none() && recorded() {
                    confirmed_before_return = pending_toasts.pop();
                }
            }
            let before_trade = !unconfirmed.get() && !confirmed_transaction.get();
            let defer_auto = job.auto_routine().is_some()
                && before_trade
                && answer.as_ref().is_err_and(|error| {
                    visit.load_stalled || temporary_market_block(error)
                });
            let (current, (queue_notice, recover)) = edit_control(dir, account, &character, |current| {
                let recover = visit.load_stalled
                    && !matches!(job, Job::Review(_))
                    && before_trade
                    && current.return_target() == visit.return_to
                    && *current == Control {
                        return_activity: visit.activity(),
                        return_title: current.return_title,
                        ..control
                    };
                if verifying_return && current.return_title != control.return_title {
                    return_verified = false;
                }
                current.sale_completed |= completed_sale;
                let waiting = current.finish_return(
                    job,
                    &visit,
                    control.return_activity,
                    return_verified,
                    epoch_seconds(),
                );
                if let Some(test) = test {
                    test.finish(current, unconfirmed.get());
                } else if confirmed_before_return.is_none()
                    || current.review == control.review || (!current.paused && current.review.is_none())
                {
                    // A different review introduced during the return keeps its own pause.
                    current.finished(
                        control,
                        epoch_seconds(),
                        job,
                        failed_routine,
                        unconfirmed.get(),
                        defer_auto,
                    );
                }
                let queue_notice = if job.auto_routine().is_some() {
                    current.note_queue_transition(current.queued_during(
                        control,
                        job,
                        epoch_seconds(),
                    ))
                } else {
                    waiting
                };
                Ok((queue_notice, recover))
            })?;
            drop(proof_identity);
            if recover
                && admission.is_some()
                && seat_job_guard.is_some()
                && !current.paused
                && current.review.is_none()
                && last_reload.get(&character).is_none_or(|last| {
                    last.elapsed() >= Duration::from_secs(AUTO_RETRY_DELAY)
                })
                && let Some(routine) = current_routine
                && let Some(token) = &status.document_token
            {
                let reload = bridge.recover_game(dir, account, &status, current);
                last_reload.insert(character.clone(), Instant::now());
                // A lost acknowledgement can mean the page already navigated.
                if reload != Ok(false) {
                    let notice = FailureNotice::for_job(job, routine, current.review);
                    stalled_documents.insert(character.clone(), (token.clone(), notice));
                }
                if reload != Ok(true) {
                    let reason = if reload.is_err() {
                        "Recarga do jogo sem confirmação. Aguardando nova página."
                    } else {
                        "Recarga não iniciada. Aguardando confirmação da atividade."
                    };
                    activity(dir, account, "aviso", "automacao.recuperacao", reason);
                }
            }
            if !current.return_pending {
                stalled_documents.remove(&character);
                attempted_away_closes.remove(&character);
            }
            if job.requires_hunt_return() || verifying_return {
                last_return_probe = current.return_pending.then(Instant::now);
                idle_return_delay = if verifying_return && current.return_pending {
                    (idle_return_delay * 2).min(Duration::from_secs(60))
                } else {
                    RETURN_CHECK_DELAY
                };
            }
            status.busy = false;
            intervals = Some((current.prefs.hours, current.sales_hours()));
            current.publish(&mut status);
            if let Some(waiting) = queue_notice {
                log_queue_wait(
                    dir,
                    account,
                    waiting,
                    current.return_pending,
                    current.review,
                );
            }
            if status.failed && !verifying_return {
                status.quotes.clear();
            }
            let result_message = answer.unwrap_or_else(|error| error);
            if verifying_return {
                status.clear_verified_return(current, return_verified);
                if !status.failed {
                    status.message = if current.return_pending {
                        "Aguardando confirmação do retorno à Hunt.".into()
                    } else if current.paused {
                        current.review_instruction().into()
                    } else {
                        "Retorno à Hunt verificado.".into()
                    };
                }
            } else if let Some(routine) = failed_routine {
                let notice = FailureNotice::for_job(job, routine, current.review);
                status.failure_notice = Some(notice);
                status.message = notice.title().into();
                if (job.auto_routine().is_some() || test.and_then(TestRequest::review).is_some())
                    && let Some(state) = dir.parent()
                    && let Some(diagnostic) = notice.diagnostic(result_message.contains(CHECKOUT_DIAGNOSTIC))
                {
                    chrome_telemetry::report_failure(state, diagnostic);
                }
            } else {
                status.message = result_message.clone();
                if let Some(total) = spent {
                    status.message.push_str(&format!(" · ₽{total}"));
                }
            }
            #[cfg(feature = "dev-logs")]
            if !verifying_return {
                let (level, message) = if let Some(toast) = &confirmed_before_return {
                    let cause = bridge.failure.map_or("retorno sem confirmação", |(_, category)| category);
                    let result = if current.return_pending { "pendente" } else { "verificado depois" };
                    ("aviso", format!("{} · Voltar ao jogo · {cause} · Retorno {result}.", toast.title))
                } else if status.failed {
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
            if let (Some(routine), Some(toast)) = (current_routine, confirmed_before_return)
                && current.review.is_none() && !current.paused
            {
                if current.return_pending {
                    status.show_return_notice(routine, &toast, current.return_activity);
                } else if return_verified {
                    status.message.clone_from(&toast.title);
                    pending_toasts.push(toast);
                }
            }
            if !verifying_return {
                publish_results(&mut status, pending_toasts);
            }
            atomic_write(&path, &status).map_err(|e| e.to_string())?;
        }
        let latest_settings = chrome_restock_offline::snapshot(dir).ok();
        if !offline_state_invalid
            && let Some(settings) = latest_settings
            && let Some(character) = profile_character.as_deref()
            && let (Some(token), Some(href)) = (profile_token.as_deref(), profile_href.as_deref())
        {
            let enabled = settings.enabled[usize::from(account - 1)];
            let current = offline_state.clone();
            let running_auto = current.as_ref().is_some_and(|state| {
                state.phase == chrome_restock_offline::Phase::RunningAutomatic
            });
            let new_visit = current.as_ref().is_some_and(|state| {
                state.phase == chrome_restock_offline::Phase::ManualOnline
                    && settings.away
                    && settings.visit > state.visit
            });
            let fresh_visit = current.is_none() && settings.away && enabled;
            let retry_park = current.as_ref().is_some_and(|state| {
                chrome_restock_offline::should_retry_park(state, epoch_milliseconds())
            });
            if running_auto && !enabled {
                if let Some(mut state) = current.clone() {
                    state.phase = chrome_restock_offline::Phase::ManualOnline;
                    chrome_restock_offline::write_account_state(dir, account, &state)
                        .map_err(|error| {
                            if !offline_state_write_error_logged {
                                report_offline_failure(
                                    dir,
                                    crate::chrome_telemetry::Diagnostic::OfflineWriteFailed,
                                );
                                offline_state_write_error_logged = true;
                            }
                            error.to_string()
                        })?;
                }
            } else if enabled && (running_auto || new_visit || fresh_visit || retry_park) {
                let expected = current.as_ref().is_none_or(|state| state.character == character);
                let controls = read_controls(dir).ok();
                let control = controls
                    .as_ref()
                    .map(|controls| control_for(dir, account, controls.get(character)));
                let live = bridge.identity.lock().map_err(|error| error.to_string())?;
                let safe = expected
                    && control.is_some_and(|control| {
                        offline_safe_to_park(
                            dir,
                            account,
                            character,
                            &status,
                            control,
                            current.as_ref(),
                            &live,
                            epoch_seconds(),
                        )
                    });
                drop(live);
                if safe && (running_auto || new_visit || fresh_visit || retry_park) {
                    let state = if retry_park {
                        current.clone()
                    } else {
                        chrome_restock_offline::new_ticket().ok().map(|ticket| {
                            chrome_restock_offline::AccountState {
                                visit: current.as_ref().map_or(settings.visit, |old| old.visit.max(settings.visit)),
                                character: character.to_owned(),
                                ticket,
                                phase: chrome_restock_offline::Phase::Parking,
                                purchase_due: None,
                                sale_due: None,
                                park_attempts: 0,
                                park_sent_at_ms: None,
                            }
                        })
                    };
                    if let Some(mut state) = state {
                        state.phase = chrome_restock_offline::Phase::Parking;
                        state.park_attempts = state.park_attempts.saturating_add(1);
                        state.park_sent_at_ms = Some(epoch_milliseconds());
                        chrome_restock_offline::write_account_state(dir, account, &state)
                            .map_err(|error| {
                                if !offline_state_write_error_logged {
                                    report_offline_failure(
                                        dir,
                                        crate::chrome_telemetry::Diagnostic::OfflineWriteFailed,
                                    );
                                    offline_state_write_error_logged = true;
                                }
                                error.to_string()
                            })?;
                        let frame = json!({
                            "type": OFFLINE_TYPE,
                            "action": "park",
                            "ticket": state.ticket.clone(),
                            "art": chrome_restock_offline::art(account).unwrap_or_default(),
                            "character": state.character.clone(),
                            "token": token,
                            "href": href,
                        });
                        write_frame(&mut bridge.output, &frame)
                            .map_err(|error| error.to_string())?;
                        offline_wake_sent = None;
                        offline_wake_attempts = 0;
                        offline_wake_last = None;
                        offline_state_write_error_logged = false;
                    } else if !offline_state_write_error_logged {
                        activity(dir, account, "erro", "Conta offline", "Não foi possível criar um identificador offline.");
                        offline_state_write_error_logged = true;
                    }
                }
            }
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
        drop(seat_job_guard);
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
        .open(native_host_lock(&dir, account))
        .map_err(|e| e.to_string())?;
    lock.try_lock()
        .map_err(|_| "A extensão desta conta já está conectada.")?;
    let previous_status = load_status(&dir, account);
    if parked_summary_character(&dir, account).is_none() {
        chrome_dashboard::invalidate_summary_identity(&dir, account)
            .map_err(|error| format!("Não foi possível invalidar a leitura do Resumo: {error}"))?;
    }
    atomic_write(&status_file(&dir, account), &Status::default())
        .map_err(|e| e.to_string())?;
    let live_document = live_document_path(&dir, account);
    atomic_write(&live_document, &Option::<LiveDocumentAuthority>::None)
        .map_err(|e| e.to_string())?;
    let live_document_writer = live_document_lock(&dir, account).map_err(|e| e.to_string())?;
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
        let mut observed_identity = false;
        #[cfg(feature = "dev-logs")]
        let mut session = chrome_activity::CharacterSession::new(&reader_dir, account);
        #[cfg(all(feature = "dev-logs", feature = "toolbar"))]
        let photo_job = {
            let identity = Arc::clone(&reader_identity);
            let photo_dir = reader_dir.clone();
            crate::chrome_window_capture::photo_worker(&reader_dir, account, move |revision, document| {
                capture_game_surface(&photo_dir, account, || {
                    let live = identity.lock().map_err(|_| "identity_unavailable")?;
                    live.require_revision(revision).map_err(|_| "account_changed")?;
                    if live.profile.as_ref().and_then(|profile| profile.token.as_deref()) != Some(document) {
                        return Err("document_changed");
                    }
                    Ok(())
                })
            })
        };

        let mut input = io::stdin().lock();
        while let Ok(frame) = read_frame(&mut input) {
            #[cfg(feature = "dev-logs")]
            if frame["type"] == crate::chrome_window_capture::MESSAGE {
                #[cfg(feature = "toolbar")]
                let response = {
                    let revision = reader_identity.lock().ok().map(|live| live.revision).unwrap_or_default();
                    crate::chrome_window_capture::reply(&reader_dir, account, &frame, |ticket| {
                        photo_job.try_send((ticket, revision)).is_ok()
                    })
                };
                #[cfg(not(feature = "toolbar"))]
                let response = crate::chrome_window_capture::reply(&reader_dir, account, &frame, |_| false);
                if let Some(response) = response && write_frame(&mut io::stdout(), &response).is_err() {
                    break;
                }
                continue;
            }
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
            if frame["type"] == OFFLINE_TYPE {
                if let Some(event) = chrome_restock_offline::parse_event(&frame, account)
                    && let Ok(mut current) = reader_identity.lock()
                {
                    current.receive_offline(event);
                }
                continue;
            }
            if frame["type"] == IDENTITY_TYPE {
                if let Some(update) = AccountIdentity::from_frame(frame)
                    && let Ok(mut current) = reader_identity.lock()
                {
                    let previous_identity = current
                        .profile
                        .as_ref()
                        .map(|profile| (profile.character.clone(), profile.token.clone()))
                        .or_else(|| {
                            (!observed_identity && previous_status.connected).then(|| {
                                (
                                    previous_status.character.clone(),
                                    previous_status.document_token.clone(),
                                )
                            })
                        });
                    let next_identity = (update.character.clone(), update.token.clone());
                    let parked_character = parked_summary_character(&reader_dir, account);
                    let retained_character = previous_identity
                        .as_ref()
                        .and_then(|(character, _)| character.as_deref());
                    let leaving_for_parked_page = retaining_summary_on_departure(
                        parked_character.as_deref(), retained_character, update.character.as_deref(),
                    );
                    let reconnecting_from_park = !observed_identity
                        && update.character.is_some()
                        && parked_character.is_some();
                    if !leaving_for_parked_page
                        && (previous_identity.as_ref().is_some_and(|previous| previous != &next_identity)
                            || reconnecting_from_park)
                        && let Err(error) = chrome_dashboard::invalidate_summary_identity(
                            &reader_dir,
                            account,
                        )
                    {
                        eprintln!("Falha ao invalidar a leitura do Resumo após mudança de identidade: {error}");
                        break;
                    }
                    observed_identity = true;
                    if let Err(error) = live_document_writer.lock() {
                        let _ = invalidate_live_document(&live_document);
                        eprintln!("Autoridade de Lives indisponível: {error}");
                        break;
                    }
                    #[cfg(feature = "dev-logs")]
                    let character = update.character.clone();
                    let previous = current.live_document_authority();
                    current.update(update);
                    let authority = current.live_document_authority();
                    if authority != previous
                        && let Err(error) = atomic_write(&live_document, &authority)
                    {
                        let _ = invalidate_live_document(&live_document);
                        let _ = live_document_writer.unlock();
                        eprintln!("Autoridade de Lives indisponível: {error}");
                        break;
                    }
                    let _ = live_document_writer.unlock();
                    drop(current);
                    #[cfg(feature = "dev-logs")]
                    session.observe(&reader_dir, account, character.as_deref(), false);
                }
                continue;
            }
            if frame["type"] == SUMMARY_TYPE || frame["type"] == PARTNERS_TYPE {
                // The native reader serializes identity changes and observations for this slot.
                if !reader_identity.lock().is_ok_and(|current| current.owns_observation(&frame)) {
                    continue;
                }
                if frame["type"] == PARTNERS_TYPE {
                    let now = UNIX_EPOCH.elapsed().unwrap_or_default().as_millis() as u64;
                    if let Some(names) = PartnerNames::observe(account, &frame, now) {
                        let file = PartnerNames::path(&reader_dir, account);
                        let previous: Option<PartnerNames> = read(&file);
                        if previous.is_none_or(|p| p.account != account || p.at < names.at)
                            && atomic_write(&file, &names).is_err()
                        {
                            activity(&reader_dir, account, "erro", "Lives", "Falha ao guardar canais parceiros.");
                        }
                    }
                    continue;
                }
                let (Some(character), Some(document_token)) =
                    (frame["character"].as_str(), frame["token"].as_str())
                else {
                    continue;
                };
                match serde_json::from_value::<Telemetry>(frame["summary"].clone()) {
                    Ok(data) if data.valid() => {
                        if chrome_dashboard::telemetry_from_observation(
                            &reader_dir,
                            account,
                            data,
                            character,
                            document_token,
                        )
                        .is_err()
                        {
                            activity(
                                &reader_dir,
                                account,
                                "erro",
                                "Resumo",
                                "Falha ao guardar a leitura do jogo.",
                            );
                        }
                    }
                    _ => {
                        if (frame["summary"].get("species_history").is_some()
                            || frame["summary"].get("pc_counts").is_some())
                            && chrome_dashboard::invalidate_summary_counts(&reader_dir, account)
                                .is_err()
                        {
                            activity(
                                &reader_dir,
                                account,
                                "erro",
                                "Resumo",
                                "Falha ao invalidar contadores fora do formato esperado.",
                            );
                        }
                        activity(
                            &reader_dir,
                            account,
                            "aviso",
                            "Resumo",
                            "Leitura do jogo fora do formato esperado.",
                        );
                    }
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
            if live_document_writer.lock().is_ok() {
                let _ = invalidate_live_document(&live_document);
                let _ = live_document_writer.unlock();
            }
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
            #[cfg(feature = "dev-logs")]
            failure_evidence: None,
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
#[path = "chrome_summary_automation_fixture.rs"]
mod summary_automation;

#[cfg(test)]
mod tests {
    fn request_live_discovery(dir: &std::path::Path, account: u8) -> Result<super::LiveDiscoveryTicket, super::LiveDiscoveryRequestError> {
        super::request_live_discovery(dir, account, &super::load_status(dir, account))
    }

    #[test]
    fn collection_yields_overlay_before_locating_a_button() {
        struct Probe(fs::File);
        impl Write for Probe {
            fn write(&mut self, frame: &[u8]) -> io::Result<usize> {
                let request: Value = serde_json::from_slice(&frame[4..]).unwrap();
                match request["request"]["step"].as_str().unwrap() {
                    "open" => {
                        self.0.try_lock_shared().unwrap();
                        self.0.unlock().unwrap();
                    }
                    "point" => assert!(matches!(self.0.try_lock_shared(), Err(TryLockError::WouldBlock))),
                    step => panic!("unexpected probe {step}"),
                }
                Ok(frame.len())
            }

            fn flush(&mut self) -> io::Result<()> { Ok(()) }
        }
        let dir = env::temp_dir().join(format!("pokehub-summary-pointer-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut link = LiveIdentity::default();
        link.update(AccountIdentity {
            character: Some("Fixture".into()), href: Some(GAME.into()),
            token: Some("first".into()), email: None, avatar: None, level: None, lives: Default::default(),
        });
        let revision = link.revision;
        let identity = Mutex::new(link);
        let (send, replies) = std::sync::mpsc::channel();
        let mut bridge = Bridge {
            identity: &identity, revision, character: "Fixture".into(),
            output: Probe(chrome_dashboard::overlay_access(&dir).unwrap()), replies, sequence: 0,
            #[cfg(feature = "dev-logs")]
            failure: None,
            #[cfg(feature = "dev-logs")]
            last_stage: None,
            #[cfg(feature = "dev-logs")]
            failure_evidence: None,
        };
        for (id, value) in [(1, json!({"locate":true})), (2, json!({"done":true}))] {
            send.send(Reply { id, ok: Some(value), error: None }).unwrap();
        }
        inspect_effects(&dir, 1, &Status::default(), &mut bridge).unwrap();
        assert_eq!(bridge.sequence, 2);
        bridge.output.0.try_lock_shared().unwrap();
        drop(bridge);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mechanics_relocates_after_a_delayed_background_click() {
        let mut link = LiveIdentity::default();
        link.update(AccountIdentity {
            character: Some("Fixture".into()), href: Some(GAME.into()),
            token: Some("first".into()), email: None, avatar: None, level: None, lives: Default::default(),
        });
        let revision = link.revision;
        let identity = Mutex::new(link);
        let (send, replies) = std::sync::mpsc::channel();
        let mut bridge = Bridge {
            identity: &identity, revision, character: "Fixture".into(),
            output: Vec::new(), replies, sequence: 0,
            #[cfg(feature = "dev-logs")]
            failure: None,
            #[cfg(feature = "dev-logs")]
            last_stage: None,
            #[cfg(feature = "dev-logs")]
            failure_evidence: None,
        };
        let sender = thread::spawn(move || {
            thread::sleep(Duration::from_millis(600));
            for (id, value) in [(1, json!({"locate":true})), (2, json!({"pointer":{"x":4}}))] {
                send.send(Reply { id, ok: Some(value), error: None }).unwrap();
            }
        });
        let (started, reply) = locate_effects_control(&mut bridge, &Status::default(), "boosts").unwrap();
        sender.join().unwrap();
        assert_eq!(bridge.sequence, 2);
        assert_eq!(reply["pointer"]["x"], 4);
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn mechanics_waits_for_a_quiet_interval() {
        let mut control = Control::default();
        assert!(effects_idle(control, 100));
        control.paused = true;
        assert!(!effects_idle(control, 100));
        control.paused = false;
        control.return_pending = true;
        assert!(!effects_idle(control, 100));
        control.return_pending = false;
        control.enabled = true;
        control.purchase_due = Some(102);
        assert!(!effects_idle(control, 100));
        assert!(effects_idle(control, 99));
    }

    #[test]
    fn background_observations_match_the_active_character_and_document_before_writing() {
        let mut link = LiveIdentity::default();
        let mut msg = json!({"type":PARTNERS_TYPE,"character":"A","href":GAME,
            "token":"first","at":10_000,"channels":["alpha","beta"]});
        assert!(!link.owns_observation(&msg));
        link.update(AccountIdentity {character: Some("A".into()), href: Some(GAME.into()),
            token: Some("first".into()), email: None, avatar: None, level: None, lives: Default::default()});
        assert!(link.owns_observation(&msg));
        let names = PartnerNames::observe(1, &msg, 10_001).unwrap();
        assert_eq!(names.urls, ["https://www.twitch.tv/alpha", "https://www.twitch.tv/beta"]);
        assert!(PartnerNames::observe(1, &msg, 190_000).is_none());
        assert!(PartnerNames::observe(1, &msg, 9_999).is_none());
        for bad in [json!(["bad/slug"]), json!(["ok","ok"]), json!([]), json!(["bad?"])] {
            msg["channels"] = bad;
            assert!(PartnerNames::observe(1, &msg, 10_001).is_none());
        }
        msg["type"] = json!(SUMMARY_TYPE);
        assert!(link.owns_observation(&msg));
        msg["token"] = json!("second");
        assert!(!link.owns_observation(&msg));
        msg["token"] = json!("first");
        msg["character"] = json!("B");
        assert!(!link.owns_observation(&msg));
    }

    #[test]
    fn live_catalog_timestamp_contract_fails_closed_for_legacy_and_invalid_results() {
        use super::*;
        let both = LiveCatalogTimes { twitch: Some(8_000), kick: Some(9_000), ..Default::default() };
        assert!(valid_live_catalog_times(Some(&both), &[], 10_000, 10_000));
        assert!(both.valid_feed("legacy", 10_000));
        let mut mixed = LiveCatalogTimes { feed: Some(8_000), ..both.clone() };
        assert!(mixed.valid_feed("feedv1-current", 187_999));
        assert!(!mixed.valid_feed("legacy", 10_000));
        assert!(!mixed.valid_feed("feedv1-current", 188_000));
        assert!(!mixed.valid_feed("feedv1-current", 7_999));
        mixed.feed = Some(9_000);
        assert!(!mixed.valid_feed("feedv1-current", 10_000));
        mixed.twitch = None;
        assert!(!mixed.valid_feed("feedv1-current", 10_000));
        assert!(!valid_live_catalog_times(None, &[], 10_000, 10_000), "legacy extension has no evidence timestamps");
        assert!(!valid_live_catalog_times(Some(&both), &[LiveDiscoveryPlatform::Kick], 10_000, 10_000));
        assert!(!valid_live_catalog_times(Some(&LiveCatalogTimes { twitch: Some(10_001), kick: None, ..Default::default() }), &[LiveDiscoveryPlatform::Kick], 10_000, 10_000));
        assert!(!valid_live_catalog_times(Some(&LiveCatalogTimes { twitch: Some(0), kick: None, ..Default::default() }), &[LiveDiscoveryPlatform::Kick], 10_000, 10_000));
        assert!(valid_live_catalog_times(Some(&LiveCatalogTimes { twitch: Some(8_000), kick: None, ..Default::default() }), &[LiveDiscoveryPlatform::Kick], 10_000, 10_000));
    }
    use super::*;

    #[test]
    fn cursor_restore_ignores_hidden_host_and_uses_local_position() {
        let origin = [12, 51];
        let size = [2376, 1287];
        let pointer = [748, 345];
        assert_eq!(cursor_restore_position(1, 3, origin, size, pointer), None);
        assert_eq!(cursor_restore_position(3, 3, origin, size, pointer), Some((736, 294)));
        assert_eq!(cursor_restore_position(3, 3, origin, size, [2388, 1338]), None);
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn market_bridge_logs_fixed_open_phases_and_keeps_first_failure_during_return() {
        let dir = env::temp_dir().join(format!("pokehub-open-phase-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let identity = Mutex::new(LiveIdentity {
            profile: Some(AccountIdentity {
                character: Some("Fixture".into()),
                email: None,
                avatar: None,
                level: None,
                lives: LiveHudSignal::default(),
                href: None,
                token: None,
            }),
            ..Default::default()
        });
        for (phase, stage) in [
            ("locate", "Localizar Poké Mart"),
            (
                "locate_after_panel_close",
                "Localizar Poké Mart após fechar painel",
            ),
            ("wait", "Aguardar abertura do Poké Mart"),
        ] {
            let run = chrome_activity::AutomationRun::new(None);
            let run_id = run.id().to_owned();
            let (send, replies) = std::sync::mpsc::channel();
            send.send(Reply {
                id: 1,
                ok: None,
                error: Some("conteúdo privado simulado".into()),
            })
            .unwrap();
            send.send(Reply {
                id: 2,
                ok: Some(json!({"restored": true})),
                error: None,
            })
            .unwrap();
            let mut bridge = Bridge {
                identity: &identity,
                revision: 0,
                character: "Fixture".into(),
                output: Vec::new(),
                replies,
                sequence: 0,
                failure: None,
                last_stage: None,
                failure_evidence: Some(FailureEvidence {
                    dir: dir.clone(),
                    account: 1,
                    run,
                    operation_visible: false,
                    attempted: false,
                }),
            };
            assert!(
                bridge
                    .send(json!({"action":"open", "desktop":phase, "items":[]}))
                    .is_err()
            );
            assert_eq!(
                bridge.failure,
                Some((stage, "Falha da ponte sem motivo reconhecido"))
            );
            assert!(
                bridge
                    .send(json!({"action":"leave", "desktop":"verify"}))
                    .is_ok()
            );
            assert_eq!(bridge.last_stage, Some(stage));
            assert_eq!(
                bridge.failure,
                Some((stage, "Falha da ponte sem motivo reconhecido"))
            );
            let mut frames = bridge.output.as_slice();
            assert_eq!(
                read_frame(&mut frames).unwrap()["request"]["desktop"],
                phase
            );
            assert_eq!(
                read_frame(&mut frames).unwrap()["request"]["action"],
                "leave"
            );
            assert!(frames.is_empty());
            let events = chrome_activity::recent(&dir).unwrap();
            let event = events
                .iter()
                .find(|event| event.run_id.as_deref() == Some(&run_id))
                .unwrap();
            assert_eq!(event.event, "automacao.evidencia");
            assert!(event.message.contains(stage));
            assert!(!event.message.contains("conteúdo privado simulado"));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn failure_capture_policy_accepts_mocked_buy_and_sale_failures() {
        let error = "O painel não respondeu. Confira o resultado no jogo antes de repetir.";
        assert!(failure_capture_allowed(
            &json!({"action":"buy", "desktop":"confirm"}),
            error
        ));
        assert!(failure_capture_allowed(
            &json!({"action":"sale", "phase":"loot_result"}),
            error
        ));
        assert!(!failure_capture_allowed(
            &json!({"action":"sale", "phase":"pc_collection"}),
            error
        ));
        assert!(!failure_capture_allowed(
            &json!({"action":"buy", "desktop":"confirm"}),
            "Saldo insuficiente para completar a compra"
        ));
        assert!(!failure_capture_allowed(
            &json!({"action":"sale", "phase":"loot_result"}),
            MARKET_UNAVAILABLE
        ));
        assert!(failure_capture_allowed(
            &json!({"action":"sale", "phase":"loot_result"}),
            NOTICE_COVERED
        ));
        assert!(!game_panel_block("A página do jogo mudou durante o pedido."));
        assert!(!game_panel_block("O Resumo ou o Log está cobrindo os controles do jogo."));
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn evidence_attempt_deduplicates_but_expected_states_do_not_consume_it() {
        let mut evidence = FailureEvidence {
            dir: PathBuf::new(),
            account: 1,
            run: chrome_activity::AutomationRun::new(Some("Fixture")),
            operation_visible: true,
            attempted: false,
        };
        assert!(!evidence.take_attempt(Some("Saldo insuficiente para completar a compra")));
        assert!(!evidence.attempted);
        assert!(!evidence.take_attempt(Some(MARKET_UNAVAILABLE)));
        assert!(!evidence.take_attempt(Some(GAME_LOAD_STALLED)));
        assert!(!evidence.take_attempt(Some(GAME_LOAD_NOTICE)));
        assert!(!evidence.attempted);
        assert!(evidence.take_attempt(Some("falha simulada")));
        assert!(!evidence.take_attempt(Some("falha simulada")));
    }

    #[cfg(feature = "dev-logs")]
    fn capture_fixture_window(
        id: u32,
        pid: u32,
        x: i32,
        visible: bool,
        surface: Option<&str>,
        app_id: &str,
    ) -> Value {
        json!({
            "id":id,
            "focused":false,
            "pid":pid,
            "app_id":app_id,
            "visible":visible,
            "foreign_toplevel_identifier":surface,
            "rect":{"x":x,"y":0,"width":320,"height":480},
            "nodes":[],
            "floating_nodes":[]
        })
    }

    #[cfg(feature = "dev-logs")]
    fn capture_fixture_tree(windows: Vec<Value>) -> Node {
        serde_json::from_value(json!({
            "id":0,
            "focused":false,
            "pid":null,
            "app_id":null,
            "visible":true,
            "foreign_toplevel_identifier":null,
            "rect":{"x":0,"y":0,"width":640,"height":480},
            "nodes":[],
            "floating_nodes":windows
        }))
        .unwrap()
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn capture_target_uses_the_account_pid_and_rejects_hidden_or_overlapped_windows() {
        let tree = capture_fixture_tree(vec![
            capture_fixture_window(
                11,
                101,
                0,
                true,
                Some("11111111111111111111111111111111"),
                APP_ID,
            ),
            capture_fixture_window(
                12,
                202,
                320,
                true,
                Some("22222222222222222222222222222222"),
                APP_ID,
            ),
        ]);
        assert_eq!(capture_target(&tree, 202).unwrap().id, 12);
        assert!(capture_target(&tree, 999).is_err());

        let hidden = capture_fixture_tree(vec![capture_fixture_window(
            13,
            303,
            0,
            false,
            Some("33333333333333333333333333333333"),
            APP_ID,
        )]);
        assert!(capture_target(&hidden, 303).is_err());

        let overlap = capture_fixture_tree(vec![
            capture_fixture_window(
                14,
                404,
                0,
                true,
                Some("44444444444444444444444444444444"),
                APP_ID,
            ),
            capture_fixture_window(
                15,
                505,
                160,
                true,
                Some("55555555555555555555555555555555"),
                APP_ID,
            ),
        ]);
        assert!(capture_target(&overlap, 404).is_err());
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn pointer_refuses_an_unconfirmed_or_overlapped_game_quadrant() {
        let surface = Some("11111111111111111111111111111111");
        let target = capture_fixture_window(11, 101, 0, true, surface, APP_ID);
        let adjacent = capture_fixture_window(12, 202, 320, true, surface, APP_ID);
        let allowed = capture_fixture_tree(vec![target.clone(), adjacent]);
        assert_eq!(pointer_target(&allowed, 101).unwrap().id, 11);
        let overlap = capture_fixture_window(12, 202, 160, true, surface, APP_ID);
        let bad = capture_fixture_tree(vec![target.clone(), overlap.clone()]);
        assert!(pointer_target(&bad, 101).is_err());
        assert!(capture_target(&bad, 101).is_err());
        let mut unknown_overlap = overlap;
        unknown_overlap["visible"] = Value::Null;
        let bad = capture_fixture_tree(vec![target.clone(), unknown_overlap]);
        assert!(pointer_target(&bad, 101).is_err());
        assert!(capture_target(&bad, 101).is_err());

        let mut disputed = target.clone();
        disputed["visible"] = Value::Null;
        assert!(pointer_target(&capture_fixture_tree(vec![disputed]), 101).is_err());
        let mut invalid = target.clone();
        invalid["rect"]["height"] = json!(0);
        assert!(pointer_target(&capture_fixture_tree(vec![invalid]), 101).is_err());

        let unrelated = capture_fixture_window(13, 303, 400, false, surface, "other-app");
        assert!(pointer_target(&capture_fixture_tree(vec![target.clone(), unrelated]), 101).is_err());
        let duplicate = capture_fixture_window(14, 101, 320, false, surface, APP_ID);
        assert!(pointer_target(&capture_fixture_tree(vec![target, duplicate]), 101).is_err());
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn capture_target_rejects_unsupported_surface_ids_and_non_game_windows() {
        let unsupported = capture_fixture_tree(vec![capture_fixture_window(
            21,
            606,
            0,
            true,
            Some("id;touch-/tmp/should-not-exist"),
            APP_ID,
        )]);
        assert!(capture_target(&unsupported, 606).is_err());
        let foreign = capture_fixture_tree(vec![capture_fixture_window(
            22,
            707,
            0,
            true,
            Some("66666666666666666666666666666666"),
            "other-app",
        )]);
        assert!(capture_target(&foreign, 707).is_err());
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn png_dimensions_and_private_retention_are_bounded() {
        let mut png = vec![0; 24];
        png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&320_u32.to_be_bytes());
        png[20..24].copy_from_slice(&480_u32.to_be_bytes());
        assert_eq!(png_dimensions(&png), Some((320, 480)));
        assert_eq!(png_dimensions(b"not a PNG"), None);
        assert!(matches_capture_size(
            &png,
            crate::Rect {
                width: 314,
                height: 476,
                ..Default::default()
            },
        ));
        assert!(!matches_capture_size(
            &png,
            crate::Rect {
                width: 640,
                height: 480,
                ..Default::default()
            },
        ));

        let temp = env::temp_dir().join(format!(
            "pokehub-feat024-retention-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&temp).unwrap();
        for index in 0..15 {
            fs::write(temp.join(format!("{index}.png")), b"fixture").unwrap();
        }
        trim_failure_pngs(&temp, MAX_FAILURE_PNGS).unwrap();
        assert_eq!(fs::read_dir(&temp).unwrap().count(), MAX_FAILURE_PNGS);
        fs::remove_dir_all(temp).unwrap();
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    #[ignore = "requires an isolated synthetic Wayland compositor"]
    fn isolated_wayland_fixture_saves_private_png_and_fails_closed_for_wrong_pid() {
        use std::os::unix::fs::symlink;

        let root = PathBuf::from(env::var_os("POKEHUB_FEAT024_CAPTURE_FIXTURE").unwrap());
        let read_path = |name: &str| PathBuf::from(env::var_os(name).unwrap());
        let value = |name: &str| env::var(name).unwrap();
        let dir = root.join("automacao");
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let profile = root.join("chrome-app/conta-1");
        fs::create_dir_all(&profile).unwrap();
        fs::set_permissions(root.join("chrome-app"), fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(&profile, fs::Permissions::from_mode(0o700)).unwrap();
        let singleton = profile.join("SingletonLock");
        let _ = fs::remove_file(&singleton);
        symlink(
            format!("fixture-{}", value("POKEHUB_FEAT024_CAPTURE_PID")),
            &singleton,
        )
        .unwrap();
        let runtime = Runtime {
            sway: read_path("POKEHUB_FEAT024_CAPTURE_SWAY"),
            swaymsg: read_path("POKEHUB_FEAT024_CAPTURE_SWAYMSG"),
            libs: env::var_os("POKEHUB_FEAT024_CAPTURE_LIBS").map(PathBuf::from),
        };
        let socket = read_path("POKEHUB_FEAT024_CAPTURE_SOCKET");
        let sway_pid = value("POKEHUB_FEAT024_CAPTURE_SWAY_PID").parse().unwrap();
        register_desktop(&dir, &runtime, &socket, sway_pid).unwrap();
        let desktop_meta = fs::metadata(dir.join("desktop.json")).unwrap();
        assert_eq!(desktop_meta.uid(), fs::metadata(&dir).unwrap().uid());
        assert_eq!(desktop_meta.permissions().mode() & 0o022, 0);
        let identity = Mutex::new(LiveIdentity {
            profile: Some(AccountIdentity {
                character: Some("Fixture".into()),
                email: None,
                avatar: None,
                level: None,
                lives: LiveHudSignal::default(),
                href: None,
                token: None,
            }),
            ..Default::default()
        });
        let path = capture_failure_png(&dir, 1, "f024-1", &identity, 0).unwrap();
        let image = dir.join("atividade").join(path);
        assert_eq!(
            fs::metadata(&image).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(image.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        let png = fs::read(&image).unwrap();
        assert_eq!(png_dimensions(&png), Some((320, 480)));
        if let Some(evidence_dir) = env::var_os("POKEHUB_COORD_EVIDENCE_DIR") {
            fs::copy(
                &image,
                PathBuf::from(evidence_dir).join("janela-conta-2.png"),
            )
            .unwrap();
        }

        let capture_dir = dir.join("atividade/falhas");
        for (request, stage) in [
            (
                json!({"action":"buy","desktop":"confirm"}),
                "Confirmar compra",
            ),
            (
                json!({"action":"sale","phase":"loot_result"}),
                "Conferir recibo da venda",
            ),
        ] {
            let run = chrome_activity::AutomationRun::new(Some("Fixture"));
            let run_id = run.id().to_owned();
            let before = fs::read_dir(&capture_dir).unwrap().count();
            let (send, replies) = std::sync::mpsc::channel();
            let mut bridge = Bridge {
                identity: &identity,
                revision: 0,
                character: "Fixture".into(),
                output: Vec::new(),
                replies,
                sequence: 0,
                failure: None,
                last_stage: None,
                failure_evidence: Some(FailureEvidence {
                    dir: dir.clone(),
                    account: 1,
                    run,
                    operation_visible: false,
                    attempted: false,
                }),
            };
            for (id, ok, error) in [
                (
                    1,
                    Some(
                        json!({"pointer":{"x":20,"y":20},"resume":"hunt","return_to":{"name":"hunt"}}),
                    ),
                    None,
                ),
                (2, None, Some("Falha sintética antes do retorno".to_owned())),
                (3, None, Some("Falha ao sair da loja".to_owned())),
                (4, Some(json!({"returned":true})), None),
            ] {
                send.send(Reply { id, ok, error }).unwrap();
            }
            bridge
                .send(json!({"action":"open","desktop":"locate"}))
                .unwrap();
            assert_eq!(
                bridge.send(request).unwrap_err(),
                "Falha sintética antes do retorno"
            );
            assert!(capture_dir.join(format!("{run_id}.png")).is_file());
            assert!(
                bridge
                    .send(json!({"action":"leave","desktop":"locate"}))
                    .is_err()
            );
            assert_eq!(
                bridge
                    .send(json!({"action":"leave","desktop":"verify"}))
                    .unwrap()["returned"],
                true
            );
            assert_eq!(fs::read_dir(&capture_dir).unwrap().count(), before + 1);
            let events = chrome_activity::recent(&dir).unwrap();
            let reports: Vec<_> = events
                .iter()
                .filter(|event| {
                    event.event == "automacao.evidencia" && event.run_id.as_deref() == Some(&run_id)
                })
                .collect();
            assert_eq!(reports.len(), 1);
            assert_eq!(reports[0].account, Some(1));
            assert!(reports[0].message.contains(stage));
            assert!(reports[0].message.contains(&format!("{run_id}.png")));
            assert!(!reports[0].message.contains("Falha sintética"));
        }

        for (error, expected_png) in [
            (SCREEN_PANEL, true),
            (NOTICE_COVERED, true),
            ("A página do jogo mudou durante o pedido.", false),
        ] {
            let run = chrome_activity::AutomationRun::new(Some("Fixture"));
            let run_id = run.id().to_owned();
            let (send, replies) = std::sync::mpsc::channel();
            send.send(Reply {
                id: 1,
                ok: None,
                error: Some(error.to_owned()),
            })
            .unwrap();
            let mut bridge = Bridge {
                identity: &identity,
                revision: 0,
                character: "Fixture".into(),
                output: Vec::new(),
                replies,
                sequence: 0,
                failure: None,
                last_stage: None,
                failure_evidence: Some(FailureEvidence {
                    dir: dir.clone(),
                    account: 1,
                    run,
                    operation_visible: false,
                    attempted: false,
                }),
            };
            assert_eq!(
                bridge
                    .send(json!({"action":"open","desktop":"locate"}))
                    .unwrap_err(),
                error
            );
            let image = capture_dir.join(format!("{run_id}.png"));
            assert_eq!(image.is_file(), expected_png, "{error}");
            let events = chrome_activity::recent(&dir).unwrap();
            assert_eq!(
                events.iter().filter(|event| {
                    event.event == "automacao.evidencia"
                        && event.run_id.as_deref() == Some(&run_id)
                        && event.message.contains("Localizar Poké Mart")
                        && event.message.contains(&format!("{run_id}.png")) == expected_png
                }).count(),
                1
            );
        }

        let overlay = chrome_dashboard::overlay_access(&dir).unwrap();
        overlay.try_lock_shared().unwrap();
        assert!(capture_failure_png(&dir, 1, "f024-3", &identity, 0).is_err());
        assert!(!image.with_file_name("f024-3.png").exists());
        overlay.unlock().unwrap();

        fs::remove_file(&singleton).unwrap();
        symlink(format!("fixture-{sway_pid}"), &singleton).unwrap();
        assert!(capture_failure_png(&dir, 1, "f024-2", &identity, 0).is_err());
        assert!(!image.with_file_name("f024-2.png").exists());
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn sale_pc_filter_failures_use_fixed_stage_and_log_categories() {
        let cases = [
            (
                "PH-SALE-PC-FILTER-COUNT",
                "Contagem dos filtros do PC inválida",
            ),
            (
                "PH-SALE-PC-FILTER-PANEL-OPEN",
                "Painel de filtros do PC não abriu",
            ),
            (
                "PH-SALE-PC-FILTER-PANEL-CLOSE",
                "Painel de filtros do PC não fechou",
            ),
            (
                "PH-SALE-PC-FILTER-CLEAR",
                "Limpeza dos filtros do PC não foi confirmada",
            ),
            (
                "PH-SALE-PC-FILTER-CONTROL",
                "Controle de filtro do PC indisponível",
            ),
            (
                "PH-SALE-PC-FILTER-OPTION",
                "Opção de filtro do PC indisponível",
            ),
            ("PH-SALE-PC-FILTER-TIER", "Filtro de tier não confirmado"),
            ("PH-SALE-PC-FILTER-IV", "Filtro de IV não confirmado"),
            ("PH-SALE-PC-FILTER-SHINY", "Filtro de brilho não confirmado"),
            (
                "PH-SALE-PC-FILTER-FAVORITE",
                "Filtro de favorito não confirmado",
            ),
            (
                "PH-SALE-PC-PAGINATION",
                "Paginação do PC não foi confirmada",
            ),
            ("PH-SALE-PC-ROSTER", "Leitura da caixa do PC inconsistente"),
            (
                "PH-SALE-PC-ROSTER-SIZE",
                "Lote local de Pokémon excedeu o limite",
            ),
        ];
        for (code, reason) in cases {
            let message = format!("O PC não confirmou os filtros de proteção. [{code}]");
            assert_eq!(automation_failure(&message), Some(reason));
            assert!(!reason.contains(code));
        }
        let unknown = automation_failure(
            "O PC não confirmou os filtros de proteção. [PH-SALE-PC-FILTER-IV] Pikachu",
        )
        .unwrap();
        assert_eq!(unknown, "O PC não confirmou os filtros de proteção.");
        assert!(!unknown.contains("Pikachu"));
        assert_eq!(
            automation_stage(&json!({"action":"sale", "phase":"pc_step"})),
            Some("Aplicar filtros do PC")
        );
        assert_eq!(
            automation_stage(&json!({"action":"sale", "phase":"pc_collection"})),
            Some("Conferir totais do PC")
        );
        let notice = FailureNotice::for_job(Job::Sale, Routine::Sale, None);
        assert_eq!(notice.title(), "Venda não concluída");
        assert!(matches!(notice.diagnostic(false), Some(Diagnostic::Sale)));
        let review = FailureNotice::for_job(Job::Sale, Routine::Sale, Some(Review::Sale));
        assert_eq!(review.title(), "Venda sem confirmação");
        assert!(matches!(review.diagnostic(false), Some(Diagnostic::SaleReceipt)));
    }

    #[test]
    fn only_validated_receipts_survive_a_failed_return() {
        for quantity in [0, 1] {
            let mut records = Vec::new();
            let purchase = run_cycle(
                Preferences { ball_target: 1, ..Preferences::default() },
                true,
                |request| match request["action"].as_str() {
                    Some("open") => Ok(json!({"opened":true,"balance":5,"stock":{
                        "Poké Ball":{"stock":0,"price":5,"available":true}
                    }})),
                    Some("buy") => Ok(json!({"stock":quantity,"quantity":quantity})),
                    Some("leave") => Err("return failed".into()),
                    _ => panic!("unexpected request: {request}"),
                },
                || true,
                |entry| records.push(entry),
            );
            assert_eq!(records.len(), quantity);
            let sale = run_sales(
                Sales { loot: true, ..Sales::default() },
                false,
                &Cell::new(false),
                |request| match request["phase"].as_str() {
                    None if request["action"] == "open" => Ok(json!({"opened":true})),
                    Some("sell_tab" | "loot_tab" | "loot_confirm") => Ok(json!({})),
                    Some("loot_prepare") => Ok(json!({"count":1})),
                    Some("loot_result") => Ok(json!({"quantity":quantity,"message":"fixture"})),
                    None if request["action"] == "leave" => Err("return failed".into()),
                    _ => panic!("unexpected request: {request}"),
                },
            );
            for (result, title) in [(purchase, "Compra concluída"), (sale, "Venda concluída")] {
                if quantity == 0 {
                    assert!(result.unwrap_err().contains("Falha ao voltar ao jogo"));
                } else {
                    let outcome = result.unwrap();
                    assert_eq!(outcome.return_error.as_deref(), Some("return failed"));
                    assert_eq!(outcome.toast.unwrap().title, title);
                }
            }
        }
        let error = after_market(Err("missing receipt".into()), Err("return failed".into()))
            .unwrap_err();
        assert!(error.contains("missing receipt") && error.contains("return failed"));
    }

    #[test]
    fn recorded_trade_keeps_auto_and_only_blocks_until_verified_return() {
        for job in [Job::Refill, Job::Sale] {
            let routine = job.auto_routine().unwrap();
            let mut control = Control::default();
            control.sales.loot = routine == Routine::Sale;
            control.sales_enabled = Some(false);
            control.prefs.ball_target = 1;
            control.set_auto(routine, true, 100).unwrap();
            assert_eq!(control.scheduled(100), Some(job));
            let started = control;
            control.return_pending = true;
            control.return_activity = Some(ActivityKind::Hunt);
            control.paused = true;
            control.review = Some(routine.into());
            let trade = || OperationResult {
                completed_sale: false,
                message: "fixture".into(),
                toast: Some(ToastDraft {
                    title: "fixture".into(), variant: ToastVariant::Success, detail: None,
                }),
                return_error: Some("private cause".into()),
            };
            let mut receipt = None;
            assert!(trade().finish_trade(false, &mut receipt).is_err());
            assert!(receipt.is_none());
            let answer = trade().finish_trade(true, &mut receipt);
            let failed = Some(routine).filter(|_| answer.is_err());
            assert_eq!(failed, None, "no failed transaction to report");
            control.finished(started, 110, job, failed, false, false);
            assert_eq!(control.prefs, started.prefs);
            assert_eq!(control.sales, started.sales);
            assert!(!control.paused && control.review.is_none());
            let due = match routine {
                Routine::Purchase => 110 + started.prefs.interval().as_secs(),
                Routine::Sale => 110 + started.sales_interval().as_secs(),
            };
            assert_eq!(control.next(), Some(due));
            assert_eq!(control.scheduled(due), None);
            let mut status = Status::default();
            status.show_return_notice(routine, &receipt.unwrap(), control.return_activity);
            assert_eq!(json!(status)["return_notice"], json!({
                "routine":routine, "variant":"success", "activity":"hunt"
            }));
            assert!(status.failure_notice.is_none() && !status.message.contains("private cause"));
            status.clear_verified_return(control, false);
            assert!(status.failed && status.return_notice.is_some());
            control.confirm_return();
            assert_eq!(control.scheduled(due), Some(job));
            status.clear_verified_return(Control {
                paused: true, review: Some(Review::Sale), ..control
            }, true);
            assert!(status.failed && status.return_notice.is_some());
            status.clear_verified_return(control, true);
            assert!(!status.failed && status.return_notice.is_none());
            status.failed = true;
            status.failure_notice = Some(FailureNotice::SaleReview);
            status.clear_verified_return(control, true);
            assert!(status.failed && status.failure_notice == Some(FailureNotice::SaleReview));
        }
    }

    #[test]
    fn read_only_checks_never_report_a_failed_trade() {
        for (job, routine) in [
            (Job::Inspect, Routine::Purchase),
            (Job::SalePreview, Routine::Sale),
            #[cfg(feature = "dev-logs")]
            (Job::TestLoot(0), Routine::Sale),
        ] {
            let notice = FailureNotice::for_job(job, routine, None);
            assert_eq!(json!(notice), "consultation");
            assert_eq!(notice.title(), "Não foi possível concluir a consulta");
            assert!(notice.diagnostic(false).is_none());
        }
        assert_eq!(
            FailureNotice::for_job(Job::SalePreview, Routine::Sale, Some(Review::Sale)),
            FailureNotice::SaleReview
        );
        #[cfg(feature = "dev-logs")]
        {
            let quote = TestRequest::Quote { item: TestItem::Ball, expires: 1 };
            assert_eq!(quote.job(), Job::Inspect);
            assert_eq!(quote.review(), None);
            assert_eq!(
                FailureNotice::for_job(Job::TestLoot(1), Routine::Sale, None),
                FailureNotice::Sale
            );
        }
    }

    #[test]
    fn purchase_and_sale_failures_serialize_only_the_expected_notice_category() {
        assert_eq!(FailureNotice::Purchase.title(), "Compra não concluída");
        assert_eq!(FailureNotice::PurchaseReview.title(), "Compra sem confirmação");
        assert_eq!(FailureNotice::Sale.title(), "Venda não concluída");
        assert_eq!(FailureNotice::SaleReview.title(), "Venda sem confirmação");
        let mut status = Status::default();
        assert!(json!(status).get("failure_notice").is_none());
        status.failure_notice = Some(FailureNotice::for_job(Job::Refill, Routine::Purchase, None));
        assert_eq!(json!(status)["failure_notice"], "purchase");
        status.failure_notice = Some(FailureNotice::for_job(
            Job::Refill, Routine::Purchase,
            Some(Review::Purchase),
        ));
        assert_eq!(json!(status)["failure_notice"], "purchase_review");
        status.failure_notice = Some(FailureNotice::for_job(
            Job::Sale, Routine::Sale,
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
                None,
                |resume, return_to| {
                    if !resume.is_null() {
                        assert_eq!(resume, "fish");
                        assert_eq!(return_to["name"], "fish");
                        steps.borrow_mut().push("saved:fish".into());
                    }
                    Ok(())
                },
                |_| {},
                |request| match request["desktop"].as_str().unwrap() {
                    "locate" => Ok(json!({"close_panel": "close"})),
                    "locate_after_panel_close" => {
                        assert_eq!(*steps.borrow(), ["close"]);
                        if closed {
                            Ok(json!({"pointer": "market", "resume":"fish", "return_to":{
                                "name":"fish", "title":"Ponto de pesca"
                            }}))
                        } else {
                            Err("Painel ainda aberto.".into())
                        }
                    }
                    "wait" => Ok(json!({"return_to":{
                        "name":"fish", "title":"Ponto de pesca"
                    }})),
                    phase => panic!("Fase inesperada: {phase}"),
                },
                |pointer| {
                    steps
                        .borrow_mut()
                        .push(pointer.as_str().unwrap().to_owned());
                    Ok(())
                },
            );
            if closed {
                assert_eq!(*steps.borrow(), ["close", "saved:fish", "market"]);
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
            None,
            |_, _| Ok(()),
            |_| {},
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
    fn first_hunt_title_from_mart_wait_survives_a_lost_click_reply() {
        let target = json!({"name":"hunt", "title":"Rota 🌊"});
        let mut control = Control { return_pending: true, ..Control::default() };
        let mut resume = Value::Null;
        open_shop(
            json!({"action":"open", "items":[]}),
            &mut resume,
            None,
            |_, offered| control.remember_return(ActivityKind::Hunt, offered),
            |_| panic!("unexpected cleanup"),
            |request| match request["desktop"].as_str() {
                Some("locate") => Ok(json!({"pointer":1,"resume":"hunt","return_to":null})),
                Some("wait") => Ok(json!({"return_to":target})),
                _ => panic!("unexpected action: {request}"),
            },
            |pointer| { assert_eq!(pointer, 1); Ok(()) },
        ).unwrap();
        assert_eq!(control.return_target(), target);
        assert!(control.claim_hunt_return(&target, true).is_err());
        control.claim_hunt_return(&target, false).unwrap();
        let mut saved: Control = serde_json::from_value(serde_json::to_value(control).unwrap()).unwrap();
        saved.reconnect(100);
        assert_eq!(saved.return_target(), target);
        assert!(saved.claim_hunt_return(&target, false).is_err());
        assert!(saved.claim_hunt_return(&json!({"name":"hunt", "title":"Route B"}), true).is_err());
        saved.claim_hunt_return(&target, true).unwrap();
        let mut saved: Control = serde_json::from_value(serde_json::to_value(saved).unwrap()).unwrap();
        saved.reconnect(100);
        assert!(saved.hunt_return_attempted && saved.hunt_return_fallback_attempted);
        assert!(saved.claim_hunt_return(&target, true).is_err());
        assert!(saved.claim_hunt_return(&target, false).is_err());
        assert!(saved.return_pending);
        saved.confirm_return();
        assert!(!saved.hunt_return_attempted && !saved.hunt_return_fallback_attempted);
        assert!(ReturnTitle::try_from("🌊".repeat(100)).is_ok());
        assert!(ReturnTitle::try_from("🌊".repeat(101)).is_err());
    }

    #[test]
    fn a_changed_market_offer_never_replaces_the_first_destination() {
        let mut control = Control { return_pending: true, ..Control::default() };
        let original = json!({"name":"hunt", "title":"Rota A ☀"});
        let changed = json!({"name":"hunt", "title":"Rota B"});
        let mut resume = Value::Null;
        let failure = open_shop(
            json!({"action":"open", "items":[]}),
            &mut resume,
            None,
            |_, target| control.remember_return(ActivityKind::Hunt, target),
            |_| panic!("unconfirmed return"),
            |request| match (request["action"].as_str(), request["desktop"].as_str()) {
                (Some("open"), Some("locate")) => Ok(json!({
                    "pointer":1, "resume":"hunt", "return_to":original
                })),
                (Some("open"), Some("wait")) => Ok(json!({"return_to":changed})),
                (Some("leave"), Some("locate")) => {
                    assert_eq!(request["return_to"], original);
                    Err(SCREEN_PANEL.into())
                }
                _ => panic!("unexpected action: {request}"),
            },
            |pointer| { assert_eq!(pointer, 1); Ok(()) },
        ).unwrap_err();
        assert!(failure.contains("O retorno original do Poké Mart mudou."));
        assert!(control.remember_return(ActivityKind::Hunt, &changed).is_err());
        assert!(control.claim_hunt_return(&changed, false).is_err());
        assert_eq!(control.return_target(), original);
        assert!(!control.hunt_return_attempted);
    }

    #[test]
    fn checks_ownership_before_restoring_after_a_stock_error() {
        for (owned, restore_fails) in [(false, false), (true, false), (true, true)] {
            let mut steps = Vec::new();
            let mut clicks = Vec::new();
            let mut resume = Value::Null;
            let mut visit = MarketVisit::default();
            let result = open_shop(
                json!({"action": "open", "items": ["Reviver"]}),
                &mut resume,
                None,
                |resume, return_to| {
                    visit.resume = resume.clone();
                    visit.return_to = return_to.clone();
                    Ok(())
                },
                |returned| {
                    visit.closed = true;
                    visit.returned = returned;
                },
                |request| {
                    let phase = request["desktop"].as_str().unwrap();
                    steps.push(phase.to_owned());
                    match (request["action"].as_str().unwrap(), phase) {
                        ("open", "locate") if owned => {
                            Ok(json!({"pointer": 1, "resume": "fish", "return_to": {
                                "name":"fish","title":"rota de teste"
                            }}))
                        }
                        ("open", "locate") => Ok(json!({"opened": false})),
                        ("open", "wait") => Ok(json!({"return_to": owned.then(|| json!({
                            "name":"fish","title":"rota de teste"
                        }))})),
                        ("open", "buy_tab") => Ok(json!({"selected": true})),
                        ("open", "stock") => Err("Reviver (ausente)".into()),
                        ("leave", "locate") => Ok(json!({"pointer": 2})),
                        ("leave", "after_close") => {
                            assert_eq!(request["resume"], "fish");
                            Ok(json!({"pointer": 3}))
                        }
                        ("leave", "verify") if restore_fails => {
                            Err("Retorno não confirmado".into())
                        }
                        ("leave", "verify") => {
                            assert_eq!(request["return_to"]["title"], "rota de teste");
                            Ok(json!({
                                "restored": true,
                                "activity": "fish",
                                "market_open": false,
                                "return_visible": false
                            }))
                        }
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
                assert_eq!(visit.activity(), Some(ActivityKind::Fish));
                assert_eq!(&steps[4..], ["locate", "after_close", "verify"]);
                assert_eq!(clicks, [json!(1), json!(2), json!(3)]);
                assert_eq!(visit.closed, !restore_fails);
                assert_eq!(visit.returned, !restore_fails);
            } else {
                assert_eq!(steps.len(), 4);
                assert!(clicks.is_empty());
            }
        }
    }

    #[test]
    fn drawer_review_tracks_connected_account_even_after_notice_is_cleared() {
        let dir = env::temp_dir().join(format!("pokehub-drawer-review-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let status = Status { connected: true, character: Some("fixture".into()),
            session: Some("session".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let control = Control { paused: true, review: Some(Review::Purchase), ..Control::default() };
        atomic_write(&dir.join("identidades.json"), &BTreeMap::from([("fixture", control)])).unwrap();
        let mut manual = None;
        let state = drawer_request(&dir, 1, DrawerRequest::State {}, Some("fixture"), None, "session", &mut manual).unwrap();
        assert_eq!(state["review"], "purchase");
        let disconnected = drawer_request(&dir, 1, DrawerRequest::State {}, Some("other"), None, "session", &mut manual).unwrap();
        assert!(disconnected["review"].is_null());
        let stale = drawer_request(&dir, 1, DrawerRequest::State {}, Some("fixture"), None, "other-session", &mut manual).unwrap();
        assert!(stale["review"].is_null());
        let mut checked = control;
        checked.finished(control, 1, Job::Inspect, Some(Routine::Purchase), false, false);
        assert_eq!(checked.review, Some(Review::Purchase));
        assert!(checked.paused);
        checked.finished(control, 2, Job::Inspect, None, false, false);
        assert_eq!(checked.review, None);
        assert!(!checked.paused);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn explicit_review_preserves_guards_and_persists_only_after_safe_check() {
        let dir = env::temp_dir().join(format!("pokehub-explicit-review-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut status = Status { connected: true, character: Some("fixture".into()),
            session: Some("session".into()), ..Status::default() };
        for routine in [Routine::Purchase, Routine::Sale] {
            let review = Review::from(routine);
            let control = Control { sale_completed: true, paused:true, review:Some(review),
                sales:Sales { loot:true, ..Sales::default() }, sales_enabled:Some(false),
                prefs:Preferences { ball_target:7, ..Preferences::default() }, ..Control::default() };
            atomic_write(&status_file(&dir, 1), &status).unwrap();
            atomic_write(&dir.join("identidades.json"), &BTreeMap::from([("fixture", control)])).unwrap();
            let mut manual = None;
            let request = || DrawerRequest::Review { routine };
            assert!(drawer_request(&dir, 1, request(), Some("other"), Some("session"), "session", &mut manual).is_err());
            assert!(drawer_request(&dir, 1, request(), Some("fixture"), Some("stale"), "session", &mut manual).is_err());
            let wrong = if routine == Routine::Purchase { Routine::Sale } else { Routine::Purchase };
            assert!(drawer_request(&dir, 1, DrawerRequest::Review { routine:wrong }, Some("fixture"), Some("session"), "session", &mut manual).is_err());
            assert!(drawer_request(&dir, 1, DrawerRequest::Auto { routine, enabled:true }, Some("fixture"), Some("session"), "session", &mut manual).is_err());
            status.busy = true;
            atomic_write(&status_file(&dir, 1), &status).unwrap();
            assert!(drawer_request(&dir, 1, request(), Some("fixture"), Some("session"), "session", &mut manual).is_err());
            status.busy = false;
            atomic_write(&status_file(&dir, 1), &status).unwrap();
            edit_control(&dir, 1, "fixture", |c| { c.return_pending=true; Ok(()) }).unwrap();
            assert!(drawer_request(&dir, 1, request(), Some("fixture"), Some("session"), "session", &mut manual).is_err());
            edit_control(&dir, 1, "fixture", |c| { c.return_pending=false; c.enabled=true; Ok(()) }).unwrap();
            assert!(drawer_request(&dir, 1, request(), Some("fixture"), Some("session"), "session", &mut manual).is_err());
            drawer_request(&dir, 1, DrawerRequest::Auto { routine:Routine::Purchase, enabled:false }, Some("fixture"), Some("session"), "session", &mut manual).unwrap();
            let off = read_controls(&dir).unwrap()["fixture"];
            assert!(!off.enabled && off.paused && off.review == Some(review));
            assert_eq!(off.prefs.ball_target, 7);
            manual = Some(Job::Inspect);
            assert!(drawer_request(&dir, 1, request(), Some("fixture"), Some("session"), "session", &mut manual).is_err());
            manual = None;
            drawer_request(&dir, 1, request(), Some("fixture"), Some("session"), "session", &mut manual).unwrap();
            assert_eq!(manual, Some(Job::Review(routine)));
            assert!(drawer_request(&dir, 1, DrawerRequest::Inspect {}, Some("fixture"), Some("session"), "session", &mut manual).is_err());
            assert!(drawer_request(&dir, 1, DrawerRequest::SalePreview {}, Some("fixture"), Some("session"), "session", &mut manual).is_err());
            assert_eq!(manual, Some(Job::Review(routine)));
            assert_eq!(read_controls(&dir).unwrap()["fixture"].review, Some(review));
            let started = off;
            edit_control(&dir, 1, "fixture", |c| {
                c.finished(started, 10, Job::Review(routine), Some(routine), false, false);
                assert!(c.paused && c.review == Some(review));
                c.review = Some(Review::from(wrong));
                c.finished(started, 11, Job::Review(routine), None, false, false);
                assert!(c.paused && c.review == Some(Review::from(wrong)));
                c.review = Some(review);
                c.return_pending = true;
                c.finished(started, 11, Job::Review(routine), None, false, false);
                assert!(c.paused && c.review == Some(review));
                c.enabled = true;
                c.return_pending = false;
                c.finished(started, 11, Job::Review(routine), None, false, false);
                assert!(c.paused && c.review == Some(review));
                c.enabled = false;
                c.return_pending = true;
                c.finish_return(Job::Review(routine), &MarketVisit { closed:true, ..MarketVisit::default() }, None, false, 12);
                c.finished(started, 12, Job::Review(routine), None, false, false);
                Ok(())
            }).unwrap();
            let saved = read_controls(&dir).unwrap()["fixture"];
            assert!(!saved.paused && saved.review.is_none() && !saved.enabled && !saved.sales_enabled());
            assert_eq!(saved.scheduled(12), None);
            assert!(saved.sales.loot && saved.prefs.ball_target == 7);
            manual = None;
            let enabled = drawer_request(&dir, 1, DrawerRequest::Auto { routine, enabled:true }, Some("fixture"), Some("session"), "session", &mut manual).unwrap();
            assert_eq!(enabled[if routine == Routine::Purchase { "enabled" } else { "sales_enabled" }], true);
            assert_eq!(read_controls(&dir).unwrap()["fixture"].scheduled(epoch_seconds()), Some(if routine == Routine::Purchase { Job::Refill } else { Job::Sale }));
        }
        let mut unknown = Control { enabled:true, paused:true, review:Some(Review::LegacyUnknown), ..Control::default() };
        atomic_write(&dir.join("identidades.json"), &BTreeMap::from([("fixture", unknown)])).unwrap();
        let mut manual = None;
        assert!(drawer_request(&dir, 1, DrawerRequest::Review { routine:Routine::Purchase }, Some("fixture"), Some("session"), "session", &mut manual).is_err());
        assert_eq!(read_controls(&dir).unwrap()["fixture"].review, Some(Review::LegacyUnknown));
        let previous = unknown;
        unknown.set_auto(Routine::Purchase, false, 1).unwrap();
        unknown.update_schedule(previous, 1);
        assert!(!unknown.paused && unknown.review.is_none());
        let mut no_review = Control { enabled:true, paused:true, ..Control::default() };
        let previous = no_review;
        no_review.set_auto(Routine::Purchase, false, 1).unwrap();
        no_review.update_schedule(previous, 1);
        assert!(!no_review.paused);
        fs::remove_dir_all(dir).unwrap();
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

    #[cfg(feature = "toolbar")]
    #[test]
    fn live_discovery_diagnostics_are_fixed_and_quiet_for_busy() {
        let identity = Mutex::new(LiveIdentity {
            revision: 1,
            profile: Some(serde_json::from_value(json!({"character": "fixture"})).unwrap()),
            manual: None,
            ..Default::default()
        });
        let (sender, replies) = mpsc::channel();
        drop(sender);
        let mut bridge = Bridge {
            identity: &identity, revision: 1, character: "fixture".into(),
            output: Vec::new(), replies, sequence: 0,
            #[cfg(feature = "dev-logs")] failure: None,
            #[cfg(feature = "dev-logs")] last_stage: None,
            #[cfg(feature = "dev-logs")] failure_evidence: None,
        };
        let disconnected = bridge.exchange(&json!({"action":"live_discovery"})).unwrap_err();
        assert_eq!(live_discovery_bridge_code(&disconnected), "live_discovery.bridge.disconnected");
        // Losing a reply to a transaction is still an uncertain outcome.
        let uncertain = bridge.exchange(&json!({"action":"sale"})).unwrap_err();
        assert!(uncertain.contains("Confira o resultado no jogo antes de repetir"));
        assert_eq!(
            live_discovery_bridge_code(
                "O painel não respondeu. Confira o resultado no jogo antes de repetir."
            ),
            "live_discovery.bridge.timeout"
        );
        assert_eq!(
            live_discovery_bridge_code("token=private&channel=secret"),
            "live_discovery.bridge.game_request_failed"
        );
        assert_eq!(
            live_discovery_bridge_code("Abra o PokéAFK em uma aba antes de usar a loja."),
            "live_discovery.route.tab_missing"
        );
        assert_eq!(
            live_discovery_bridge_code("live_discovery.bridge.content_send_failed"),
            "live_discovery.bridge.content_send_failed"
        );
        assert_eq!(
            live_discovery_bridge_code("live_discovery.content.invalid_envelope"),
            "live_discovery.content.invalid_envelope"
        );
        assert_eq!(live_discovery_log_code("live_discovery.game.busy"), None);
        assert_eq!(
            live_discovery_log_code("live_discovery.content.invalid_envelope"),
            Some("live_discovery.content.invalid_envelope")
        );
        assert_eq!(
            live_discovery_log_code("live_discovery.result.invalid_schema"),
            Some("live_discovery.result.invalid_schema")
        );
        assert_eq!(
            live_discovery_log_code("https://private.example/live?token=secret"),
            Some("live_discovery.scan.failed")
        );
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn old_document_result_must_not_block_new_discovery() {
        let dir = env::temp_dir().join(format!("live-late-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let current = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("document-2".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &current).unwrap();
        let old = LiveDiscoveryResult { id:"old-1".into(), account:1, session:"100:1".into(), expires:epoch_seconds()+30,
            document_href:"https://pokeafk.io/".into(), document_token:"document-1".into(), status:LiveDiscoveryStatus::Complete,
            restored:true, twitch:vec![], kick:vec![], viewers:BTreeMap::new(), platform_captured_at:LiveCatalogTimes::default() };
        atomic_write(&live_discovery_result_file(&dir, 1), &old).unwrap();
        let requested = request_live_discovery(&dir, 1);
        assert!(requested.is_ok(), "old document must not block current request: {:?}", requested.as_ref().err());
        assert_eq!(requested.unwrap().document_token.as_deref(), Some("document-2"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn concurrent_same_scope_result_is_preserved_and_expired_result_clears() {
        let dir = env::temp_dir().join(format!("live-contend-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let current = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("document-2".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &current).unwrap();
        let mut result = LiveDiscoveryResult { id:"current-1".into(), account:1, session:"100:1".into(), expires:epoch_seconds()+30,
            document_href:"https://pokeafk.io/".into(), document_token:"document-2".into(), status:LiveDiscoveryStatus::Complete,
            restored:true, twitch:vec![], kick:vec![], viewers:BTreeMap::new(), platform_captured_at:LiveCatalogTimes::default() };
        let path = live_discovery_result_file(&dir, 1); atomic_write(&path, &result).unwrap();
        let before = fs::read(&path).unwrap();
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let a = scope.spawn(|| { barrier.wait(); request_live_discovery(&dir, 1) });
            let b = scope.spawn(|| { barrier.wait(); request_live_discovery(&dir, 1) });
            assert!(a.join().unwrap().is_err()); assert!(b.join().unwrap().is_err());
        });
        assert_eq!(fs::read(&path).unwrap(), before, "active same-scope result must not be deleted or changed");
        let unknown_owner = LiveDiscoveryTicket { id:"other-1".into(), account:1, session:"100:1".into(),
            document_href:current.document_href.clone(), document_token:current.document_token.clone(), expires:result.expires };
        atomic_write(&live_discovery_owner_file(&dir, 1), &unknown_owner).unwrap();
        assert!(request_live_discovery(&dir, 1).is_err(), "unrelated owner alone does not prove a same-scope result stale");
        assert_eq!(fs::read(&path).unwrap(), before);
        result.expires = epoch_seconds().saturating_sub(1); atomic_write(&path, &result).unwrap();
        let ticket = request_live_discovery(&dir, 1).expect("expired result must not block");
        assert_eq!(ticket.document_token.as_deref(), Some("document-2"));
        assert!(!path.exists());
        eprintln!("SAME_SCOPE concurrent_requests=blocked result=preserved expired=retry_allowed");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn old_poll_must_not_remove_new_same_scope_result() {
        let dir = env::temp_dir().join(format!("live-race-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let old = LiveDiscoveryTicket { id:"old-1".into(), account:1, session:"100:1".into(),
            document_href:status.document_href.clone(), document_token:status.document_token.clone(), expires:epoch_seconds()+30 };
        let doc = LiveDiscoveryDocument { href:status.document_href.clone().unwrap(), token:status.document_token.clone().unwrap() };
        let save = |ticket: &LiveDiscoveryTicket| save_live_discovery_result(&dir, ticket, LiveDiscoveryStatus::Complete, true,
            Some(&doc), vec![], vec![], BTreeMap::new(), LiveCatalogTimes::default());
        atomic_write(&live_discovery_owner_file(&dir, 1), &old).unwrap();
        save(&old).unwrap();
        let path = live_discovery_result_file(&dir, 1);
        let entered = std::sync::Arc::new(std::sync::Barrier::new(2));
        let resume = std::sync::Arc::new(std::sync::Barrier::new(2));
        *LIVE_POLL_TEST_BARRIER.lock().unwrap() = Some((path.clone(), entered.clone(), resume.clone()));
        let next = std::thread::scope(|scope| {
            let poll = scope.spawn(|| poll_live_discovery(&dir, &old));
            entered.wait();
            let probe = fs::File::options().write(true).create(true).truncate(false).mode(0o600)
                .open(dir.join("conta-1-buscar-lives.lock")).unwrap();
            let locked = match probe.try_lock() {
                Ok(()) => { drop(probe); false },
                Err(TryLockError::WouldBlock) => true,
                Err(TryLockError::Error(error)) => panic!("mailbox probe: {error}"),
            };
            assert!(matches!(cancel_live_discovery(&dir, &old), Err(error) if error.kind() == io::ErrorKind::WouldBlock));
            assert!(matches!(request_live_discovery(&dir, 1), Err(LiveDiscoveryRequestError::Busy)));
            resume.wait(); poll.join().unwrap().unwrap();
            cancel_live_discovery(&dir, &old).unwrap();
            let next = request_live_discovery(&dir, 1).unwrap();
            assert_eq!(claim_live_discovery(&dir, 1, "100:1").unwrap(), Some(next.clone()));
            save(&next).unwrap();
            eprintln!("RACE mailbox_held_during_poll={locked} deferred=true"); next
        });
        *LIVE_POLL_TEST_BARRIER.lock().unwrap() = None;
        let saved = poll_live_discovery(&dir, &next).unwrap().expect("new result must survive old poll");
        assert_eq!(saved.id, next.id);
        assert!(poll_live_discovery(&dir, &next).unwrap().is_none(), "new result is delivered exactly once");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn old_cancel_must_not_replace_current_cancel() {
        let dir = env::temp_dir().join(format!("live-cancel-race-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let old = request_live_discovery(&dir, 1).unwrap();
        assert!(claim_live_discovery(&dir, 1, "100:1").unwrap().is_some());
        cancel_live_discovery(&dir, &old).unwrap();
        let current = request_live_discovery(&dir, 1).unwrap();
        assert!(claim_live_discovery(&dir, 1, "100:1").unwrap().is_some());
        cancel_live_discovery(&dir, &current).unwrap();
        cancel_live_discovery(&dir, &old).unwrap();
        assert!(live_discovery_cancelled(&dir, &current), "old cancel must not overwrite current cancellation");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn old_save_must_not_overwrite_new_owner_result() {
        let dir = env::temp_dir().join(format!("live-save-race-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let old = request_live_discovery(&dir, 1).unwrap();
        assert!(claim_live_discovery(&dir, 1, "100:1").unwrap().is_some());
        cancel_live_discovery(&dir, &old).unwrap();
        let current = request_live_discovery(&dir, 1).unwrap();
        assert!(claim_live_discovery(&dir, 1, "100:1").unwrap().is_some());
        let doc = LiveDiscoveryDocument { href:status.document_href.clone().unwrap(), token:status.document_token.clone().unwrap() };
        for ticket in [&current, &old] {
            save_live_discovery_result(&dir, ticket, LiveDiscoveryStatus::Complete, true, Some(&doc), vec![], vec![], BTreeMap::new(), LiveCatalogTimes::default()).unwrap();
        }
        let result: LiveDiscoveryResult = serde_json::from_slice(&fs::read(live_discovery_result_file(&dir, 1)).unwrap()).unwrap();
        assert_eq!(result.id, current.id, "late old save must not overwrite current owner");
        assert!(poll_live_discovery(&dir, &current).unwrap().is_some());
        assert!(poll_live_discovery(&dir, &current).unwrap().is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn failed_new_request_restores_previous_owner_and_cancel() {
        let dir = env::temp_dir().join(format!("live-rollback-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let old = request_live_discovery(&dir, 1).unwrap(); cancel_live_discovery(&dir, &old).unwrap();
        let before_owner = fs::read(live_discovery_owner_file(&dir, 1)).unwrap();
        let before_cancel = fs::read(live_discovery_cancel_file(&dir, 1)).unwrap();
        let temporary = live_discovery_request_file(&dir, 1).with_extension(format!("{}.new", std::process::id()));
        fs::create_dir(&temporary).unwrap();
        assert!(request_live_discovery(&dir, 1).is_err());
        assert!(!live_discovery_request_file(&dir, 1).exists());
        assert_eq!(fs::read(live_discovery_owner_file(&dir, 1)).unwrap(), before_owner);
        assert_eq!(fs::read(live_discovery_cancel_file(&dir, 1)).unwrap(), before_cancel);
        eprintln!("ROLLBACK request_write=failed previous_owner=restored cancellation=preserved");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn rejected_request_preserves_cancellation_marker() {
        let dir = env::temp_dir().join(format!("live-marker-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let ticket = request_live_discovery(&dir, 1).unwrap(); cancel_live_discovery(&dir, &ticket).unwrap();
        let result = LiveDiscoveryResult { id:ticket.id.clone(), account:1, session:ticket.session.clone(), expires:ticket.expires,
            document_href:status.document_href.clone().unwrap(), document_token:status.document_token.clone().unwrap(),
            status:LiveDiscoveryStatus::Complete, restored:true, twitch:vec![], kick:vec![], viewers:BTreeMap::new(),
            platform_captured_at:LiveCatalogTimes::default() };
        atomic_write(&live_discovery_result_file(&dir, 1), &result).unwrap();
        let before = fs::read(live_discovery_cancel_file(&dir, 1)).unwrap();
        assert!(request_live_discovery(&dir, 1).is_err());
        assert_eq!(fs::read(live_discovery_cancel_file(&dir, 1)).unwrap(), before);
        assert!(live_discovery_cancelled(&dir, &ticket));
        eprintln!("REJECT same_scope_result=preserved cancellation=preserved");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn concurrent_old_cancel_cannot_erase_new_cancel() {
        let dir = env::temp_dir().join(format!("live-cancel-barrier-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let old = request_live_discovery(&dir, 1).unwrap();
        assert!(claim_live_discovery(&dir, 1, "100:1").unwrap().is_some());
        let entered = std::sync::Arc::new(std::sync::Barrier::new(2));
        let resume = std::sync::Arc::new(std::sync::Barrier::new(2));
        *LIVE_CANCEL_TEST_BARRIER.lock().unwrap() = Some((dir.clone(), old.id.clone(), entered.clone(), resume.clone()));
        let current = std::thread::scope(|scope| {
            let prior = scope.spawn(|| cancel_live_discovery(&dir, &old)); entered.wait();
            let probe = fs::File::options().write(true).create(true).truncate(false).mode(0o600)
                .open(dir.join("conta-1-buscar-lives.lock")).unwrap();
            let locked = match probe.try_lock() {
                Ok(()) => { drop(probe); false }, Err(TryLockError::WouldBlock) => true,
                Err(TryLockError::Error(error)) => panic!("mailbox probe: {error}"),
            };
            assert!(matches!(request_live_discovery(&dir, 1), Err(LiveDiscoveryRequestError::Busy)));
            resume.wait(); prior.join().unwrap().unwrap();
            let ticket = request_live_discovery(&dir, 1).unwrap();
            assert!(claim_live_discovery(&dir, 1, "100:1").unwrap().is_some());
            cancel_live_discovery(&dir, &ticket).unwrap();
            eprintln!("CANCEL_RACE mailbox_held_during_cancel={locked} deferred=true"); ticket
        });
        *LIVE_CANCEL_TEST_BARRIER.lock().unwrap() = None;
        assert!(live_discovery_cancelled(&dir, &current), "current cancellation must survive old cancel");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn fresh_failed_result_requires_proven_old_owner() {
        let dir = env::temp_dir().join(format!("live-failed-owner-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-2".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let old = LiveDiscoveryTicket { id:"old-failed".into(), account:1, session:"100:1".into(),
            document_href:status.document_href.clone(), document_token:Some("doc-1".into()), expires:epoch_seconds()+30 };
        let result = LiveDiscoveryResult { id:old.id.clone(), account:1, session:old.session.clone(), expires:old.expires,
            document_href:String::new(), document_token:String::new(), status:LiveDiscoveryStatus::Failed, restored:false,
            twitch:vec![], kick:vec![], viewers:BTreeMap::new(), platform_captured_at:LiveCatalogTimes::default() };
        let path = live_discovery_result_file(&dir, 1); atomic_write(&path, &result).unwrap();
        assert!(request_live_discovery(&dir, 1).is_err(), "unbound failure must remain pending");
        assert!(path.exists());
        atomic_write(&live_discovery_owner_file(&dir, 1), &old).unwrap();
        let next = request_live_discovery(&dir, 1).expect("bound old document must allow a new request");
        assert_eq!(next.document_token.as_deref(), Some("doc-2"));
        assert!(!path.exists(), "proven superseded result must be retired");
        assert!(live_discovery_completed(&dir, &old).unwrap(), "retirement records the original terminal");
        eprintln!("FAILED_RESULT unbound=preserved bound_old=retry_allowed");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn ambiguous_old_result_never_displaces_active_owner() {
        for case in ["empty_token", "owner_document", "owner_expiry", "failed_owner_empty_token"] {
            let dir = env::temp_dir().join(format!("live-ambiguous-{}-{}-{}", case, std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
            fs::create_dir(&dir).unwrap();
            let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()), document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-2".into()), ..Status::default() };
            atomic_write(&status_file(&dir, 1), &status).unwrap();
            let result = LiveDiscoveryResult { id:"same-a".into(), account:1, session:"100:1".into(), expires:epoch_seconds()+30,
                document_href:"https://pokeafk.io/".into(), document_token:if case == "empty_token" { "" } else { "doc-1" }.into(), status:if case == "failed_owner_empty_token" { LiveDiscoveryStatus::Failed } else { LiveDiscoveryStatus::Complete },
                restored:case != "failed_owner_empty_token", twitch:vec![], kick:vec![], viewers:BTreeMap::new(), platform_captured_at:LiveCatalogTimes::default() };
            let owner = LiveDiscoveryTicket { id:result.id.clone(), account:1, session:result.session.clone(), expires:result.expires + u64::from(case == "owner_expiry"),
                document_href:Some(result.document_href.clone()), document_token:Some(if case == "owner_document" { "doc-2" } else if case == "failed_owner_empty_token" { "" } else { "doc-1" }.into()) };
            if case != "empty_token" { atomic_write(&live_discovery_owner_file(&dir, 1), &owner).unwrap(); }
            let path = live_discovery_result_file(&dir, 1); atomic_write(&path, &result).unwrap(); let original = fs::read(&path).unwrap();
            assert!(request_live_discovery(&dir, 1).is_err(), "{case}: ambiguity must block admission");
            assert_eq!(fs::read(&path).unwrap(), original, "{case}: preserve result");
            assert!(!live_discovery_completed_file(&dir, 1).exists(), "{case}: do not terminate an incompatible owner");
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn legacy_unowned_result_is_not_overwritten_by_another_ticket() {
        let dir = env::temp_dir().join(format!("live-legacy-result-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let a = LiveDiscoveryTicket { id:"old-a".into(), account:1, session:"100:1".into(), document_href:status.document_href.clone(), document_token:status.document_token.clone(), expires:epoch_seconds()+30 };
        let b = LiveDiscoveryTicket { id:"current-b".into(), ..a.clone() };
        let doc = LiveDiscoveryDocument { href:status.document_href.unwrap(), token:status.document_token.unwrap() };
        let save = |ticket: &LiveDiscoveryTicket| save_live_discovery_result(&dir, ticket, LiveDiscoveryStatus::Complete, true, Some(&doc), vec![], vec![], BTreeMap::new(), LiveCatalogTimes::default());
        let result = LiveDiscoveryResult { id:b.id.clone(), account:b.account, session:b.session.clone(), expires:b.expires,
            document_href:doc.href.clone(), document_token:doc.token.clone(), status:LiveDiscoveryStatus::Complete, restored:true,
            twitch:vec![], kick:vec![], viewers:BTreeMap::new(), platform_captured_at:LiveCatalogTimes::default() };
        atomic_write(&live_discovery_result_file(&dir, 1), &result).unwrap();
        assert!(save(&a).is_err(), "unowned result cannot be displaced by another ticket");
        let found: LiveDiscoveryResult = serde_json::from_slice(&fs::read(live_discovery_result_file(&dir, 1)).unwrap()).unwrap();
        assert_eq!(found.id, b.id); fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn legacy_unowned_cancel_preserves_other_marker() {
        let dir = env::temp_dir().join(format!("live-legacy-cancel-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let a = LiveDiscoveryTicket { id:"old-a".into(), account:1, session:"100:1".into(),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), expires:epoch_seconds()+30 };
        let path = live_discovery_cancel_file(&dir, 1); atomic_write(&path, &"current-b").unwrap();
        assert!(cancel_live_discovery(&dir, &a).is_err(), "unowned cancellation cannot replace a different marker");
        let found: String = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(found, "current-b"); fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn unreadable_result_is_preserved_and_request_fails() {
        use std::os::unix::fs::PermissionsExt;
        let dir = env::temp_dir().join(format!("live-unreadable-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let result = LiveDiscoveryResult { id:"current".into(), account:1, session:"100:1".into(), expires:epoch_seconds()+30,
            document_href:status.document_href.unwrap(), document_token:status.document_token.unwrap(), status:LiveDiscoveryStatus::Complete,
            restored:true, twitch:vec![], kick:vec![], viewers:BTreeMap::new(), platform_captured_at:LiveCatalogTimes::default() };
        let path = live_discovery_result_file(&dir, 1); atomic_write(&path, &result).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0)).unwrap();
        assert!(request_live_discovery(&dir, 1).is_err(), "unreadable result must block admission");
        assert!(path.exists(), "unreadable result must not be deleted");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap(); fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn supported_next_request_is_claimed_after_previous_result_is_consumed() {
        let dir = env::temp_dir().join(format!("live-legacy-next-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let old = LiveDiscoveryTicket { id:"legacy-a".into(), account:1, session:"100:1".into(),
            document_href:status.document_href.clone(), document_token:status.document_token.clone(), expires:epoch_seconds()+30 };
        let doc = LiveDiscoveryDocument { href:status.document_href.unwrap(), token:status.document_token.unwrap() };
        atomic_write(&live_discovery_request_file(&dir, 1), &old).unwrap();
        assert!(claim_live_discovery(&dir, 1, "100:1").unwrap().is_some());
        save_live_discovery_result(&dir, &old, LiveDiscoveryStatus::Complete, true, Some(&doc), vec![], vec![], BTreeMap::new(), LiveCatalogTimes::default()).unwrap();
        fs::remove_file(live_discovery_result_file(&dir, 1)).unwrap();
        let next = request_live_discovery(&dir, 1).expect("supported producer must replace completed owner");
        assert_eq!(live_discovery_owner(&dir, 1).unwrap(), Some(next.clone()));
        let claimed = claim_live_discovery(&dir, 1, "100:1").unwrap();
        assert_eq!(claimed, Some(next), "next supported request must not be blocked by completed owner");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn cancelled_generation_cannot_publish_after_cleanup() {
        let dir = env::temp_dir().join(format!("live-cancel-cleanup-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let ticket = request_live_discovery(&dir, 1).unwrap();
        assert!(claim_live_discovery(&dir, 1, "100:1").unwrap().is_some());
        cancel_live_discovery(&dir, &ticket).unwrap();
        let doc = LiveDiscoveryDocument { href:status.document_href.unwrap(), token:status.document_token.unwrap() };
        let save = || save_live_discovery_result(&dir, &ticket, LiveDiscoveryStatus::Complete, true, Some(&doc), vec![], vec![], BTreeMap::new(), LiveCatalogTimes::default());
        save().unwrap(); clear_live_discovery_cancel(&dir, &ticket).unwrap(); save().unwrap();
        assert!(!live_discovery_result_file(&dir, 1).exists(), "cancelled ticket must not publish after cleanup");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn legacy_fresh_result_blocks_unowned_claim() {
        let dir = env::temp_dir().join(format!("live-legacy-pending-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos())); fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()), document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let ticket = LiveDiscoveryTicket { id:"legacy-b".into(), account:1, session:"100:1".into(), document_href:status.document_href.clone(), document_token:status.document_token.clone(), expires:epoch_seconds()+30 };
        let result = LiveDiscoveryResult { id:"legacy-a".into(), account:1, session:ticket.session.clone(), expires:ticket.expires, document_href:status.document_href.unwrap(), document_token:status.document_token.unwrap(), status:LiveDiscoveryStatus::Complete, restored:true, twitch:vec![], kick:vec![], viewers:BTreeMap::new(), platform_captured_at:LiveCatalogTimes::default() };
        atomic_write(&live_discovery_request_file(&dir, 1), &ticket).unwrap(); atomic_write(&live_discovery_result_file(&dir, 1), &result).unwrap();
        assert!(claim_live_discovery(&dir, 1, "100:1").unwrap().is_none(), "fresh result must not be displaced");
        assert!(live_discovery_request_file(&dir, 1).exists());
        let found: LiveDiscoveryResult = serde_json::from_slice(&fs::read(live_discovery_result_file(&dir, 1)).unwrap()).unwrap(); assert_eq!(found.id, "legacy-a");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn expired_crashed_owner_allows_valid_legacy_successor() {
        let dir = env::temp_dir().join(format!("live-crash-owner-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos())); fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()), document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let next = LiveDiscoveryTicket { id:"legacy-b".into(), account:1, session:"100:1".into(), document_href:status.document_href.clone(), document_token:status.document_token.clone(), expires:epoch_seconds()+30 };
        let old = LiveDiscoveryTicket { id:"crashed-a".into(), expires:epoch_seconds().saturating_sub(1), ..next.clone() };
        atomic_write(&live_discovery_owner_file(&dir, 1), &old).unwrap(); atomic_write(&live_discovery_request_file(&dir, 1), &next).unwrap();
        assert_eq!(claim_live_discovery(&dir, 1, "100:1").unwrap(), Some(next.clone()), "expired owner cannot block a valid successor");
        assert_eq!(live_discovery_owner(&dir, 1).unwrap(), Some(next));
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn published_legacy_result_cannot_reappear_before_successor_claim() {
        let dir = env::temp_dir().join(format!("live-legacy-done-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos())); fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()), document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let old = LiveDiscoveryTicket { id:"legacy-a".into(), account:1, session:"100:1".into(), document_href:status.document_href.clone(), document_token:status.document_token.clone(), expires:epoch_seconds()+30 };
        atomic_write(&live_discovery_request_file(&dir, 1), &old).unwrap(); assert!(claim_live_discovery(&dir, 1, "100:1").unwrap().is_some());
        save_live_discovery_result(&dir, &old, LiveDiscoveryStatus::Failed, false, None, vec![], vec![], BTreeMap::new(), LiveCatalogTimes::default()).unwrap();
        assert!(poll_live_discovery(&dir, &old).unwrap().is_some());
        let _ = save_live_discovery_result(&dir, &old, LiveDiscoveryStatus::Failed, false, None, vec![], vec![], BTreeMap::new(), LiveCatalogTimes::default());
        assert!(!live_discovery_result_file(&dir, 1).exists(), "completed A must not reappear before B request");
        let next = request_live_discovery(&dir, 1).unwrap();
        let _ = save_live_discovery_result(&dir, &old, LiveDiscoveryStatus::Failed, false, None, vec![], vec![], BTreeMap::new(), LiveCatalogTimes::default());
        assert!(!live_discovery_result_file(&dir, 1).exists(), "completed A must not reappear before B claim");
        assert_eq!(claim_live_discovery(&dir, 1, "100:1").unwrap(), Some(next.clone()));
        save_live_discovery_result(&dir, &next, LiveDiscoveryStatus::Failed, false, None, vec![], vec![], BTreeMap::new(), LiveCatalogTimes::default()).unwrap();
        assert!(poll_live_discovery(&dir, &next).unwrap().is_some()); assert!(poll_live_discovery(&dir, &next).unwrap().is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn malformed_catalog_result_is_preserved() {
        let dir = env::temp_dir().join(format!("live-malformed-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()), document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let ticket = LiveDiscoveryTicket { id:"scan-a".into(), account:1, session:"100:1".into(), document_href:status.document_href, document_token:status.document_token, expires:epoch_seconds()+30 };
        atomic_write(&live_discovery_owner_file(&dir, 1), &ticket).unwrap();
        let path = live_discovery_result_file(&dir, 1); fs::write(&path, b"malformed").unwrap();
        assert!(poll_live_discovery(&dir, &ticket).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"malformed");
        assert!(request_live_discovery(&dir, 1).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"malformed");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn poll_preserves_unowned_failed_result() {
        let dir = env::temp_dir().join(format!("catalog-unowned-failed-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos())); fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, session:Some("100:1".into()), document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() }; atomic_write(&status_file(&dir, 1), &status).unwrap();
        let ticket = LiveDiscoveryTicket { id:"scan-a".into(), account:1, session:"100:1".into(), document_href:status.document_href, document_token:status.document_token, expires:epoch_seconds()+30 };
        let result = LiveDiscoveryResult { id:ticket.id.clone(), account:1, session:ticket.session.clone(), expires:ticket.expires, document_href:String::new(), document_token:String::new(), status:LiveDiscoveryStatus::Failed, restored:false, twitch:vec![], kick:vec![], viewers:BTreeMap::new(), platform_captured_at:LiveCatalogTimes::default() };
        let path=live_discovery_result_file(&dir,1); atomic_write(&path,&result).unwrap(); let before=fs::read(&path).unwrap();
        assert!(poll_live_discovery(&dir,&ticket).unwrap().is_none()); assert_eq!(fs::read(&path).unwrap(),before);
        assert!(!live_discovery_completed_file(&dir,1).exists()); fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn poll_preserves_result_with_conflicting_generation() {
        let dir = env::temp_dir().join(format!("live-poll-conflict-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let ticket = LiveDiscoveryTicket { id:"same-a".into(), account:1, session:"100:1".into(), document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), expires:epoch_seconds()+30 };
        let result = LiveDiscoveryResult { id:ticket.id.clone(), account:1, session:ticket.session.clone(), expires:ticket.expires+1, document_href:ticket.document_href.clone().unwrap(), document_token:ticket.document_token.clone().unwrap(), status:LiveDiscoveryStatus::Complete, restored:true, twitch:vec![], kick:vec![], viewers:BTreeMap::new(), platform_captured_at:LiveCatalogTimes::default() };
        atomic_write(&live_discovery_owner_file(&dir, 1), &ticket).unwrap();
        let path = live_discovery_result_file(&dir, 1); atomic_write(&path, &result).unwrap(); let before = fs::read(&path).unwrap();
        assert!(poll_live_discovery(&dir, &ticket).unwrap().is_none());
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(!live_discovery_completed_file(&dir, 1).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn bridge_catalog_contention_keeps_control_available() {
        let dir = env::temp_dir().join(format!("catalog-control-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let identity = Mutex::new(LiveIdentity { revision:1, profile:Some(AccountIdentity {
            character:Some("fixture".into()), email:None, avatar:None, level:None, lives:LiveHudSignal::default(),
            href:Some("https://pokeafk.io/".into()), token:Some("doc-1".into()) }), manual:None, ..Default::default() });
        let ticket = LiveDiscoveryTicket { id:"scan-a".into(), account:1, session:format!("{}:1",std::process::id()),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), expires:epoch_seconds()+30 };
        atomic_write(&live_discovery_request_file(&dir, 1), &ticket).unwrap();
        let update = fs::File::options().read(true).write(true).create(true).truncate(false).open(dir.join("update-work.lock")).unwrap(); update.lock().unwrap();
        let mailbox = lock_live_discovery(&dir, 1).unwrap();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        LIVE_CLAIM_STARTED.lock().unwrap().insert(dir.clone(), started_tx);
        let (events_tx, events_rx) = std::sync::mpsc::channel();
        LIVE_CLAIM_TEST_EVENTS.lock().unwrap().insert(dir.clone(), events_tx);
        let (reply_tx, replies) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let dir_ref = &dir; let identity_ref = &identity;
            let bridge = scope.spawn(move || {
                let mut bridge = Bridge { identity:identity_ref, revision:1, character:"fixture".into(), output:Vec::new(), replies, sequence:0,
                    #[cfg(feature="dev-logs")] failure:None, #[cfg(feature="dev-logs")] last_stage:None, #[cfg(feature="dev-logs")] failure_evidence:None };
                let _ = done_tx.send(serve_bridge(dir_ref, 1, &mut bridge));
            });
            started_rx.recv_timeout(Duration::from_secs(3)).unwrap();
            let (control_tx, control_rx) = std::sync::mpsc::channel();
            let control_dir = &dir;
            let waiter = scope.spawn(move || { let guard = lock_control(control_dir).unwrap(); let _ = control_tx.send(()); drop(guard); });
            let available = control_rx.recv_timeout(Duration::from_millis(400)).is_ok();
            drop(mailbox);
            waiter.join().unwrap();
            let deadline = Instant::now() + Duration::from_secs(3);
            let mut recovered = false;
            while Instant::now() < deadline {
                if matches!(events_rx.recv_timeout(Duration::from_millis(500)), Ok(2)) { recovered = true; break; }
            }
            drop(reply_tx);
            let finished = done_rx.recv_timeout(Duration::from_secs(5)); bridge.join().unwrap();
            assert!(available, "catalog mailbox contention must not hold the shared control lock");
            assert!(recovered, "the bridge must claim the ticket after the mailbox is released");
            assert!(matches!(finished, Ok(Ok(()))), "bridge must remain usable after contention");
        });
        LIVE_CLAIM_STARTED.lock().unwrap().remove(&dir);
        LIVE_CLAIM_TEST_EVENTS.lock().unwrap().remove(&dir);
        drop(update); fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    fn exercise_bridge_publication_contention(seat_busy: bool) {
        let dir = env::temp_dir().join(format!("catalog-publication-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos())); fs::create_dir(&dir).unwrap();
        let identity = Mutex::new(LiveIdentity { revision:1, profile:Some(AccountIdentity { character:Some("fixture".into()), email:None, avatar:None, level:None, lives:LiveHudSignal::default(), href:Some("https://pokeafk.io/".into()), token:Some("doc-1".into()) }), manual:None, ..Default::default() });
        let ticket = LiveDiscoveryTicket { id:"scan-a".into(), account:1, session:format!("{}:1",std::process::id()), document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), expires:epoch_seconds()+30 };
        atomic_write(&live_discovery_request_file(&dir,1), &ticket).unwrap();
        let update=fs::File::options().read(true).write(true).create(true).truncate(false).open(dir.join(if seat_busy { "seat-job.lock" } else { "update-work.lock" })).unwrap(); update.lock().unwrap();
        let (ready_tx,ready_rx)=std::sync::mpsc::channel(); let (resume_tx,resume_rx)=std::sync::mpsc::channel();
        LIVE_SAVE_GATE.lock().unwrap().insert(dir.clone(), (ready_tx,resume_rx));
        let (reply_tx,replies)=std::sync::mpsc::channel(); let (done_tx,done_rx)=std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let dir_ref=&dir; let identity_ref=&identity;
            let bridge=scope.spawn(move || { let mut bridge=Bridge { identity:identity_ref,revision:1,character:"fixture".into(),output:Vec::new(),replies,sequence:0,
                #[cfg(feature="dev-logs")] failure:None, #[cfg(feature="dev-logs")] last_stage:None, #[cfg(feature="dev-logs")] failure_evidence:None }; let _=done_tx.send(serve_bridge(dir_ref,1,&mut bridge)); });
            assert_eq!(ready_rx.recv_timeout(Duration::from_secs(3)).unwrap(), if seat_busy { 2 } else { 1 });
            let mailbox=lock_live_discovery(&dir,1).unwrap(); resume_tx.send(()).unwrap();
            let (control_tx,control_rx)=std::sync::mpsc::channel(); let control_dir=&dir;
            let waiter=scope.spawn(move || { let guard=lock_control(control_dir).unwrap(); let _=control_tx.send(()); drop(guard); });
            let available=control_rx.recv_timeout(Duration::from_millis(400)).is_ok(); drop(mailbox); waiter.join().unwrap();
            let deadline=Instant::now()+Duration::from_secs(3); while !live_discovery_result_file(&dir,1).exists() && Instant::now()<deadline { std::thread::yield_now(); }
            let published=live_discovery_result_file(&dir,1).exists(); drop(reply_tx); let finished=done_rx.recv_timeout(Duration::from_secs(5)); bridge.join().unwrap();
            assert!(available,"publication contention must not hold the shared control lock");
            assert!(published,"claimed ticket must be eventually published after contention"); assert!(matches!(finished,Ok(Ok(()))));
        });
        drop(update); fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn bridge_publication_contention_keeps_control_available() { exercise_bridge_publication_contention(false); }

    #[cfg(feature = "toolbar")]
    #[test]
    fn bridge_seat_busy_publication_keeps_control_available() { exercise_bridge_publication_contention(true); }

    #[cfg(feature = "toolbar")]
    fn exercise_bridge_publication_retry(io_error: bool) {
        let dir=env::temp_dir().join(format!("catalog-publish-retry-{}-{}",std::process::id(),UNIX_EPOCH.elapsed().unwrap().as_nanos())); fs::create_dir(&dir).unwrap();
        let identity=Mutex::new(LiveIdentity {revision:1,profile:Some(AccountIdentity {character:Some("fixture".into()),email:None,avatar:None,level:None,lives:LiveHudSignal::default(),href:Some("https://pokeafk.io/".into()),token:Some("doc-1".into())}),manual:None,..Default::default()});
        let ticket=LiveDiscoveryTicket {id:"scan-a".into(),account:1,session:format!("{}:1",std::process::id()),document_href:Some("https://pokeafk.io/".into()),document_token:Some("doc-1".into()),expires:epoch_seconds()+30};
        atomic_write(&live_discovery_request_file(&dir,1),&ticket).unwrap();
        let update=fs::File::options().read(true).write(true).create(true).truncate(false).open(dir.join("update-work.lock")).unwrap(); update.lock().unwrap();
        let (ready_tx,ready_rx)=std::sync::mpsc::channel(); let (resume_tx,resume_rx)=std::sync::mpsc::channel(); LIVE_SAVE_GATE.lock().unwrap().insert(dir.clone(), (ready_tx,resume_rx));
        let (event_tx,event_rx)=std::sync::mpsc::channel(); LIVE_PUBLISH_TEST_EVENTS.lock().unwrap().insert(dir.clone(), event_tx);
        let (reply_tx,replies)=std::sync::mpsc::channel(); let (done_tx,done_rx)=std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let dir_ref=&dir; let identity_ref=&identity;
            let bridge=scope.spawn(move || {let mut bridge=Bridge {identity:identity_ref,revision:1,character:"fixture".into(),output:Vec::new(),replies,sequence:0,
                #[cfg(feature="dev-logs")] failure:None, #[cfg(feature="dev-logs")] last_stage:None, #[cfg(feature="dev-logs")] failure_evidence:None}; let _=done_tx.send(serve_bridge(dir_ref,1,&mut bridge));});
            assert_eq!(ready_rx.recv_timeout(Duration::from_secs(3)).unwrap(), 1);
            let broken = live_discovery_result_file(&dir,1).with_extension(format!("{}.new",std::process::id()));
            if io_error { fs::create_dir(&broken).unwrap(); } else { fs::write(live_discovery_owner_file(&dir,1),b"invalid").unwrap(); }
            resume_tx.send(()).unwrap();
            assert_eq!(event_rx.recv_timeout(Duration::from_secs(3)).unwrap(),0); assert!(done_rx.try_recv().is_err());
            let guard=try_lock_control(&dir).unwrap(); drop(guard);
            if io_error { fs::remove_dir(&broken).unwrap(); } else { atomic_write(&live_discovery_owner_file(&dir,1),&ticket).unwrap(); }
            assert_eq!(event_rx.recv_timeout(Duration::from_secs(3)).unwrap(),2);
            assert!(live_discovery_result_file(&dir,1).exists()); drop(reply_tx);
            assert!(matches!(done_rx.recv_timeout(Duration::from_secs(3)),Ok(Ok(())))); bridge.join().unwrap();
        });
        LIVE_PUBLISH_TEST_EVENTS.lock().unwrap().remove(&dir); drop(update); fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn bridge_retries_failed_catalog_publication_without_disconnect() { exercise_bridge_publication_retry(false); }

    #[cfg(feature = "toolbar")]
    #[test]
    fn bridge_retries_catalog_publication_io_without_disconnect() { exercise_bridge_publication_retry(true); }

    #[cfg(feature = "toolbar")]
    fn exercise_catalog_claim_failure(io_error: bool) {
        let dir = env::temp_dir().join(format!("catalog-bridge-error-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let identity = Mutex::new(LiveIdentity { revision:1, profile:Some(AccountIdentity {
            character:Some("fixture".into()), email:None, avatar:None, level:None, lives:LiveHudSignal::default(),
            href:Some("https://pokeafk.io/".into()), token:Some("doc-1".into()) }), manual:None, ..Default::default() });
        let ticket = LiveDiscoveryTicket { id:"scan-a".into(), account:1, session:format!("{}:1",std::process::id()),
            document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), expires:epoch_seconds()+30 };
        atomic_write(&live_discovery_request_file(&dir, 1), &ticket).unwrap();
        if io_error { fs::create_dir(live_discovery_owner_file(&dir, 1)).unwrap(); }
        else { fs::write(live_discovery_owner_file(&dir, 1), b"invalid").unwrap(); }
        let update = fs::File::options().read(true).write(true).create(true).truncate(false).open(dir.join("update-work.lock")).unwrap(); update.lock().unwrap();
        let (events_tx, events_rx) = std::sync::mpsc::channel();
        LIVE_CLAIM_TEST_EVENTS.lock().unwrap().insert(dir.clone(), events_tx);
        let (reply_tx, replies) = std::sync::mpsc::channel();
        let (finished_tx, finished_rx) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let dir_ref = &dir; let identity_ref = &identity;
            let handle = scope.spawn(move || {
                let mut bridge = Bridge { identity:identity_ref, revision:1, character:"fixture".into(), output:Vec::new(), replies, sequence:0,
                    #[cfg(feature="dev-logs")] failure:None, #[cfg(feature="dev-logs")] last_stage:None, #[cfg(feature="dev-logs")] failure_evidence:None };
                let _ = finished_tx.send(serve_bridge(dir_ref, 1, &mut bridge));
            });
            let first = events_rx.recv_timeout(Duration::from_secs(3));
            let second = events_rx.recv_timeout(Duration::from_secs(2));
            let still_running = finished_rx.try_recv().is_err();
            let mut manual = None;
            let drawer = drawer_request(&dir, 1, DrawerRequest::State {}, Some("fixture"), None, &ticket.session, &mut manual);
            if matches!(second, Ok(0)) {
                if io_error { fs::remove_dir(live_discovery_owner_file(&dir, 1)).unwrap(); }
                atomic_write(&live_discovery_owner_file(&dir, 1), &ticket).unwrap();
            }
            let recovered = events_rx.recv_timeout(Duration::from_secs(3));
            drop(reply_tx); let finish = finished_rx.recv_timeout(Duration::from_secs(3)); handle.join().unwrap();
            assert_eq!(first.ok(), Some(0));
            assert_eq!(second.ok(), Some(0), "claim error must be retried within the same bridge loop");
            assert!(still_running, "claim error must not close the native bridge");
            assert_eq!(drawer.unwrap()["connected"], true, "read-only drawer state remains available");
            assert_eq!(recovered.ok(), Some(2), "claim must recover after owner repair");
            assert!(matches!(finish, Ok(Ok(()))));
        });
        LIVE_CLAIM_TEST_EVENTS.lock().unwrap().remove(&dir);
        drop(update); fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn bridge_recovers_from_catalog_claim_error_without_disconnect() { exercise_catalog_claim_failure(false); }

    #[cfg(feature = "toolbar")]
    #[test]
    fn bridge_recovers_from_catalog_claim_io_error_without_disconnect() { exercise_catalog_claim_failure(true); }

    #[cfg(feature = "toolbar")]
    #[test]
    fn cancel_does_not_consume_ambiguous_result() {
        for case in ["expires", "document", "malformed"] {
            let dir = env::temp_dir().join(format!("catalog-cancel-scope-{case}-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
            fs::create_dir(&dir).unwrap();
            let ticket = LiveDiscoveryTicket { id:"scan-a".into(), account:1, session:"100:1".into(), document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), expires:epoch_seconds()+30 };
            atomic_write(&live_discovery_owner_file(&dir, 1), &ticket).unwrap();
            let result = LiveDiscoveryResult { id:ticket.id.clone(), account:1, session:ticket.session.clone(), expires:ticket.expires + u64::from(case == "expires"),
                document_href:ticket.document_href.clone().unwrap(), document_token:if case == "document" { "doc-2" } else { "doc-1" }.into(), status:LiveDiscoveryStatus::Complete, restored:true, twitch:vec![], kick:vec![], viewers:BTreeMap::new(), platform_captured_at:LiveCatalogTimes::default() };
            let path = live_discovery_result_file(&dir, 1);
            if case == "malformed" { fs::write(&path, b"ambiguous").unwrap(); } else { atomic_write(&path, &result).unwrap(); }
            let before = fs::read(&path).unwrap();
            assert!(cancel_live_discovery(&dir, &ticket).is_err(), "{case} must not be cancelled as this generation");
            assert_eq!(fs::read(&path).unwrap(), before);
            assert!(!live_discovery_cancel_file(&dir, 1).exists());
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn gtk_catalog_operations_never_wait_for_held_locks() {
        for operation in ["request_control", "request_mailbox", "poll", "cancel"] {
            let dir = env::temp_dir().join(format!("catalog-contention-{operation}-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
            fs::create_dir(&dir).unwrap();
            let ticket = LiveDiscoveryTicket { id:"scan-a".into(), account:1, session:"100:1".into(), document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), expires:epoch_seconds()+30 };
            let guard = if operation == "request_control" { lock_control(&dir).unwrap() } else { lock_live_discovery(&dir, 1).unwrap() };
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::scope(|scope| {
                let path = &dir;
                scope.spawn(move || {
                    let denied = match operation {
                        "request_control" | "request_mailbox" => matches!(request_live_discovery(path, 1), Err(LiveDiscoveryRequestError::Busy)),
                        "poll" => poll_live_discovery(path, &ticket).is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock),
                        "cancel" => cancel_live_discovery(path, &ticket).is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock),
                        _ => unreachable!(),
                    };
                    tx.send(denied).unwrap();
                });
                let outcome = rx.recv_timeout(Duration::from_millis(250));
                drop(guard);
                if outcome.is_err() { let _ = rx.recv_timeout(Duration::from_secs(2)); }
                assert!(matches!(outcome, Ok(true)), "{operation} waited or failed to identify contention");
            });
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn mailbox_lock_interoperates_with_fixture_flock() {
        let dir = env::temp_dir().join(format!("live-lock-fixture-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("conta-1-buscar-lives.lock");
        let locked = lock_live_discovery(&dir, 1).unwrap();
        let attempt = || std::process::Command::new("flock").arg("-n").arg(&path).arg("true").status().unwrap().success();
        assert!(!attempt(), "fixture must not enter while Rust holds the lock");
        drop(locked);
        assert!(attempt(), "fixture may enter after Rust releases the lock");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn published_result_survives_crash_gap_and_is_consumed_once() {
        let dir = env::temp_dir().join(format!("live-publish-crash-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos())); fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()), document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let a = request_live_discovery(&dir, 1).unwrap(); assert_eq!(claim_live_discovery(&dir, 1, "100:1").unwrap(), Some(a.clone()));
        let doc = LiveDiscoveryDocument { href:status.document_href.clone().unwrap(), token:status.document_token.clone().unwrap() };
        let save = |ticket: &LiveDiscoveryTicket, urls: Vec<String>| save_live_discovery_result(&dir, ticket, LiveDiscoveryStatus::Complete, true, Some(&doc), urls, vec![], BTreeMap::new(), LiveCatalogTimes::default());
        save(&a, vec!["https://www.twitch.tv/alpha".into()]).unwrap();
        let path = live_discovery_result_file(&dir, 1); let before = fs::read(&path).unwrap();
        let terminal = live_discovery_completed_file(&dir, 1); if terminal.exists() { fs::remove_file(&terminal).unwrap(); }
        save(&a, vec!["https://www.twitch.tv/changed".into()]).unwrap();
        assert_eq!(fs::read(&path).unwrap(), before, "published A must be immutable across missing terminal");
        atomic_write(&terminal, &a.id).unwrap();
        save(&a, vec!["https://www.twitch.tv/changed".into()]).unwrap();
        assert_eq!(fs::read(&path).unwrap(), before, "terminal plus result must survive a crash before remove");
        assert_eq!(poll_live_discovery(&dir, &a).unwrap().unwrap().twitch, ["https://www.twitch.tv/alpha"]);
        assert!(live_discovery_completed(&dir, &a).unwrap(), "poll records terminal before removal");
        let _ = save(&a, vec![]); assert!(!path.exists(), "consumed A must not reappear");
        let b = request_live_discovery(&dir, 1).unwrap(); assert_eq!(claim_live_discovery(&dir, 1, "100:1").unwrap(), Some(b.clone()));
        save(&b, vec![]).unwrap(); assert!(poll_live_discovery(&dir, &b).unwrap().is_some()); assert!(poll_live_discovery(&dir, &b).unwrap().is_none());
        eprintln!("CRASH_GAP original=immutable terminal=before_remove old_replay=denied new=once"); fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn poll_preserves_result_when_terminal_write_fails() {
        let dir = env::temp_dir().join(format!("live-terminal-fail-{}-{}", std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos())); fs::create_dir(&dir).unwrap();
        let status = Status { connected:true, character:Some("fixture".into()), session:Some("100:1".into()), document_href:Some("https://pokeafk.io/".into()), document_token:Some("doc-1".into()), ..Status::default() };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        let a = request_live_discovery(&dir, 1).unwrap(); assert!(claim_live_discovery(&dir, 1, "100:1").unwrap().is_some());
        let doc = LiveDiscoveryDocument { href:status.document_href.unwrap(), token:status.document_token.unwrap() };
        save_live_discovery_result(&dir, &a, LiveDiscoveryStatus::Complete, true, Some(&doc), vec![], vec![], BTreeMap::new(), LiveCatalogTimes::default()).unwrap();
        let path = live_discovery_result_file(&dir, 1); let before = fs::read(&path).unwrap();
        let terminal = live_discovery_completed_file(&dir, 1); if terminal.exists() { fs::remove_file(&terminal).unwrap(); }
        let temporary = terminal.with_extension(format!("{}.new", std::process::id())); fs::create_dir(&temporary).unwrap();
        assert!(poll_live_discovery(&dir, &a).is_err(), "terminal failure must be reported");
        assert_eq!(fs::read(&path).unwrap(), before, "failed terminal write must preserve result");
        fs::remove_dir(&temporary).unwrap(); assert!(poll_live_discovery(&dir, &a).unwrap().is_some());
        eprintln!("TERMINAL_FAIL result=preserved retry=delivered"); fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn live_discovery_request_is_account_session_scoped_and_consumed_once() {
        let dir = env::temp_dir().join(format!(
            "pokeafk-live-mailbox-{}-{}",
            std::process::id(),
            UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        atomic_write(
            &status_file(&dir, 1),
            &Status {
                connected: true,
                character: Some("Atlas".into()),
                session: Some("100:1".into()),
                document_href: Some("https://pokeafk.io/".into()),
                document_token: Some("document-1".into()),
                ..Status::default()
            },
        )
        .unwrap();
        atomic_write(
            &status_file(&dir, 2),
            &Status {
                connected: true,
                character: Some("Boreal".into()),
                session: Some("200:1".into()),
                document_href: Some("https://pokeafk.io/".into()),
                document_token: Some("document-2".into()),
                ..Status::default()
            },
        )
        .unwrap();

        let ticket = request_live_discovery(&dir, 1).unwrap();
        assert!(live_discovery_id(&ticket.id));
        assert!(ticket.id.len() <= 64);
        assert!(live_discovery_request_file(&dir, 1).exists());
        assert!(claim_live_discovery(&dir, 1, "100:2").unwrap().is_none());
        assert!(live_discovery_request_file(&dir, 1).exists());
        assert_eq!(claim_live_discovery(&dir, 1, "100:1").unwrap(), Some(ticket));

        let ticket = request_live_discovery(&dir, 1).unwrap();
        let other_account = request_live_discovery(&dir, 2).unwrap();
        assert_ne!(ticket.id, other_account.id);
        assert_eq!(other_account.account, 2);
        assert_eq!(
            claim_live_discovery(&dir, 2, "200:1").unwrap().unwrap(),
            other_account
        );
        let claimed = claim_live_discovery(&dir, 1, "100:1").unwrap().unwrap();
        assert!(live_ticket_matches(&ticket, &claimed));
        assert!(claim_live_discovery(&dir, 1, "100:1").unwrap().is_none());
        assert!(request_live_discovery(&dir, 0).is_err());

        let pending = request_live_discovery(&dir, 1).unwrap();
        cancel_live_discovery(&dir, &pending).unwrap();
        assert!(!live_discovery_request_file(&dir, 1).exists());
        assert!(live_discovery_cancelled(&dir, &pending));

        let active = request_live_discovery(&dir, 1).unwrap();
        let claimed = claim_live_discovery(&dir, 1, "100:1").unwrap().unwrap();
        assert!(!live_discovery_request_file(&dir, 1).exists());
        cancel_live_discovery(&dir, &active).unwrap();
        let cancel_path = live_discovery_cancel_file(&dir, 1);
        assert_eq!(
            serde_json::from_slice::<String>(&fs::read(&cancel_path).unwrap()).unwrap(),
            active.id
        );
        assert!(live_discovery_cancelled(&dir, &claimed));
        let unrelated = LiveDiscoveryTicket {
            id: "another-scan".into(),
            ..claimed.clone()
        };
        assert!(!live_discovery_cancelled(&dir, &unrelated));
        save_live_discovery_result(
            &dir,
            &claimed,
            LiveDiscoveryStatus::Failed,
            false,
            None,
            Vec::new(),
            Vec::new(),
            BTreeMap::new(),
            LiveCatalogTimes::default(),
        )
        .unwrap();
        assert!(!live_discovery_result_file(&dir, 1).exists());
        clear_live_discovery_cancel(&dir, &active).unwrap();

        let next = request_live_discovery(&dir, 1).unwrap();
        assert!(!live_discovery_cancelled(&dir, &next));
        cancel_live_discovery(&dir, &next).unwrap();

        let expired = LiveDiscoveryTicket {
            id: "expired-1".into(),
            expires: epoch_seconds().saturating_sub(1),
            ..ticket
        };
        atomic_write(&live_discovery_owner_file(&dir, 1), &expired).unwrap();
        atomic_write(&live_discovery_request_file(&dir, 1), &expired).unwrap();
        assert!(claim_live_discovery(&dir, 1, "100:1").unwrap().is_none());
        assert!(!live_discovery_request_file(&dir, 1).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn live_discovery_results_bind_to_ticket_clean_up_and_distinguish_unknown_from_empty() {
        let dir = env::temp_dir().join(format!(
            "pokeafk-live-results-{}-{}",
            std::process::id(),
            UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        atomic_write(
            &status_file(&dir, 1),
            &Status {
                connected: true,
                session: Some("100:1".into()),
                document_href: Some("https://pokeafk.io/".into()),
                document_token: Some("document-1".into()),
                ..Status::default()
            },
        )
        .unwrap();
        let mut ticket = LiveDiscoveryTicket {
            id: "scan-1".into(),
            account: 1,
            session: "100:1".into(),
            document_href: Some("https://pokeafk.io/".into()),
            document_token: Some("document-1".into()),
            expires: epoch_seconds() + 30,
        };
        let document = LiveDiscoveryDocument {
            href: "https://pokeafk.io/".into(),
            token: "document-1".into(),
        };
        atomic_write(&live_discovery_owner_file(&dir, 1), &ticket).unwrap();
        save_live_discovery_result(
            &dir,
            &ticket,
            LiveDiscoveryStatus::Complete,
            true,
            Some(&document),
            vec![
                "https://www.twitch.tv/alpha".into(),
                "https://www.twitch.tv/beta".into(),
            ],
            vec![
                "https://kick.com/kick_one".into(),
                "https://kick.com/kick_two".into(),
            ],
            BTreeMap::new(),
            LiveCatalogTimes::default(),
        )
        .unwrap();
        let wrong_session = LiveDiscoveryTicket {
            session: "100:2".into(),
            ..ticket.clone()
        };
        assert!(poll_live_discovery(&dir, &wrong_session).unwrap().is_none());
        assert!(live_discovery_result_file(&dir, 1).exists());
        let result = poll_live_discovery(&dir, &ticket).unwrap().unwrap();
        assert_eq!(result.status, LiveDiscoveryStatus::Complete);
        assert!(result.restored);
        assert_eq!(result.twitch.len(), 2);
        assert_eq!(result.kick.len(), 2);
        assert!(!live_discovery_result_file(&dir, 1).exists());

        let mut extended = result.clone();
        extended.expires = ticket.expires + 60;
        atomic_write(&live_discovery_result_file(&dir, 1), &extended).unwrap();
        assert!(poll_live_discovery(&dir, &ticket).unwrap().is_none());
        assert!(live_discovery_result_file(&dir, 1).exists());
        fs::remove_file(live_discovery_result_file(&dir, 1)).unwrap(); // Remove the injected conflicting fixture.

        ticket.id = "scan-2".into();
        atomic_write(&live_discovery_owner_file(&dir, 1), &ticket).unwrap();
        save_live_discovery_result(
            &dir,
            &ticket,
            LiveDiscoveryStatus::Complete,
            true,
            Some(&document),
            Vec::new(),
            Vec::new(),
            BTreeMap::new(),
            LiveCatalogTimes::default(),
        )
        .unwrap();
        let result = poll_live_discovery(&dir, &ticket).unwrap().unwrap();
        assert_eq!(result.status, LiveDiscoveryStatus::Complete);
        assert!(result.twitch.is_empty() && result.kick.is_empty());

        ticket.id = "scan-3".into();
        atomic_write(&live_discovery_owner_file(&dir, 1), &ticket).unwrap();
        save_live_discovery_result(
            &dir,
            &ticket,
            LiveDiscoveryStatus::Unknown,
            true,
            Some(&document),
            Vec::new(),
            Vec::new(),
            BTreeMap::new(),
            LiveCatalogTimes::default(),
        )
        .unwrap();
        let result = poll_live_discovery(&dir, &ticket).unwrap().unwrap();
        assert_eq!(result.status, LiveDiscoveryStatus::Unknown);
        assert!(result.twitch.is_empty() && result.kick.is_empty());

        ticket.id = "scan-4".into();
        atomic_write(&live_discovery_owner_file(&dir, 1), &ticket).unwrap();
        save_live_discovery_result(
            &dir,
            &ticket,
            LiveDiscoveryStatus::Unknown,
            true,
            Some(&document),
            vec!["https://www.twitch.tv/alpha".into()],
            Vec::new(),
            BTreeMap::new(),
            LiveCatalogTimes::default(),
        )
        .unwrap();
        let result = poll_live_discovery(&dir, &ticket).unwrap().unwrap();
        assert_eq!(result.status, LiveDiscoveryStatus::Unknown);
        assert_eq!(result.twitch, vec!["https://www.twitch.tv/alpha"]);
        assert!(result.kick.is_empty());

        ticket.id = "scan-5".into();
        atomic_write(&live_discovery_owner_file(&dir, 1), &ticket).unwrap();
        save_live_discovery_result(
            &dir,
            &ticket,
            LiveDiscoveryStatus::Unknown,
            true,
            Some(&document),
            Vec::new(),
            Vec::new(),
            BTreeMap::new(),
            LiveCatalogTimes::default(),
        )
        .unwrap();
        cancel_live_discovery(&dir, &ticket).unwrap();
        assert!(!live_discovery_result_file(&dir, 1).exists());

        ticket.id = "scan-5".into();
        ticket.expires = epoch_seconds().saturating_sub(1);
        atomic_write(&live_discovery_owner_file(&dir, 1), &ticket).unwrap();
        atomic_write(
            &live_discovery_result_file(&dir, 1),
            &LiveDiscoveryResult {
                id: ticket.id.clone(),
                account: 1,
                session: ticket.session.clone(),
                expires: ticket.expires,
                document_href: document.href.clone(),
                document_token: document.token.clone(),
                status: LiveDiscoveryStatus::Complete,
                restored: true,
                twitch: Vec::new(),
                kick: Vec::new(),
                viewers: BTreeMap::new(),
                platform_captured_at: LiveCatalogTimes::default(),
            },
        )
        .unwrap();
        assert!(poll_live_discovery(&dir, &ticket).unwrap().is_none());
        assert!(!live_discovery_result_file(&dir, 1).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn live_discovery_failed_result_uses_current_document_binding() {
        let dir = env::temp_dir().join(format!(
            "pokeafk-live-failed-{}-{}",
            std::process::id(),
            UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let document = LiveDiscoveryDocument {
            href: "https://pokeafk.io/".into(),
            token: "document-1".into(),
        };
        atomic_write(
            &status_file(&dir, 1),
            &Status {
                connected: true,
                session: Some("100:1".into()),
                document_href: Some(document.href.clone()),
                document_token: Some(document.token.clone()),
                ..Status::default()
            },
        )
        .unwrap();
        let mut ticket = LiveDiscoveryTicket {
            id: "scan-failed-1".into(),
            account: 1,
            session: "100:1".into(),
            document_href: Some(document.href.clone()),
            document_token: Some(document.token.clone()),
            expires: epoch_seconds() + 30,
        };

        atomic_write(&live_discovery_owner_file(&dir, 1), &ticket).unwrap();
        save_live_discovery_result(
            &dir,
            &ticket,
            LiveDiscoveryStatus::Failed,
            false,
            None,
            Vec::new(),
            Vec::new(),
            BTreeMap::new(),
            LiveCatalogTimes::default(),
        )
        .unwrap();
        let result = poll_live_discovery(&dir, &ticket).unwrap().unwrap();
        assert_eq!(result.status, LiveDiscoveryStatus::Failed);
        assert!(!result.restored);
        assert!(result.document_href.is_empty() && result.document_token.is_empty());

        ticket.id = "scan-failed-stale-document".into();
        atomic_write(
            &status_file(&dir, 1),
            &Status {
                connected: true,
                session: Some(ticket.session.clone()),
                document_href: Some("https://pokeafk.io/other".into()),
                document_token: Some("document-2".into()),
                ..Status::default()
            },
        )
        .unwrap();
        atomic_write(&live_discovery_owner_file(&dir, 1), &ticket).unwrap();
        save_live_discovery_result(
            &dir,
            &ticket,
            LiveDiscoveryStatus::Failed,
            false,
            None,
            Vec::new(),
            Vec::new(),
            BTreeMap::new(),
            LiveCatalogTimes::default(),
        )
        .unwrap();
        assert!(poll_live_discovery(&dir, &ticket).unwrap().is_none());

        ticket.id = "scan-failed-stale-session".into();
        atomic_write(
            &status_file(&dir, 1),
            &Status {
                connected: false,
                session: Some("100:2".into()),
                ..Status::default()
            },
        )
        .unwrap();
        atomic_write(
            &live_discovery_result_file(&dir, 1),
            &LiveDiscoveryResult {
                id: ticket.id.clone(),
                account: ticket.account,
                session: ticket.session.clone(),
                expires: ticket.expires,
                document_href: String::new(),
                document_token: String::new(),
                status: LiveDiscoveryStatus::Failed,
                restored: false,
                twitch: Vec::new(),
                kick: Vec::new(),
                viewers: BTreeMap::new(),
                platform_captured_at: LiveCatalogTimes::default(),
            },
        )
        .unwrap();
        assert!(poll_live_discovery(&dir, &ticket).unwrap().is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn live_channel_urls_are_canonical_bounded_and_deduplicated() {
        let twitch = (1..=8)
            .map(|index| format!("https://www.twitch.tv/partner{index}"))
            .collect::<Vec<_>>();
        let kick = (1..=6)
            .map(|index| format!("https://kick.com/partner-{index}"))
            .collect::<Vec<_>>();
        assert!(valid_live_channel_urls("twitch", &twitch));
        assert!(valid_live_channel_urls("kick", &kick));
        assert!(!valid_live_channel_urls(
            "twitch",
            &[twitch[0].clone(), twitch[0].clone()]
        ));
        assert!(!valid_live_channel_urls(
            "kick",
            &["https://kick.com/KickOne".into()]
        ));
        assert!(!valid_live_channel_urls(
            "twitch",
            &["https://www.twitch.tv/alpha?x=1".into()]
        ));
    }

    #[cfg(feature = "toolbar")]
    #[test]
    fn live_catalog_admission_requires_a_current_idle_game_and_preserves_market_queue() {
        let dir = env::temp_dir().join(format!(
            "pokeafk-live-catalog-admission-{}-{}",
            std::process::id(),
            UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let status = Status {
            connected: true,
            character: Some("Atlas".into()),
            session: Some("100:1".into()),
            document_href: Some("https://pokeafk.io/".into()),
            document_token: Some("document-1".into()),
            ..Status::default()
        };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        assert!(live_catalog_discovery_ready(&dir, 1, &status));

        let disconnected = Status {
            connected: false,
            ..status.clone()
        };
        atomic_write(&status_file(&dir, 1), &disconnected).unwrap();
        assert!(request_live_discovery(&dir, 1).is_err());
        assert!(!live_discovery_request_file(&dir, 1).exists());

        let busy = Status {
            busy: true,
            ..status.clone()
        };
        atomic_write(&status_file(&dir, 1), &busy).unwrap();
        assert!(request_live_discovery(&dir, 1).is_err());

        let missing_document = Status {
            document_href: None,
            document_token: None,
            ..status.clone()
        };
        atomic_write(&status_file(&dir, 1), &missing_document).unwrap();
        assert!(request_live_discovery(&dir, 1).is_err());

        let failed = Status {
            failed: true,
            failure_notice: Some(FailureNotice::Purchase),
            message: "Falha na compra.".into(),
            ..status.clone()
        };
        atomic_write(&status_file(&dir, 1), &failed).unwrap();
        let ticket = request_live_discovery(&dir, 1).unwrap();
        assert!(live_discovery_request_file(&dir, 1).exists());
        assert_eq!(ticket.document_token, failed.document_token);
        cancel_live_discovery(&dir, &ticket).unwrap();

        for (paused, return_pending, review) in [
            (true, false, None),
            (false, true, None),
            (false, false, Some(Review::Purchase)),
        ] {
            edit_control(&dir, 1, "Atlas", |control| {
                control.paused = paused;
                control.return_pending = return_pending;
                control.review = review;
                Ok(())
            })
            .unwrap();
            assert!(request_live_discovery(&dir, 1).is_err());
            assert!(!live_discovery_request_file(&dir, 1).exists());
        }

        edit_control(&dir, 1, "Atlas", |control| {
            control.review = None;
            control.enabled = true;
            control.purchase_due = Some(epoch_seconds());
            Ok(())
        })
        .unwrap();
        assert!(request_live_discovery(&dir, 1).is_err());
        assert!(!live_discovery_request_file(&dir, 1).exists());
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

    #[cfg(feature = "dev-logs")]
    #[test]
    fn one_shot_checks_stock_price_expiry_and_both_switches() {
        let purchase = TestPurchase {
            item: TestItem::Ball, stock: 12, max_total: 5, expires: epoch_seconds() + 90,
        };
        let test = TestRequest::Buy(purchase);
        let mut control = Control::default();
        control.prefs.ball_target = 999;
        assert!(test.allowed(control));
        assert!(!test.allowed(Control { paused: true, ..control }));
        assert!(!test.allowed(Control { review: Some(Review::Sale), ..control }));
        assert!(!test.allowed(Control { return_pending: true, ..control }));
        assert!(!test.allowed(Control { enabled: true, ..control }));
        assert!(!test.allowed(Control { sales_enabled: Some(true), ..control }));
        assert!(!TestRequest::Buy(TestPurchase { expires: 0, ..purchase }).allowed(control));
        let mut active = Control {
            paused: true, review: test.review(), return_pending: true, ..control
        };
        assert!(test.running(active));
        assert!(!TestRequest::Buy(TestPurchase { expires: 0, ..purchase }).running(active));
        active.confirm_return();
        test.finish(&mut active, true);
        assert!(active.paused && active.review == Some(Review::Purchase));
        test.finish(&mut active, false);
        assert_eq!(active, control);
        let mut order = json!({"name":"Poké Ball","before":12,"quantity":1,"total":5});
        assert_eq!(purchase.quote(&order).unwrap(), 5);
        for (key, bad) in [("before", 11), ("quantity", 2), ("total", 6), ("total", 0)] {
            let previous = order[key].take();
            order[key] = json!(bad);
            assert!(purchase.quote(&order).is_err());
            order[key] = previous;
        }
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn one_shot_queue_preserves_settings_and_consumes_only_once() -> io::Result<()> {
        let dir = env::temp_dir().join(format!("pokehub-one-shot-{}-{}",
            std::process::id(), UNIX_EPOCH.elapsed().unwrap().as_nanos()));
        fs::create_dir(&dir)?;
        let status = Status {
            connected: true, character: Some("A".into()), session: Some("s".into()),
            ..Status::default()
        };
        atomic_write(&status_file(&dir, 1), &status)?;
        edit_control(&dir, 1, "A", |control| {
            control.prefs.ball_target = 42;
            control.sales.pokemon = true;
            control.sales_enabled = Some(false);
            Ok(())
        }).unwrap();
        let saved = fs::read(dir.join("identidades.json"))?;
        queue_test_purchase(&dir, 1, TestItem::Ball, 3, 5).unwrap();
        assert!(queue_test_loot(&dir, 1, 1).is_err());
        assert!(matches!(claim_test(&dir, 1, "A", "s")?, Some(TestRequest::Buy(_))));
        assert!(claim_test(&dir, 1, "A", "s")?.is_none());
        queue_test_quote(&dir, 1, TestItem::Potion).unwrap();
        assert!(claim_test(&dir, 1, "A", "other")?.is_none());
        assert!(claim_test(&dir, 1, "A", "s")?.is_none());
        queue_test_loot(&dir, 1, 0).unwrap();
        let loot = claim_test(&dir, 1, "A", "s")?.unwrap();
        assert_eq!(loot.job(), Job::TestLoot(0));
        assert_eq!(loot.review(), None);
        assert_eq!(fs::read(dir.join("identidades.json"))?, saved);
        fs::remove_dir_all(dir)
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn expired_loot_cancels_only_before_a_possible_confirmation() {
        let test = TestRequest::Loot { cap: 2, expires: 0 };
        for (attempted, cancellation, blocked) in [
            (false, Ok(json!({"cancelled":true})), false),
            (false, Err("failed".to_owned()), true),
            (false, Ok(json!({"cancelled":false})), true),
            (false, Ok(json!({"cancelled":"true"})), true),
            (false, Ok(json!({"cancelled":true,"error":"ambiguous"})), true),
            (false, Ok(json!({})), true),
            (false, Ok(Value::Null), true),
            (true, Ok(json!({"cancelled":true})), true),
        ] {
            let mut active = Control {
                paused: true, review: test.review(), return_pending: true, ..Control::default()
            };
            assert!(!test.running(active));
            let unconfirmed = Cell::new(false);
            let mut phases = vec![];
            let result = ask_test_loot("1-2-3", json!({"action":"sale","phase":"loot_confirm"}),
                &unconfirmed, |request| {
                    assert_eq!(request["testId"], "1-2-3");
                    phases.push(request["phase"].as_str().unwrap().to_owned());
                    match request["phase"].as_str() {
                        Some("loot_confirm") => {
                            unconfirmed.set(attempted);
                            Err("expired".into())
                        }
                        Some("loot_cancel") => cancellation.clone(),
                        _ => panic!("unexpected step: {request}"),
                    }
                });
            let error = result.unwrap_err();
            assert_eq!(error, if blocked && !attempted {
                "expired · O cancelamento do loot não foi confirmado."
            } else { "expired" });
            test.finish(&mut active, unconfirmed.get());
            assert_eq!(active.paused, blocked);
            assert_eq!(active.review, blocked.then_some(Review::Sale));
            if attempted {
                assert_eq!(phases, ["loot_confirm"]);
            } else {
                assert_eq!(phases, ["loot_confirm", "loot_cancel"]);
            }
        }
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn loot_test_checks_the_whole_batch_before_any_confirmation() {
        for bad in [json!(1.5), json!(-1), json!("1"), Value::Null] {
            assert!(loot_test_preview(&bad, 2).is_err());
        }
        assert!(loot_test_preview(&json!(1), 11).is_err());
        for (count, cap, sell) in [(0, 2, false), (2, 0, false), (3, 2, false), (2, 2, true)] {
            let mut clicked = false;
            let mut left = false;
            let result = run_sales(Sales { loot: true, ..Sales::default() }, false,
                &Cell::new(false), |request| match request["phase"].as_str() {
                    None if request["action"] == "open" => Ok(json!({"opened":true})),
                    None if request["action"] == "leave" => { left = true; Ok(json!({})) }
                    Some("sell_tab" | "loot_tab") => Ok(json!({})),
                    Some("loot_prepare") => {
                        if let Some(preview) = loot_test_preview(&json!(count), cap)? {
                            return Ok(preview);
                        }
                        clicked = true;
                        Ok(json!({"count":count}))
                    }
                    Some("loot_confirm") if clicked && sell => Ok(json!({})),
                    Some("loot_result") if clicked && sell =>
                        Ok(json!({"message":"Loot vendido","quantity":count})),
                    _ => panic!("Etapa inesperada: {request}"),
                }).unwrap();
            assert_eq!(clicked, sell);
            assert_eq!(result.toast.is_some(), sell);
            assert!(left);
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
        control.finished(
            control,
            due,
            Job::Refill,
            Some(Routine::Purchase),
            true,
            false,
        );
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
            sales: Sales {
                loot: true,
                ..Sales::default()
            },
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

        assert!(temporary_market_block(SCREEN_PANEL));
        assert!(temporary_market_block(SCREEN_COVERED));
        assert!(!temporary_market_block(&format!(
            "{SCREEN_PANEL} · Falha ao voltar ao jogo: retorno não confirmado"
        )));
        assert!(!temporary_market_block(&format!(
            "{SCREEN_COVERED} · Falha ao voltar ao jogo: retorno não confirmado"
        )));
        let started = control;
        let failed_at = now + 30;
        control.finished(
            started,
            failed_at,
            Job::Sale,
            Some(Routine::Sale),
            false,
            temporary_market_block(SCREEN_PANEL),
        );
        assert_eq!(
            control.scheduled(failed_at + AUTO_RETRY_DELAY - 1),
            Some(Job::Refill)
        );
        assert_eq!(control.sale_due, Some(failed_at + AUTO_RETRY_DELAY));
        control.finished(
            started,
            failed_at,
            Job::Sale,
            Some(Routine::Sale),
            true,
            true,
        );
        assert!(!control.runs_sales() && control.paused);
        assert_eq!(control.review, Some(Review::Sale));
        assert_eq!(control.scheduled(failed_at + AUTO_RETRY_DELAY), None);

        let mut disabled = both;
        disabled.set_auto(Routine::Purchase, false, now).unwrap();
        disabled.finished(both, now, Job::Refill, Some(Routine::Purchase), false, true);
        assert!(!disabled.enabled && disabled.purchase_due.is_none());
    }

    #[test]
    fn persistent_panel_defers_purchase_and_sale_without_clicking_or_repeating() {
        let now = 100;
        for (items, job, routine, review) in [
            (json!([]), Job::Sale, Routine::Sale, Review::Sale),
            (
                json!(["Reviver"]),
                Job::Refill,
                Routine::Purchase,
                Review::Purchase,
            ),
        ] {
            let mut requests = 0;
            let mut clicks = 0;
            let mut resume = Value::Null;
            let error = open_shop(
                json!({"action":"open", "items":items}),
                &mut resume,
                None,
                |_, _| panic!("origin must not be changed before the market is reachable"),
                |_| panic!("the market was never opened"),
                |request| {
                    requests += 1;
                    assert_eq!(request["action"], "open");
                    assert_eq!(request["items"], items);
                    assert_eq!(request["desktop"], "locate");
                    Err(SCREEN_PANEL.to_owned())
                },
                |_| {
                    clicks += 1;
                    Ok(())
                },
            )
            .unwrap_err();
            assert_eq!((requests, clicks), (1, 0));
            assert!(resume.is_null());
            let mut control = Control {
                enabled: routine == Routine::Purchase,
                purchase_due: (routine == Routine::Purchase).then_some(now),
                sales: Sales {
                    pokemon: routine == Routine::Sale,
                    ..Sales::default()
                },
                sales_enabled: Some(routine == Routine::Sale),
                sale_due: (routine == Routine::Sale).then_some(now),
                ..Control::default()
            };
            let before = control;
            control.finished(
                before,
                now,
                job,
                Some(routine),
                false,
                temporary_market_block(&error),
            );
            let due = if routine == Routine::Sale {
                control.sale_due
            } else {
                control.purchase_due
            };
            assert_eq!(due, Some(now + AUTO_RETRY_DELAY));
            assert_eq!(control.scheduled(now), None);
            assert!(!control.paused && control.review.is_none());
            control.finished(before, now, job, Some(routine), true, true);
            assert!(control.paused);
            assert_eq!(control.review, Some(review));
            assert_eq!(control.scheduled(now + AUTO_RETRY_DELAY), None);
        }
    }

    #[test]
    fn offline_wake_preserves_both_due_routines_for_serial_admission() {
        let now = 200;
        let mut control = Control {
            enabled: true,
            purchase_due: Some(now - 3),
            sales: Sales {
                pokemon: true,
                ..Sales::default()
            },
            sales_enabled: Some(true),
            sale_due: Some(now - 2),
            ..Control::default()
        };
        let started = control;
        let waiting = control.queued_for_return(now).unwrap();
        assert_eq!(waiting, Routine::Sale);
        let _ = control.note_queue_transition(Some(waiting));
        control.reconnect(now);
        assert_eq!(control.sale_due, Some(now - 2));
        assert_eq!(control.purchase_due, Some(now - 3));

        let first = control.scheduled(now).unwrap();
        assert_eq!(first, Job::Sale);
        assert_eq!(control.admit(first, now), Some(Routine::Purchase));
        control.finished(started, now, first, None, false, false);
        assert_eq!(control.scheduled(now), Some(Job::Refill));
        assert_eq!(control.purchase_due, Some(now - 3));
    }

    #[test]
    #[cfg(feature = "toolbar")]
    fn parked_schedule_uses_only_the_enabled_current_visit() {
        let dir = std::env::temp_dir().join(format!(
            "pokehub-parked-schedule-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let settings_path = dir.join("offline-auto.json");
        let write_settings = |first_enabled| {
            std::fs::write(
                &settings_path,
                serde_json::to_vec(&json!({
                    "enabled": [first_enabled, false, false, false],
                    "away": true,
                    "visit": 7
                }))
                .unwrap(),
            )
            .unwrap();
        };
        write_settings(true);
        chrome_restock_offline::write_account_state(
            &dir,
            1,
            &chrome_restock_offline::AccountState {
                visit: 7,
                character: "Fixture".into(),
                ticket: "0123456789abcdef0123456789abcdef".into(),
                phase: chrome_restock_offline::Phase::Parked,
                purchase_due: None,
                sale_due: None,
                park_attempts: 1,
                park_sent_at_ms: None,
            },
        )
        .unwrap();
        let controls = BTreeMap::from([(
            "Fixture".to_owned(),
            Control {
                enabled: true,
                sales: Sales {
                    pokemon: true,
                    ..Sales::default()
                },
                sales_enabled: Some(true),
                purchase_due: Some(108),
                sale_due: Some(252),
                ..Control::default()
            },
        )]);
        let controls_path = dir.join("identidades.json");
        std::fs::write(&controls_path, serde_json::to_vec(&controls).unwrap()).unwrap();
        let original_controls = std::fs::read(&controls_path).unwrap();
        let status = Status {
            purchase_next: Some(100),
            sale_next: Some(200),
            ..Status::default()
        };

        let (control, schedule) = load_parked_schedule(&dir, 1, &status).unwrap();
        assert!(control.enabled && control.runs_sales());
        assert!(!schedule.connected);
        assert_eq!(schedule.purchase_next, Some(108));
        assert_eq!(schedule.sale_next, Some(252));
        assert_eq!(load_control(&dir, 1, &status).unwrap(), Control::default());
        assert_eq!(std::fs::read(&controls_path).unwrap(), original_controls);
        assert!(load_parked_schedule(&dir, 2, &status).is_none());
        assert!(load_parked_schedule(&dir, 0, &status).is_none());
        assert!(load_parked_schedule(
            &dir,
            1,
            &Status {
                connected: true,
                ..status.clone()
            }
        )
        .is_none());

        write_settings(false);
        assert!(load_parked_schedule(&dir, 1, &status).is_none());
        write_settings(true);
        std::fs::write(
            dir.join("conta-1-offline.json"),
            br#"{"visit":7,"character":"Fixture","ticket":"invalid","phase":"parked"}"#,
        )
        .unwrap();
        assert!(load_parked_schedule(&dir, 1, &status).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn manual_wake_ignores_an_offline_heartbeat_while_the_same_character_is_live() {
        use super::*;

        let state = chrome_restock_offline::AccountState {
            visit: 1,
            character: "Fixture".into(),
            ticket: "0123456789abcdef0123456789abcdef".into(),
            phase: chrome_restock_offline::Phase::ManualOnline,
            purchase_due: None,
            sale_due: None,
            park_attempts: 0,
            park_sent_at_ms: None,
        };

        assert!(!should_repark_manual_online(&state, true, Some("Fixture")));
        assert!(should_repark_manual_online(&state, true, None));
        assert!(should_repark_manual_online(&state, true, Some("Other")));
        assert!(!should_repark_manual_online(&state, false, None));
    }

    #[test]
    fn a_safe_auto_failure_releases_the_other_auto_but_review_stays_blocked() {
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
        let mut safe_failure = both;
        safe_failure.return_pending = true;
        safe_failure.confirm_return();
        safe_failure.finished(both, now + 30, Job::Sale, Some(Routine::Sale), false, true);
        assert!(safe_failure.enabled && safe_failure.runs_sales() && !safe_failure.paused);
        assert_eq!(safe_failure.scheduled(now + 30), Some(Job::Refill));
        assert_eq!(safe_failure.sale_due, Some(now + 30 + AUTO_RETRY_DELAY));

        let mut uncertain = both;
        uncertain.return_pending = true;
        uncertain.queue_waiting = Some(Routine::Purchase);
        uncertain.finished(both, now + 30, Job::Sale, Some(Routine::Sale), true, false);
        assert_eq!(uncertain.review, Some(Review::Sale));
        assert!(uncertain.paused && uncertain.return_pending);
        assert_eq!(uncertain.scheduled(now + 30), None);
        uncertain.confirm_return();
        assert_eq!(uncertain.review, Some(Review::Sale));
        assert!(uncertain.paused);
        assert_eq!(uncertain.scheduled(now + 30), None);
        assert!(Job::SalePreview.requires_hunt_return());
        uncertain.finished(uncertain, now + 31, Job::SalePreview, None, false, false);
        assert!(!uncertain.paused);
        assert_eq!(uncertain.review, None);
        assert_eq!(uncertain.purchase_due, Some(now));
        assert_eq!(uncertain.scheduled(now + 31), Some(Job::Refill));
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
            let sale = control.scheduled(100).unwrap();
            assert_eq!(sale, Job::Sale);
            control.finished(*control, 110, sale, None, false, false);
            let purchase = control.scheduled(110).unwrap();
            assert_eq!(purchase, Job::Refill);
            control.finished(*control, 110, purchase, None, false, false);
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
    fn scheduled_auto_prioritizes_sale_when_both_are_due() {
        let make_control = |purchase_due, sale_due| Control {
            enabled: true,
            sales: Sales {
                loot: true,
                ..Sales::default()
            },
            sales_enabled: Some(true),
            purchase_due: Some(purchase_due),
            sale_due: Some(sale_due),
            ..Control::default()
        };

        for (purchase, sale) in [(100, 100), (100, 101), (101, 100), (100, 130)] {
            let control = make_control(purchase, sale);
            assert_eq!(control.scheduled(140), Some(Job::Sale));
            assert_eq!(control.queued_for_return(140), Some(Routine::Sale));
        }
        assert_eq!(make_control(100, 130).scheduled(100), Some(Job::Refill));
        assert_eq!(make_control(130, 100).scheduled(100), Some(Job::Sale));
        assert_eq!(make_control(130, 130).scheduled(100), None);
    }

    #[test]
    fn auto_handoff_keeps_the_other_due_until_return_and_claims_it_once() {
        for (purchase_due, sale_due, first, waiting, waiting_routine) in [
            (100, 130, Job::Refill, Job::Sale, Routine::Sale),
            (130, 100, Job::Sale, Job::Refill, Routine::Purchase),
        ] {
            let started = Control {
                enabled: true,
                sales: Sales {
                    loot: true,
                    ..Sales::default()
                },
                sales_enabled: Some(true),
                purchase_due: Some(purchase_due),
                sale_due: Some(sale_due),
                ..Control::default()
            };
            assert_eq!(started.scheduled(100), Some(first));

            let mut control = started;
            control.return_pending = true;
            control.return_activity = Some(ActivityKind::Fish);
            let failed_routine = match first {
                Job::Sale => Routine::Sale,
                Job::Refill => Routine::Purchase,
                _ => unreachable!(),
            };
            control.finished(started, 160, first, Some(failed_routine), false, false);
            assert!(!control.paused && control.review.is_none());
            assert_eq!(control.scheduled(160), None);
            let waiting_due = if waiting == Job::Sale {
                control.sale_due
            } else {
                control.purchase_due
            };
            assert_eq!(waiting_due, Some(130));
            assert_eq!(
                control.note_queue_transition(control.queued_during(started, first, 160)),
                Some(waiting_routine)
            );

            let mut control: Control =
                serde_json::from_value(serde_json::to_value(control).unwrap()).unwrap();
            control.reconnect(200);
            assert_eq!(control.return_activity, Some(ActivityKind::Fish));
            assert_eq!(
                if waiting == Job::Sale {
                    control.sale_due
                } else {
                    control.purchase_due
                },
                Some(130)
            );
            assert_eq!(control.scheduled(200), None);

            control.confirm_return();
            assert_eq!(control.scheduled(200), Some(waiting));
            assert_eq!(control.admit(waiting, 200), None);
            control.finished(control, 200, waiting, None, false, false);
            assert_eq!(control.scheduled(200), None);
            assert_eq!(control.queue_waiting, None);
        }
    }

    #[test]
    fn initial_wait_stall_is_distinct_from_a_reopen_or_other_market_failure() {
        for (initial, phase, error, expected) in [
            (true, "wait", GAME_LOAD_STALLED, true),
            (false, "wait", GAME_LOAD_STALLED, false),
            (true, "locate", GAME_LOAD_STALLED, false),
            (true, "wait", "game_load_stalled: timeout", false),
        ] {
            let mut stalled = false;
            let mut resume = Value::Null;
            let mut actions = Vec::new();
            let result = open_shop(
                json!({"action":"open","items":[]}),
                &mut resume,
                initial.then_some(&mut stalled),
                |_, _| Ok(()),
                |_| panic!("no completed return"),
                |request| {
                    actions.push(request["desktop"].clone());
                    if request["desktop"] == phase {
                        Err(error.to_owned())
                    } else {
                        assert_eq!(request["desktop"], "locate");
                        Ok(json!({"opened":false}))
                    }
                },
                |_| panic!("no clicks"),
            );
            let reason = result.unwrap_err();
            if !initial {
                assert!(temporary_market_block(&reason), "a stall before sale must defer the Auto");
                assert_eq!(reason, MARKET_UNAVAILABLE);
            }
            assert_eq!(stalled, expected);
            assert_eq!(actions.len(), if phase == "wait" { 2 } else { 1 });
        }
    }

    #[test]
    fn stalled_inspection_requests_one_reload_and_rebind_only_checks_the_return() {
        let root = env::temp_dir().join(format!(
            "pokehub-stalled-{}-{}",
            std::process::id(),
            UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        let dir = root.join("automacao");
        fs::create_dir_all(&dir).unwrap();
        let run = |token: &str, manual: Option<Job>, responses: Vec<Result<Value, &str>>| {
            let identity = Mutex::new(LiveIdentity {
                revision: 1,
                profile: AccountIdentity::from_frame(json!({
                    "type":IDENTITY_TYPE, "character":"fixture", "email":null,
                    "href":"https://pokeafk.io/", "token":token
                })),
                manual,
                ..Default::default()
            });
            let (sender, replies) = mpsc::channel();
            let (mut input, output) = std::os::unix::net::UnixStream::pair().unwrap();
            input.set_read_timeout(Some(Duration::from_secs(12))).unwrap();
            let mut bridge = Bridge {
                identity: &identity,
                revision: 0,
                character: String::new(),
                output,
                replies,
                sequence: 0,
                #[cfg(feature = "dev-logs")]
                failure: None,
                #[cfg(feature = "dev-logs")]
                last_stage: None,
                #[cfg(feature = "dev-logs")]
                failure_evidence: None,
            };
            std::thread::scope(|scope| {
                let path = &dir;
                let host = scope.spawn(move || serve_bridge(path, 1, &mut bridge));
                let mut frames = Vec::new();
                for response in responses {
                    let frame = read_frame(&mut input).unwrap();
                    sender.send(Reply {
                        id: frame["id"].as_u64().unwrap(),
                        ok: response.as_ref().ok().cloned(),
                        error: response.err().map(str::to_owned),
                    }).unwrap();
                    frames.push(frame);
                }
                drop(sender);
                host.join().unwrap().unwrap();
                while let Ok(frame) = read_frame(&mut input) {
                    frames.push(frame);
                }
                frames
            })
        };
        let frames = run("old", Some(Job::Inspect), vec![
            Ok(json!({"opened":false})), Err(GAME_LOAD_STALLED),
            // Disconnect instead of responding to the reload.
        ]);
        assert_eq!(frames.len(), 3);
        assert_eq!(frames[0]["request"]["desktop"], "locate");
        assert_eq!(frames[1]["request"]["desktop"], "wait");
        assert_eq!(frames[2]["character"], "fixture");
        assert_eq!(frames[2]["request"], json!({
            "action":"recover_game", "origin":GAME,
            "document_href":"https://pokeafk.io/", "document_token":"old"
        }));
        let failed = load_status(&dir, 1);
        assert!(failed.failed);
        assert_eq!(failed.failure_notice, Some(FailureNotice::Consultation));
        assert_eq!(failed.operation_id, 1);
        let pending = read_controls(&dir).unwrap()["fixture"];
        assert!(pending.return_pending && !pending.enabled && !pending.sales_enabled());
        assert_eq!(pending.return_activity, Some(ActivityKind::Hunt));
        let seat = try_seat_job(&dir).unwrap().unwrap();
        let blocked = run("new", None, vec![Err(HUNT_RETURN_AVAILABLE)]);
        assert_eq!(blocked.len(), 1, "another job owns the seat");
        assert_eq!(run("new", None, vec![Err(AWAY_REPORT_BLOCKING)]).len(), 1);
        drop(seat);
        let frames = run("new", None, vec![
            Err(AWAY_REPORT_BLOCKING),
            Ok(json!({"restored":false})),
            Ok(json!({"restored":true, "activity":"fish", "market_open":false, "return_visible":false})),
        ]);
        assert_eq!(frames.len(), 3);
        assert!(frames.iter().all(|frame| frame["request"]["action"] == "leave"));
        assert_eq!(frames[1]["request"]["desktop"], "after_close");
        assert_eq!(frames[2]["request"]["desktop"], "verify");
        assert_eq!(read_controls(&dir).unwrap()["fixture"], pending);
        let unknown = run("new", None, vec![Err(HUNT_RETURN_AVAILABLE)]);
        assert_eq!(unknown.len(), 1, "legacy pending cannot choose a destination");
        run("new", None, vec![Ok(json!({
            "restored":true, "activity":"hunt", "market_open":false, "return_visible":false
        }))]);
        let target = json!({"name":"hunt","title":"Route A"});
        // The disposable host has no desktop. Like an overlay, it refuses delivery before authorization.
        let blocked = run("new", Some(Job::Inspect), vec![
            Ok(json!({"opened":false})),
            Ok(json!({"return_to":target})),
            Err(SCREEN_PANEL),
            Ok(json!({"advance":"after_close"})),
            Ok(json!({"pointer":{"x":1,"y":1,"width":10,"height":10}})),
            Err(HUNT_RETURN_AVAILABLE),
        ]);
        assert_eq!(blocked.len(), 6);
        assert_eq!(blocked[4]["request"]["desktop"], "after_close");
        assert_eq!(blocked[5]["request"]["desktop"], "verify");
        let pending = read_controls(&dir).unwrap()["fixture"];
        assert_eq!(pending.return_target(), target);
        assert!(pending.return_pending && !pending.hunt_return_attempted);
        let frames = run("new", None, vec![Err(HUNT_RETURN_AVAILABLE), Err(SCREEN_PANEL)]);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0]["request"]["return_to"], target);
        assert_eq!(frames[1]["request"], json!({
            "action":"leave", "origin":GAME, "desktop":"after_close",
            "resume":"hunt", "return_to":target
        }));
        assert_eq!(read_controls(&dir).unwrap()["fixture"], pending);
        // Enabled and due Autos must wait behind the return, never prevent it.
        edit_control(&dir, 1, "fixture", |control| {
            control.prefs.ball_target = 1;
            control.set_auto(Routine::Purchase, true, epoch_seconds())?;
            control.sales.loot = true;
            control.set_auto(Routine::Sale, true, epoch_seconds())?;
            control.queue_waiting = Some(Routine::Purchase);
            Ok(())
        }).unwrap();
        let queued = run("new", None, vec![Err(HUNT_RETURN_AVAILABLE), Err(SCREEN_PANEL)]);
        assert_eq!(queued.len(), 2);
        assert!(queued.iter().all(|frame| frame["request"]["action"] == "leave"));
        assert_eq!(queued[1]["request"]["desktop"], "after_close");
        assert_eq!(queued[1]["request"]["return_to"], target);
        let covered = run("new", None, vec![
            Err(AWAY_REPORT_BLOCKING),
            Ok(json!({"restored":false})),
            Err(SCREEN_PANEL),
        ]);
        assert_eq!(covered.len(), 3, "queued Auto must allow closing the verified away report");
        assert!(covered.iter().all(|frame| frame["request"]["action"] == "leave"));
        assert_eq!(covered[1]["request"]["desktop"], "after_close");
        assert_eq!(covered[1]["request"]["return_to"], target);
        assert_eq!(covered[2]["request"]["desktop"], "verify");
        let waiting = read_controls(&dir).unwrap()["fixture"];
        assert!(waiting.return_pending && !waiting.hunt_return_attempted);
        assert!(waiting.enabled && waiting.runs_sales() && waiting.scheduled(epoch_seconds()).is_none());
        edit_control(&dir, 1, "fixture", |control| { *control = pending; Ok(()) }).unwrap();
        let second = run("new", None, vec![Err(SCREEN_PANEL)]);
        assert_eq!(second[0]["request"]["return_to"], target);
        // Simulate disconnect after authorizing the pointer, before the game confirms it.
        edit_control(&dir, 1, "fixture", |control| control.claim_hunt_return(&target, false)).unwrap();
        let restarted = run("restarted", None, vec![Err(HUNT_RETURN_AVAILABLE)]);
        assert_eq!(restarted.len(), 1, "a lost reply must never dispatch another return");
        assert_eq!(restarted[0]["request"], json!({
            "action":"leave", "origin":GAME, "desktop":"verify", "resume":"hunt", "return_to":target
        }));
        assert!(read_controls(&dir).unwrap()["fixture"].hunt_return_attempted);
        let seat = try_seat_job(&dir).unwrap().unwrap();
        for (activity, pending) in [("fish", true), ("hunt", false)] {
            let frames = run("new", None, vec![Ok(json!({
                "restored":true, "activity":activity, "market_open":false, "return_visible":false
            }))]);
            assert_eq!(frames.len(), 1);
            assert_eq!(frames[0]["request"]["action"], "leave");
            assert_eq!(frames[0]["request"]["desktop"], "verify");
            assert_eq!(frames[0]["request"]["resume"], "hunt");
            assert_eq!(read_controls(&dir).unwrap()["fixture"].return_pending, pending);
        }
        drop(seat);
        let cleared = read_controls(&dir).unwrap()["fixture"];
        assert!(cleared.return_title.is_none() && !cleared.hunt_return_attempted);
        let frames = run("away", Some(Job::Inspect), vec![
            Err(AWAY_REPORT_BLOCKING),
            Err(SCREEN_PANEL),
            Ok(json!({"restored":true, "activity":"hunt", "market_open":false, "return_visible":false})),
        ]);
        assert_eq!(frames.len(), 3);
        assert_eq!(frames[0]["request"]["desktop"], "locate");
        assert_eq!(frames[1]["request"]["desktop"], "locate_after_panel_close");
        assert_eq!(frames[2]["request"]["desktop"], "verify");
        assert!(load_status(&dir, 1).failed, "a blocked Mart remains a failed inspection");
        let now = epoch_seconds();
        edit_control(&dir, 1, "fixture", |control| {
            control.prefs.ball_target = 1;
            control.set_auto(Routine::Purchase, true, now)
        }).unwrap();
        // A spontaneous recovery reuses the same document and bridge, even with no new jobs.
        let frames = run("auto", Some(Job::Refill), vec![
            Ok(json!({"opened":false})), Err(GAME_LOAD_STALLED), Err("game_recovery_refused"),
            Ok(json!({"restored":true, "activity":"hunt", "market_open":false, "return_visible":false})),
        ]);
        assert_eq!(frames.len(), 4);
        assert_eq!(frames[2]["request"]["action"], "recover_game");
        assert_eq!(frames[3]["request"]["action"], "leave");
        assert_eq!(frames[3]["request"]["desktop"], "verify");
        let resumed = read_controls(&dir).unwrap()["fixture"];
        assert!(resumed.enabled && !resumed.sales_enabled() && !resumed.return_pending);
        assert!(resumed.purchase_due.unwrap() >= now + AUTO_RETRY_DELAY);
        assert_eq!(resumed.scheduled(now), None);
        assert_eq!(resumed.scheduled(resumed.purchase_due.unwrap()), Some(Job::Refill));
        edit_control(&dir, 1, "fixture", |control| {
            control.set_auto(Routine::Purchase, false, now)?;
            control.review = Some(Review::Purchase);
            control.paused = true;
            Ok(())
        }).unwrap();
        let frames = run("review", Some(Job::Review(Routine::Purchase)), vec![
            Ok(json!({"opened":false})), Err(GAME_LOAD_STALLED),
        ]);
        assert_eq!(frames.len(), 2);
        assert!(frames.iter().all(|frame| frame["request"]["action"] == "open"));
        let blocked = read_controls(&dir).unwrap()["fixture"];
        assert!(blocked.paused && blocked.return_pending);
        assert_eq!(blocked.review, Some(Review::Purchase));
        let frames = run("review", None, vec![Err(HUNT_RETURN_AVAILABLE)]);
        assert_eq!(frames.len(), 1, "review must remain read-only");
        let frames = run("review", None, vec![Err(AWAY_REPORT_BLOCKING)]);
        assert_eq!(frames.len(), 1, "review cannot dismiss an offline report");
        assert_eq!(read_controls(&dir).unwrap()["fixture"], blocked);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_rejects_a_different_character_session_or_document() {
        let mut live = LiveIdentity::default();
        live.update(AccountIdentity::from_frame(json!({
            "type":IDENTITY_TYPE, "character":"fixture", "email":null,
            "href":"https://pokeafk.io/", "token":"active"
        })).unwrap());
        let status = Status {
            connected: true,
            character: Some("fixture".into()),
            session: Some(live.session()),
            document_href: Some("https://pokeafk.io/".into()),
            document_token: Some("active".into()),
            ..Status::default()
        };
        assert!(live.matches_binding(1, &status));
        assert!(!live.matches_binding(0, &status));
        for stale in [
            Status { character: Some("other".into()), ..status.clone() },
            Status { session: None, ..status.clone() },
            Status { document_token: Some("old".into()), ..status.clone() },
            Status { document_href: None, ..status.clone() },
            Status { connected: false, ..status.clone() },
        ] {
            assert!(!live.matches_binding(1, &stale));
        }
    }

    #[test]
    fn return_proof_cannot_clear_another_activity_or_transaction_review() {
        let mut control = Control {
            return_pending: true,
            return_activity: Some(ActivityKind::Fish),
            paused: true,
            review: Some(Review::Sale),
            ..Control::default()
        };
        for (origin, verified, pending) in [
            (ActivityKind::Hunt, true, true),
            (ActivityKind::Fish, false, true),
            (ActivityKind::Fish, true, false),
        ] {
            let started = control;
            control.finish_return(Job::VerifyReturn, &MarketVisit::default(), Some(origin), verified, 100);
            control.finished(started, 100, Job::VerifyReturn, None, false, false);
            assert_eq!(control.return_pending, pending);
            assert_eq!(control.review, Some(Review::Sale));
            assert!(control.paused);
            assert_eq!(control.scheduled(100), None);
        }
    }

    #[test]
    fn idle_return_checks_require_an_origin_and_respect_backoff_and_other_jobs() {
        let idle = Control {
            return_pending: true,
            return_activity: Some(ActivityKind::Hunt),
            ..Control::default()
        };
        assert!(!idle.return_check_due(100, None, false, false));
        assert!(idle.return_check_due(100, None, false, true));
        assert!(!idle.return_check_due(100, Some(Job::Vote), false, true));
        assert!(idle.return_check_due(100, Some(Job::Inspect), false, false));
        assert!(idle.return_check_due(100, None, true, false));
        assert!(!Control::default().return_check_due(100, None, false, true));

        let auto_due = Control {
            return_pending: true,
            enabled: true,
            purchase_due: Some(100),
            ..Control::default()
        };
        assert!(auto_due.return_check_due(100, None, false, false));
        assert!(!auto_due.return_check_due(99, None, false, true));
    }

    #[test]
    #[cfg(feature = "dev-logs")]
    fn loot_quote_only_releases_an_idle_closed_visit() {
        let visit = MarketVisit { closed: true, ..MarketVisit::default() };
        for (cap, previous, pending) in [
            (0, None, false), (0, Some(ActivityKind::Hunt), true), (1, None, true),
        ] {
            let mut control = Control { return_pending: true, ..Control::default() };
            let job = TestRequest::Loot { cap, expires: epoch_seconds() + 90 }.job();
            control.finish_return(job, &visit, previous, false, 100);
            assert_eq!(control.return_pending, pending);
        }
    }

    #[test]
    fn successful_idle_manual_check_only_holds_a_due_auto() {
        for job in [Job::Inspect, Job::SalePreview] {
            let visit = MarketVisit {
                closed: true,
                ..MarketVisit::default()
            };
            let mut idle = Control {
                return_pending: true,
                ..Control::default()
            };
            assert_eq!(idle.finish_return(job, &visit, None, false, 100), None);
            assert!(!idle.return_pending);

            let mut waiting = Control {
                enabled: true,
                purchase_due: Some(100),
                return_pending: true,
                ..Control::default()
            };
            assert_eq!(
                waiting.finish_return(job, &visit, None, false, 100),
                Some(Routine::Purchase)
            );
            assert!(waiting.return_pending);
            assert_eq!(waiting.return_activity, Some(ActivityKind::Hunt));
            assert_eq!(waiting.scheduled(100), None);
        }
    }

    #[test]
    fn disabling_a_waiting_auto_removes_its_due_and_wait_marker() {
        let mut control = Control {
            enabled: true,
            purchase_due: Some(100),
            queue_waiting: Some(Routine::Purchase),
            return_pending: true,
            ..Control::default()
        };
        control.set_auto(Routine::Purchase, false, 120).unwrap();
        assert_eq!(control.purchase_due, None);
        assert_eq!(control.queue_waiting, None);
        assert!(!control.return_check_due(120, None, false, true));
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn hunt_offer_has_a_fixed_return_diagnostic() {
        assert_eq!(screen_failure(HUNT_RETURN_AVAILABLE), Some("O jogo ainda oferece o retorno à Hunt"));
        assert_eq!(screen_failure("hunt_return_available: Route A"), None);
        assert_eq!(screen_failure("shop_return_report_open"), Some("Relatório ou aviso sobre o retorno"));
        assert_eq!(screen_failure("shop_return_control_moved"), Some("Controle de retorno mudou de posição"));
        assert_eq!(screen_failure("shop_return_interrupted: Route A"), None);
    }

    #[test]
    fn return_probe_requires_exact_activity_and_a_closed_market() {
        let good = json!({
            "restored": true,
            "activity": "fish",
            "market_open": false,
            "return_visible": false
        });
        let mut requests = Vec::new();
        assert!(
            verify_return_activity(ActivityKind::Fish, Value::Null, |request| {
                requests.push(request);
                Ok(good.clone())
            })
            .is_ok()
        );
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0]["desktop"], "verify");
        assert_eq!(requests[0]["resume"], "fish");
        assert_eq!(requests[0]["return_to"], Value::Null);

        for response in [
            json!({"restored": true, "activity": "hunt", "market_open": false, "return_visible": false}),
            json!({"restored": true, "activity": "fish", "market_open": true, "return_visible": false}),
            json!({"restored": true, "activity": "fish", "market_open": false, "return_visible": true}),
            json!({"restored": true, "activity": "fish", "market_open": false, "return_visible": false, "extra": 1}),
        ] {
            assert!(
                verify_return_activity(ActivityKind::Fish, Value::Null, |_| {
                    Ok(response.clone())
                })
                .is_err()
            );
        }
    }

    #[test]
    fn closing_the_market_without_an_active_origin_is_not_return_proof() {
        let mut phases = Vec::new();
        let returned = leave_shop(
            json!({"action":"leave", "desktop":"locate", "resume":null, "return_to":null}),
            |request| {
                let phase = request["desktop"].as_str().unwrap().to_owned();
                phases.push(phase.clone());
                match phase.as_str() {
                    "locate" => Ok(json!({"advance":"after_close"})),
                    "after_close" => Ok(json!({"restored":true})),
                    _ => unreachable!(),
                }
            },
            |_| panic!("Idle return proof must not click a game control"),
        )
        .unwrap();
        assert!(!returned);
        assert_eq!(phases, ["locate", "after_close"]);
    }

    #[test]
    fn same_character_busy_guard_does_not_block_another_identity() {
        let dir = env::temp_dir().join(format!(
            "pokeafk-queue-identity-{}-{}",
            std::process::id(),
            UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let status = Status {
            busy: true,
            character: Some("Treinador A".into()),
            ..Status::default()
        };
        atomic_write(&status_file(&dir, 1), &status).unwrap();
        assert!(identity_busy(&dir, "Treinador A"));
        assert!(!identity_busy(&dir, "Treinador B"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn seat_job_lock_is_process_wide_nonblocking_and_released() {
        const CHILD_DIR: &str = "POKEHUB_SEAT_LOCK_TEST_DIR";
        if let Some(path) = env::var_os(CHILD_DIR) {
            let acquired = try_seat_job(Path::new(&path)).unwrap();
            assert_eq!(
                acquired.is_some(),
                env::var_os("POKEHUB_SEAT_LOCK_TEST_EXPECTS_AVAILABLE").is_some()
            );
            return;
        }

        let dir = env::temp_dir().join(format!(
            "pokeafk-seat-lock-{}-{}",
            std::process::id(),
            UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let due = Control {
            enabled: true,
            sales: Sales {
                loot: true,
                ..Sales::default()
            },
            sales_enabled: Some(true),
            purchase_due: Some(130),
            sale_due: Some(100),
            ..Control::default()
        };
        let guard = try_seat_job(&dir).unwrap().unwrap();
        let child = std::process::Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "chrome_restock::tests::seat_job_lock_is_process_wide_nonblocking_and_released",
            ])
            .env(CHILD_DIR, &dir)
            .status()
            .unwrap();
        assert!(child.success());
        assert_eq!(due.scheduled(200), Some(Job::Sale));
        assert_eq!(due.sale_due, Some(100));
        assert_eq!(due.purchase_due, Some(130));
        drop(guard);

        let child = std::process::Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "chrome_restock::tests::seat_job_lock_is_process_wide_nonblocking_and_released",
            ])
            .env(CHILD_DIR, &dir)
            .env("POKEHUB_SEAT_LOCK_TEST_EXPECTS_AVAILABLE", "1")
            .status()
            .unwrap();
        assert!(child.success());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn queue_wait_emits_one_sanitized_info_event_per_transition() {
        let dir = env::temp_dir().join(format!(
            "pokeafk-queue-log-{}-{}",
            std::process::id(),
            UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let mut control = Control::default();
        let notice = control.note_queue_transition(Some(Routine::Sale));
        assert_eq!(notice, Some(Routine::Sale));
        if let Some(waiting) = notice {
            log_queue_wait(&dir, 1, waiting, true, None);
        }
        assert_eq!(control.note_queue_transition(Some(Routine::Sale)), None);

        let lines: Vec<Value> = fs::read_to_string(dir.join("atividade/eventos.jsonl"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["level"], "info");
        assert_eq!(lines[0]["event"], "automacao.fila");
        assert!(
            lines[0]["message"]
                .as_str()
                .unwrap()
                .contains("Vendas na fila")
        );
        assert!(lines[0].get("character").is_none());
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
        assert_eq!(control.scheduled(now + hour * 3), Some(Job::Sale));
        control.finished(control, now + hour * 3, Job::Sale, None, false, false);
        assert_eq!(control.scheduled(now + hour * 3), Some(Job::Refill));
        control.finished(control, now + hour * 3, Job::Refill, None, false, false);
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
                "close_mart" | "pc_locate" | "pc_closed" | "pc_cleanup" | "pc_collection"
                | "sell_tab" | "pokemon_confirm" | "loot_tab" | "loot_confirm" => Ok(json!({})),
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
        let result = run_job(Job::Sale, |stage| {
            assert!(matches!(stage, CycleStage::Sales));
            let result = run_sales(control.sales, false, &Cell::new(false), &mut ask)?;
            toasts.extend(result.toast);
            Ok(result.message)
        });
        assert_eq!(
            result.as_deref(),
            Ok("Protegido · Pokémon vendido · Loot vendido")
        );
        assert_eq!(
            toasts
                .iter()
                .map(|toast| toast.title.as_str())
                .collect::<Vec<_>>(),
            ["Venda concluída"]
        );
        let bought = run_job(Job::Refill, |stage| {
            assert!(matches!(stage, CycleStage::Purchase));
            let outcome = run_cycle(control.prefs, true, &mut ask, || true, |_| {})?;
            toasts.extend(outcome.toast);
            Ok(outcome.message)
        });
        assert_eq!(bought.as_deref(), Ok("Poké Ball: +1 → 2 (meta 2, ₽5)"));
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

        let result = run_job(Job::Sale, |stage| match stage {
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
        for job in [Job::Inspect, Job::TestPurchase, Job::SalePreview, Job::Review(Routine::Purchase), Job::Review(Routine::Sale)] {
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
                    Some(
                        "close_mart" | "pc_locate" | "pc_closed" | "pc_cleanup" | "pc_collection",
                    ) => Ok(json!({})),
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
            assert!(!result.completed_sale);
            assert_eq!(requests.len(), 8);
            assert_eq!(requests[0]["action"], "open");
            assert_eq!(requests[1]["phase"], "close_mart");
            assert_eq!(requests[2]["phase"], "pc_locate");
            assert_eq!(
                requests[3]["settings"]["minimum_iv"],
                json!([90, 87, null, null, null])
            );
            assert_eq!(requests[4]["phase"], "pokemon_preview");
            assert_eq!(
                requests[7]["action"],
                if mart_was_open { "reopen" } else { "leave" }
            );
            assert_eq!(
                result.message,
                "Abra T1 94% protegido · 12 Pokémon elegíveis"
            );
            assert!(result.toast.is_none());
        }
    }

    #[test]
    fn only_a_complete_recorded_sale_unlocks_purchase_setup() {
        for (count, quantity, partial, saved, unlock) in [
            (0, 0, false, true, false),
            (4, 2, true, true, false),
            (4, 0, false, true, false),
            (4, 4, false, false, false),
            (4, 4, false, true, true),
        ] {
            let sale = run_sales(
                Sales { loot: true, ..Sales::default() }, false, &Cell::new(false),
                |request| match request["phase"].as_str() {
                    None if request["action"] == "open" => Ok(json!({"opened":false})),
                    Some("sell_tab" | "loot_tab" | "loot_confirm") => Ok(json!({})),
                    Some("loot_prepare") => Ok(json!({"count":count})),
                    Some("loot_result") => Ok(json!({"message":"fixture","quantity":quantity,"partial":partial})),
                    _ => panic!("unexpected request: {request}"),
                },
            ).unwrap().finish_trade(saved, &mut None).unwrap();
            assert_eq!(sale.completed_sale, unlock);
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
        assert!(result.completed_sale);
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
            &dir,
            1,
            "pc_collection",
            &json!({"in_pc":[2, 3], "sold_without_details":[0, 1, 2, 3, 4]}),
        )
        .unwrap();
        save_sale(
            &dir,
            2,
            "pc_collection",
            &json!({"in_pc":[0, 0], "sold_without_details":[1, 0]}),
        )
        .unwrap();
        save_sale(
            &dir,
            2,
            "pc_collection",
            &json!({"sold_without_details":[0, 1, 2]}),
        )
        .unwrap();
        for (account, expected) in [(1, vec![(2, 1), (3, 2), (4, 3), (5, 4)]), (2, vec![(1, 1)])] {
            let mut rows = chrome_dashboard::read(&dir, account).unwrap().orders;
            rows.reverse();
            let counts = rows
                .iter()
                .map(|row| {
                    assert_eq!(row.kind, "venda_tier");
                    assert!(row.receipt.is_none() && row.amount.is_none() && row.iv.is_none());
                    (row.pokemon.as_ref().unwrap().tier, row.quantity)
                })
                .collect::<Vec<_>>();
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

    #[test]
    fn saves_loot_breakdowns_inside_one_sqlite_sale_and_discards_incomplete_lines() {
        let dir = env::temp_dir().join(format!("pokehub-loot-history-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        save_sale(
            &dir,
            1,
            "loot_result",
            &json!({"quantity":20, "amount":6000,
                "lines":[{"name":"Pedra do trovão", "quantity":20}]}),
        )
        .unwrap();
        save_sale(
            &dir,
            1,
            "loot_result",
            &json!({"quantity":20, "amount":8800,
                "lines":[{"name":"Pedra do trovão", "quantity":19},
                    {"name":"Pepita", "quantity":1}]}),
        )
        .unwrap();
        save_sale(
            &dir,
            1,
            "loot_result",
            &json!({"quantity":20, "amount":4200,
                "lines":[{"name":"Pedra do trovão", "quantity":19}]}),
        )
        .unwrap();

        let orders = chrome_dashboard::read(&dir, 1).unwrap().orders;
        assert_eq!(orders.len(), 3);
        assert_eq!(orders.iter().map(|row| row.quantity).sum::<u32>(), 60);
        assert_eq!(
            orders.iter().map(|row| row.amount.unwrap()).sum::<u64>(),
            19_000
        );
        let individual = orders.iter().find(|row| row.amount == Some(6_000)).unwrap();
        assert_eq!(individual.name, "Loot");
        assert_eq!(
            individual.receipt.as_ref().unwrap().lines[0].name,
            "Pedra do trovão"
        );
        assert_eq!(individual.receipt.as_ref().unwrap().lines[0].price, None);
        let mixed = orders.iter().find(|row| row.amount == Some(8_800)).unwrap();
        assert_eq!(mixed.receipt.as_ref().unwrap().lines.len(), 2);
        let incomplete = orders.iter().find(|row| row.amount == Some(4_200)).unwrap();
        assert_eq!(incomplete.quantity, 20);
        assert!(incomplete.receipt.is_none());

        let reopened = chrome_dashboard::read(&dir, 1).unwrap().orders;
        assert_eq!(reopened.len(), 3);
        assert_eq!(reopened.iter().map(|row| row.quantity).sum::<u32>(), 60);
        assert_eq!(
            reopened.iter().map(|row| row.amount.unwrap()).sum::<u64>(),
            19_000
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}
