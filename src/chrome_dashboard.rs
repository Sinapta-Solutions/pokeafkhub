use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[path = "chrome_history.rs"]
mod history;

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

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpeciesHistory {
    pub name: String,
    pub seen: u64,
    pub caught: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SummaryObservation {
    pub(crate) character: String,
    pub(crate) document_token: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SummaryReading<T> {
    Missing,
    Unavailable,
    Value(T),
}

impl<T> Default for SummaryReading<T> {
    fn default() -> Self {
        Self::Missing
    }
}

impl<T> SummaryReading<T> {
    fn is_missing(&self) -> bool {
        matches!(self, Self::Missing)
    }

    fn value(&self) -> Option<&T> {
        match self {
            Self::Value(value) => Some(value),
            Self::Missing | Self::Unavailable => None,
        }
    }
}

impl<T: Serialize> Serialize for SummaryReading<T> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Self::Missing | Self::Unavailable => serializer.serialize_none(),
            Self::Value(value) => value.serialize(serializer),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for SummaryReading<T> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Ok(Option::<T>::deserialize(deserializer)?.map_or(Self::Unavailable, Self::Value))
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MissingCalculator {
    character: String,
    document_token: String,
    #[serde(default)]
    observed_at: u64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Telemetry {
    pub effects: Vec<Effect>,
    pub boosts: Vec<Boost>,
    pub hunt: Option<Hunt>,
    pub hunt_target: Option<HuntTarget>,
    #[serde(default, skip_serializing_if = "SummaryReading::is_missing")]
    pub(crate) species_history: SummaryReading<SpeciesHistory>,
    #[serde(default, skip_serializing_if = "SummaryReading::is_missing")]
    pub(crate) pc_counts: SummaryReading<[u64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) species_history_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pc_counts_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) observation: Option<SummaryObservation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_calculator: Option<MissingCalculator>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) collection_missing_calculator: Option<bool>,
    pub effects_at: Option<u64>,
    pub hunt_at: Option<u64>,
    pub hunt_target_at: Option<u64>,
}

impl Telemetry {
    pub(crate) fn valid(&self) -> bool {
        const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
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
            && self.species_history.value().is_none_or(|history| {
                !history.name.trim().is_empty()
                    && valid_text(&history.name, 80)
                    && history.seen <= MAX_SAFE_INTEGER
                    && history.caught <= MAX_SAFE_INTEGER
                    && self
                        .hunt_target
                        .as_ref()
                        .is_some_and(|target| target.name == history.name)
            })
            && self.pc_counts.value().is_none_or(|counts| {
                counts.iter().all(|count| *count <= MAX_SAFE_INTEGER)
            })
            && self.missing_calculator.as_ref().is_none_or(|reading| {
                !reading.character.trim().is_empty()
                    && valid_text(&reading.character, 80)
                    && (1..=128).contains(&reading.document_token.len())
                    && reading.document_token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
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
    pub species_history: Option<SpeciesHistory>,
    pub(crate) species_history_at: Option<u64>,
    pub(crate) pc_counts: Option<[u64; 2]>,
    pub(crate) pc_counts_at: Option<u64>,
    pub(crate) pc_counts_read: bool,
    pub(crate) observation: Option<SummaryObservation>,
    pub(crate) legacy_pc_character: Option<String>,
    pub(crate) hunt_target: Option<HuntTarget>,
    pub(crate) hunt_target_at: Option<u64>,
    pub orders: Vec<OrderEntry>,
    pub effects: Vec<Effect>,
    pub boosts: Vec<Boost>,
    pub hunt: Option<Hunt>,
    pub effects_at: Option<u64>,
    pub hunt_at: Option<u64>,
    pub missing_calculator: Option<MissingCalculator>,
    pub(crate) parked_offline: bool,
}

#[cfg(feature = "lives-media")]
impl DashboardData {
    pub(crate) fn calculator_missing_for(
        &self,
        dir: &Path,
        account: u8,
        status: &crate::chrome_restock::Status,
        now: u64,
    ) -> bool {
        let Some(reading) = &self.missing_calculator else {
            return false;
        };
        let (Some(session), Some(href)) = (&status.session, &status.document_href) else {
            return false;
        };
        if !status.connected
            || status.character.as_ref() != Some(&reading.character)
            || status.document_token.as_ref() != Some(&reading.document_token)
            || now.checked_sub(reading.observed_at).is_none_or(|age| age >= 90)
        {
            return false;
        }
        let scope = crate::chrome_lives_auto::Scope {
            account,
            character: reading.character.clone(),
            session: session.clone(),
            document_href: href.clone(),
            document_token: reading.document_token.clone(),
        };
        crate::chrome_restock::with_live_document(dir, &scope, || ()).is_some()
    }
}

impl DashboardData {
    fn validate_current_counts(&mut self, dir: &Path, account: u8, now: u64) {
        let legacy = self.in_pc;
        #[cfg(feature = "toolbar")]
        let status = crate::chrome_restock::load_lives_status(dir, account);
        #[cfg(not(feature = "toolbar"))]
        let status = crate::chrome_restock::load_status(dir, account);
        let parked_character = (!status.connected)
            .then(|| crate::chrome_restock::parked_summary_character(dir, account))
            .flatten();
        let character = status
            .character
            .as_ref()
            .filter(|_| status.connected)
            .or(parked_character.as_ref());
        let legacy_matches_character = character
            .is_some_and(|character| self.legacy_pc_character.as_ref() == Some(character));
        let identity_matches = self.observation.as_ref().is_some_and(|observation| {
            if status.connected {
                status.character.as_ref() == Some(&observation.character)
                    && status.document_token.as_ref() == Some(&observation.document_token)
            } else {
                parked_character.as_deref() == Some(observation.character.as_str())
            }
        });
        self.parked_offline = !status.connected && identity_matches;
        if !identity_matches {
            self.effects.clear();
            self.boosts.clear();
            self.hunt = None;
            self.hunt_target = None;
            self.effects_at = None;
            self.hunt_at = None;
            self.hunt_target_at = None;
            self.species_history = None;
            self.species_history_at = None;
            self.pc_counts = None;
            self.pc_counts_at = None;
        }
        #[cfg(all(feature = "toolbar", feature = "lives-media"))]
        let observation = self.observation.as_ref();
        #[cfg(all(feature = "toolbar", feature = "lives-media"))]
        let live_document = status.connected
            && identity_matches
            && observation.zip(status.session.as_ref()).is_some_and(|(observation, session)| {
                let (Some(href), Some(token)) =
                    (status.document_href.as_ref(), status.document_token.as_ref())
                else {
                    return false;
                };
                let scope = crate::chrome_lives_auto::Scope {
                    account,
                    character: observation.character.clone(),
                    session: session.clone(),
                    document_href: href.clone(),
                    document_token: token.clone(),
                };
                crate::chrome_restock::with_live_document(dir, &scope, || ()).is_some()
            });
        #[cfg(not(all(feature = "toolbar", feature = "lives-media")))]
        let live_document = false;

        let current_read = live_document || self.parked_offline;
        let recent = |timestamp: Option<u64>| {
            timestamp
                .and_then(|at| now.checked_sub(at))
                .is_some_and(|age| self.parked_offline || age < 90)
        };
        let history_target_matches = self.species_history.as_ref().is_some_and(|history| {
            self.hunt_target
                .as_ref()
                .is_some_and(|target| target.name == history.name)
                && recent(self.species_history_at)
                && recent(self.hunt_target_at)
        });
        if !current_read || !history_target_matches {
            self.species_history = None;
        }
        let fresh_pc_counts = recent(self.pc_counts_at);
        if !current_read || !fresh_pc_counts {
            self.pc_counts = None;
        }
        let legacy_fallback = !self.pc_counts_read && legacy_matches_character;
        self.in_pc = if current_read && fresh_pc_counts {
            self.pc_counts.or_else(|| legacy_fallback.then_some(legacy).flatten())
        } else {
            legacy_fallback.then_some(legacy).flatten()
        };
    }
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

pub(crate) fn overlay_access(dir: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join("painel-do-hub.lock"))
}

#[cfg(all(feature = "dev-logs", any(feature = "toolbar", test)))]
pub(crate) fn overlay_surface_code(page: Option<&str>, log_open: bool) -> u8 {
    let page = match page {
        Some("resumo") => 1,
        Some("lives") => 2,
        Some("alertas") => 3,
        Some("ajustes") => 4,
        _ => 0,
    };
    page | if log_open { 8 } else { 0 }
}

#[cfg(feature = "dev-logs")]
fn overlay_capture_reason(code: u8) -> &'static str {
    match code {
        1 => "a página Resumo está aberta",
        2 => "a página Lives está aberta",
        3 => "a página Alertas está aberta",
        4 => "a página Ajustes está aberta",
        8 => "o Log dev está aberto",
        9 => "as telas Resumo e Log dev estão abertas",
        10 => "as telas Lives e Log dev estão abertas",
        11 => "as telas Alertas e Log dev estão abertas",
        12 => "as telas Ajustes e Log dev estão abertas",
        _ => "uma tela do Hub está aberta",
    }
}

#[cfg(feature = "dev-logs")]
pub(crate) fn overlay_capture_blocked(file: &File) -> &'static str {
    use std::os::unix::fs::FileExt;

    let mut value = [0];
    let code = file
        .read_exact_at(&mut value, 0)
        .map_or(0, |()| value[0]);
    overlay_capture_reason(code)
}

#[cfg(all(feature = "dev-logs", feature = "toolbar"))]
pub(crate) fn update_overlay_surface(file: &File, code: u8) -> io::Result<()> {
    use std::os::unix::fs::FileExt;

    file.write_all_at(&[code], 0)
}

#[cfg(all(test, feature = "dev-logs"))]
#[test]
fn blocked_capture_names_only_the_mapped_hub_surfaces() {
    assert_eq!(
        overlay_capture_reason(overlay_surface_code(Some("resumo"), false)),
        "a página Resumo está aberta"
    );
    assert_eq!(
        overlay_capture_reason(overlay_surface_code(Some("resumo"), true)),
        "as telas Resumo e Log dev estão abertas"
    );
    assert_eq!(
        overlay_capture_reason(overlay_surface_code(None, true)),
        "o Log dev está aberto"
    );
    assert_eq!(
        overlay_capture_reason(overlay_surface_code(Some("invalid"), false)),
        "uma tela do Hub está aberta"
    );
    assert_eq!(overlay_capture_reason(255), "uma tela do Hub está aberta");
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
    history::begin(dir, account, now())
}

pub(crate) fn record(dir: &Path, account: u8, entry: OrderEntry) -> io::Result<()> {
    record_orders(dir, account, vec![entry])
}

pub(crate) fn record_orders(dir: &Path, account: u8, entries: Vec<OrderEntry>) -> io::Result<()> {
    history::record_orders(dir, account, entries, now())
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
    let status = crate::chrome_restock::load_status(dir, account);
    let character = status.connected.then_some(status.character).flatten();
    write(&path(dir, account, "colecao-personagem.json"), &Option::<String>::None)?;
    write(&path(dir, account, "colecao.json"), &counts)?;
    write(&path(dir, account, "colecao-personagem.json"), &character)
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
    telemetry_from_observation_inner(dir, account, latest, None)
}

pub(crate) fn telemetry_from_observation(
    dir: &Path,
    account: u8,
    latest: Telemetry,
    character: &str,
    document_token: &str,
) -> io::Result<()> {
    telemetry_from_observation_inner(
        dir,
        account,
        latest,
        Some((character, document_token)),
    )
}

fn telemetry_from_observation_inner(
    dir: &Path,
    account: u8,
    latest: Telemetry,
    identity: Option<(&str, &str)>,
) -> io::Result<()> {
    let destination = path(dir, account, "jogo.json");
    let mut current: Telemetry = match fs::read(&destination) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Telemetry::default(),
        Err(error) => return Err(error),
    };
    let observed_at = now();
    let identity_changed = identity.is_none_or(|(character, token)| {
        current.observation.as_ref().is_none_or(|previous| {
            previous.character != character || previous.document_token != token
        })
    });
    // Between battles the HUD may briefly have no opponent. Keep the timestamp
    // unchanged and only expose the reading when its species is on screen.
    let target_changed = latest.hunt_target.as_ref().is_some_and(|target| {
        current.species_history.value().is_some_and(|history| history.name != target.name)
    });
    if identity_changed {
        current.effects.clear();
        current.boosts.clear();
        current.effects_at = None;
        current.hunt = None;
        current.hunt_at = None;
        current.species_history = SummaryReading::Unavailable;
        current.species_history_at = None;
        current.pc_counts = SummaryReading::Missing;
        current.pc_counts_at = None;
        current.observation = None;
        current.hunt_target = None;
        current.hunt_target_at = None;
        current.collection_missing_calculator = None;
        current.missing_calculator = None;
    }
    if target_changed {
        current.species_history = SummaryReading::Unavailable;
        current.species_history_at = None;
    }
    // A locked species sheet is closed before publication. Ordinary HUD ticks
    // must neither clear its warning nor refresh the timestamp of that visit.
    if latest.collection_missing_calculator == Some(true) && identity.is_some() {
        current.collection_missing_calculator = Some(true);
        current.missing_calculator = identity.map(|(character, token)| MissingCalculator {
            character: character.into(),
            document_token: token.into(),
            observed_at,
        });
    } else if identity_changed || latest.collection_missing_calculator == Some(false)
        || !latest.species_history.is_missing() || current.collection_missing_calculator != Some(true)
        || current.missing_calculator.as_ref().is_none_or(|reading| {
            observed_at.checked_sub(reading.observed_at).is_none_or(|age| age >= 90)
        })
    {
        current.collection_missing_calculator = None;
        current.missing_calculator = latest.missing_calculator.map(|mut reading| {
            reading.observed_at = observed_at;
            reading
        });
    }
    if !latest.effects.is_empty() {
        current.effects = latest.effects;
        current.boosts = latest.boosts;
        current.effects_at = Some(observed_at);
    }
    if latest.hunt.is_some() {
        current.hunt = latest.hunt;
        current.hunt_at = Some(observed_at);
    }
    if let Some((character, document_token)) = identity {
        current.observation = Some(SummaryObservation {
            character: character.into(),
            document_token: document_token.into(),
        });
    }
    if identity.is_some() {
        current.hunt_target = latest.hunt_target;
        current.hunt_target_at = current.hunt_target.as_ref().map(|_| observed_at);
    } else if latest.hunt_target.is_some() {
        current.hunt_target = latest.hunt_target;
        current.hunt_target_at = Some(observed_at);
    }
    if current.hunt_target_at.is_some_and(|at| {
        observed_at.checked_sub(at).is_none_or(|age| age >= 90)
    })
    {
        current.hunt_target = None;
        current.hunt_target_at = None;
        current.species_history = SummaryReading::Unavailable;
        current.species_history_at = None;
    }
    match latest.species_history {
        SummaryReading::Missing => {}
        SummaryReading::Unavailable => {
            current.species_history = SummaryReading::Unavailable;
            current.species_history_at = None;
        }
        SummaryReading::Value(history) => {
            current.species_history = SummaryReading::Value(history);
            current.species_history_at = Some(observed_at);
        }
    }
    match latest.pc_counts {
        SummaryReading::Missing => {}
        SummaryReading::Unavailable => {
            current.pc_counts = SummaryReading::Unavailable;
            current.pc_counts_at = None;
        }
        SummaryReading::Value(counts) => {
            current.pc_counts = SummaryReading::Value(counts);
            current.pc_counts_at = Some(observed_at);
        }
    }
    if current.species_history.value().is_some()
        && current
            .species_history_at
            .and_then(|at| observed_at.checked_sub(at))
            .is_none_or(|age| age >= 90)
    {
        current.species_history = SummaryReading::Unavailable;
        current.species_history_at = None;
    }
    if current.pc_counts.value().is_some()
        && current
            .pc_counts_at
            .and_then(|at| observed_at.checked_sub(at))
            .is_none_or(|age| age >= 90)
    {
        current.pc_counts = SummaryReading::Unavailable;
        current.pc_counts_at = None;
    }
    write(&destination, &current)
}

pub(crate) fn invalidate_summary_counts(dir: &Path, account: u8) -> io::Result<()> {
    let Some(mut current) = read_telemetry(dir, account)? else {
        return Ok(());
    };
    current.species_history = SummaryReading::Unavailable;
    current.species_history_at = None;
    current.pc_counts = SummaryReading::Unavailable;
    current.pc_counts_at = None;
    current.observation = None;
    write(&path(dir, account, "jogo.json"), &current)
}

pub(crate) fn invalidate_summary_identity(dir: &Path, account: u8) -> io::Result<()> {
    if let Some(mut current) = read_telemetry(dir, account)? {
        current.effects.clear();
        current.boosts.clear();
        current.hunt = None;
        current.hunt_target = None;
        current.species_history = SummaryReading::Unavailable;
        current.pc_counts = SummaryReading::Unavailable;
        current.species_history_at = None;
        current.pc_counts_at = None;
        current.observation = None;
        current.missing_calculator = None;
        current.collection_missing_calculator = None;
        current.effects_at = None;
        current.hunt_at = None;
        current.hunt_target_at = None;
        write(&path(dir, account, "jogo.json"), &current)?;
    }
    write(&path(dir, account, "colecao-personagem.json"), &Option::<String>::None)?;
    match fs::remove_file(path(dir, account, "colecao.json")) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub(crate) fn reset(dir: &Path, account: u8) -> io::Result<()> {
    history::reset(dir, account, now())
}

#[cfg(test)]
pub(crate) fn read(dir: &Path, account: u8) -> io::Result<DashboardData> {
    read_with_period(dir, account, None)
}

pub(crate) fn read_period(
    dir: &Path,
    account: u8,
    minimum_timestamp: u64,
) -> io::Result<DashboardData> {
    read_with_period(dir, account, Some(minimum_timestamp))
}

fn read_with_period(
    dir: &Path,
    account: u8,
    minimum_timestamp: Option<u64>,
) -> io::Result<DashboardData> {
    let mut data = DashboardData::default();
    let history = history::read(dir, account, minimum_timestamp)?;
    data.elapsed = history.elapsed;
    data.orders = history.orders;
    data.in_pc = read_optional(path(dir, account, "colecao.json"))?;
    data.legacy_pc_character =
        read_optional::<Option<String>>(path(dir, account, "colecao-personagem.json"))?.flatten();
    if let Some(telemetry) = read_telemetry(dir, account)? {
        data.effects = telemetry.effects;
        data.boosts = telemetry.boosts;
        data.missing_calculator = telemetry.missing_calculator;
        data.species_history = telemetry.species_history.value()
            .filter(|history| telemetry.hunt_target.as_ref().is_some_and(|t| t.name == history.name))
            .cloned();
        data.species_history_at = telemetry.species_history_at;
        data.pc_counts = telemetry.pc_counts.value().copied();
        data.pc_counts_at = telemetry.pc_counts_at;
        data.pc_counts_read = !matches!(telemetry.pc_counts, SummaryReading::Missing);
        data.observation = telemetry.observation;
        data.hunt_target = telemetry.hunt_target;
        data.hunt_target_at = telemetry.hunt_target_at;
        // shortcut: session counts are not species history, restore when the historical source is verified.
        data.effects_at = telemetry.effects_at;
        data.hunt_at = telemetry.hunt_at;
    }
    data.validate_current_counts(dir, account, now());
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "lives-media")]
    fn calculator_host(dir: &Path) -> (File, crate::chrome_restock::Status) {
        let host = File::create(dir.join("conta-1.lock")).unwrap();
        host.try_lock().unwrap();
        let mut status = crate::chrome_restock::Status::default();
        status.connected = true;
        status.character = Some("Atlas".into());
        status.session = Some(format!("{}:1", std::process::id()));
        status.document_href = Some("https://pokeafk.io/".into());
        status.document_token = Some("doc-1".into());
        crate::chrome_restock::fixture_write_live_document(dir, 1, &status).unwrap();
        (host, status)
    }

    #[cfg(feature = "lives-media")]
    fn handoff_before_status_update(dir: &Path, status: &crate::chrome_restock::Status) {
        let mut next = status.clone();
        next.document_token = Some("doc-2".into());
        crate::chrome_restock::fixture_write_live_document(dir, 1, &next).unwrap();
        write(&dir.join("conta-1-status.json"), status).unwrap();
        assert_eq!(&crate::chrome_restock::load_lives_status(dir, 1), status);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    fn missing_calculator_requires_a_fresh_matching_scope() {
        let dir = std::env::temp_dir().join(format!("pokehub-calculator-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let summary = |token: &str| serde_json::from_value::<Telemetry>(serde_json::json!({
            "missing_calculator": {"character": "Atlas", "document_token": token}
        })).unwrap();
        assert!(!summary("").valid());
        assert!(!summary("bad token").valid());
        assert!(summary("doc-1").valid());
        telemetry(&dir, 1, summary("doc-1")).unwrap();
        let saved = read_period(&dir, 1, 0).unwrap();
        let (host, status) = calculator_host(&dir);
        let current = |time| saved.calculator_missing_for(&dir, 1, &status, time);
        assert!(current(now()));
        assert!(!current(now() + 90));
        let mut next = status.clone();
        next.character = Some("Luna".into());
        assert!(!saved.calculator_missing_for(&dir, 1, &next, now()));
        let observe = |locked| {
            telemetry_from_observation(&dir, 1, Telemetry {
                collection_missing_calculator: locked,
                ..Default::default()
            }, "Atlas", "doc-1").unwrap();
            read_period(&dir, 1, 0).unwrap()
        };
        let locked = observe(Some(true));
        let at = locked.missing_calculator.as_ref().unwrap().observed_at;
        let tick = observe(None);
        assert!(tick.calculator_missing_for(&dir, 1, &status, at + 89));
        assert!(!tick.calculator_missing_for(&dir, 1, &status, at + 90));
        assert!(observe(Some(false)).missing_calculator.is_none());
        handoff_before_status_update(&dir, &status);
        assert!(!current(now()));
        crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
        assert!(current(now()));
        drop(host);
        assert_eq!(crate::chrome_restock::load_status(&dir, 1), status);
        assert!(!current(now()));
        telemetry(&dir, 1, Telemetry::default()).unwrap();
        assert!(read_telemetry(&dir, 1).unwrap().unwrap().missing_calculator.is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn summary_keeps_unverified_shiny_counts_unavailable() {
        let dir = std::env::temp_dir().join(format!("pokehub-39-{}-{}", std::process::id(), now()));
        fs::create_dir(&dir).unwrap();
        record_collection(&dir, 1, [12, 4]).unwrap();
        telemetry(&dir, 1, Telemetry {
            hunt: Some(Hunt { shiny_seen: Some(7), shiny_caught: Some(3), details: vec![] }),
            ..Default::default()
        }).unwrap();
        let data = read_period(&dir, 1, 0).unwrap();
        assert!(data.hunt.is_none(), "session counts must not be presented as species history");
        assert_eq!(data.in_pc, None, "collection without a live identity is not current");
        assert_eq!(read_telemetry(&dir, 1).unwrap().unwrap().hunt.unwrap().shiny_seen, Some(7));
        telemetry(&dir, 1, Telemetry::default()).unwrap();
        assert!(read_period(&dir, 1, 0).unwrap().hunt.is_none());
        for (account, seen, caught, species) in [(1, 0, 0, "Wartortle"), (2, 9, 2, "Electrode")] {
            telemetry(&dir, account, Telemetry {
                hunt: Some(Hunt { shiny_seen: Some(seen), shiny_caught: Some(caught), details: vec![] }),
                hunt_target: Some(HuntTarget { name: species.into(), level: Some(35), sprite: None }),
                ..Default::default()
            }).unwrap();
            assert!(read_period(&dir, account, 0).unwrap().hunt.is_none());
            let saved = read_telemetry(&dir, account).unwrap().unwrap();
            assert_eq!(saved.hunt.unwrap().shiny_seen, Some(seen));
            assert_eq!(saved.hunt_target.unwrap().name, species);
        }
        assert!(read_period(&dir, 3, 0).unwrap().hunt.is_none());
        begin(&dir, 1).unwrap();
        assert!(read_period(&dir, 1, 0).unwrap().hunt.is_none());
        assert_eq!(read_period(&dir, 1, 0).unwrap().in_pc, None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn summary_current_count_samples_keep_independent_scope_and_age() {
        let dir = std::env::temp_dir().join(format!("pokehub-39-samples-{}-{}", std::process::id(), now()));
        fs::create_dir(&dir).unwrap();
        let target = |name: &str| HuntTarget { name: name.into(), level: Some(35), sprite: None };
        let source = |name: &str, seen, caught, pc_counts| Telemetry {
            hunt_target: Some(target(name)),
            species_history: SummaryReading::Value(SpeciesHistory { name: name.into(), seen, caught }),
            pc_counts: SummaryReading::Value(pc_counts),
            ..Default::default()
        };

        let zeroes: Telemetry = serde_json::from_value(serde_json::json!({
            "hunt_target": {"name":"Pikachu"},
            "species_history": {"name":"Pikachu", "seen":0, "caught":0},
            "pc_counts": [0, 0]
        })).unwrap();
        assert!(zeroes.valid(), "explicit zeroes are valid readings");
        assert!(serde_json::from_value::<Telemetry>(serde_json::json!({
            "hunt_target": {"name":"Pikachu"},
            "species_history": {"name":"Pikachu", "seen":-1, "caught":0}
        })).is_err(), "negative source counters must fail deserialization");
        assert!(!serde_json::from_value::<Telemetry>(serde_json::json!({
            "hunt_target": {"name":"Pikachu"},
            "species_history": {"name":"Eevee", "seen":1, "caught":0}
        })).unwrap().valid());
        assert!(!serde_json::from_value::<Telemetry>(serde_json::json!({
            "pc_counts": [0, 9007199254740992_u64]
        })).unwrap().valid());

        telemetry_from_observation(&dir, 1, source("Pikachu", 0, 0, [0, 0]), "Atlas", "doc-1").unwrap();
        let first = read_telemetry(&dir, 1).unwrap().unwrap();
        assert_eq!(first.species_history.value().unwrap().seen, 0);
        assert_eq!(first.pc_counts.value(), Some(&[0, 0]));
        let first_history_at = first.species_history_at;
        let first_pc_at = first.pc_counts_at;

        // An effects-only or HUD sample omits both optional values; it cannot refresh their age.
        telemetry_from_observation(&dir, 1, Telemetry {
            effects: vec![Effect { label: "XP".into(), value: "×1".into(), source: "base".into() }],
            hunt_target: Some(target("Pikachu")),
            ..Default::default()
        }, "Atlas", "doc-1").unwrap();
        let retained = read_telemetry(&dir, 1).unwrap().unwrap();
        assert_eq!(retained.species_history.value().unwrap().seen, 0);
        assert_eq!(retained.pc_counts.value(), Some(&[0, 0]));
        assert_eq!(retained.species_history_at, first_history_at);
        assert_eq!(retained.pc_counts_at, first_pc_at);

        // A HUD gap between opponents hides the reading until the same species returns.
        telemetry_from_observation(&dir, 1, Telemetry::default(), "Atlas", "doc-1").unwrap();
        assert!(read_telemetry(&dir, 1).unwrap().unwrap().hunt_target.is_none());
        assert!(read_with_period(&dir, 1, None).unwrap().species_history.is_none());
        telemetry_from_observation(&dir, 1, Telemetry {
            hunt_target: Some(target("Pikachu")), ..Default::default()
        }, "Atlas", "doc-1").unwrap();
        let resumed = read_telemetry(&dir, 1).unwrap().unwrap();
        assert_eq!(resumed.species_history_at, first_history_at);
        assert_eq!(resumed.species_history.value().unwrap().seen, 0);

        // A confirmed target change invalidates only species-specific history.
        telemetry_from_observation(&dir, 1, Telemetry {
            hunt_target: Some(target("Eevee")),
            ..Default::default()
        }, "Atlas", "doc-1").unwrap();
        let switched_target = read_telemetry(&dir, 1).unwrap().unwrap();
        assert!(matches!(switched_target.species_history, SummaryReading::Unavailable));
        assert_eq!(switched_target.pc_counts.value(), Some(&[0, 0]));
        assert_eq!(switched_target.pc_counts_at, first_pc_at);

        // A new character/document scope cannot inherit either old reading.
        telemetry_from_observation(&dir, 1, Telemetry {
            hunt_target: Some(target("Eevee")),
            ..Default::default()
        }, "Luna", "doc-2").unwrap();
        let switched_identity = read_telemetry(&dir, 1).unwrap().unwrap();
        assert!(matches!(switched_identity.species_history, SummaryReading::Unavailable));
        assert!(switched_identity.pc_counts.value().is_none());
        assert!(switched_identity.pc_counts_at.is_none());
        assert_eq!(switched_identity.observation.unwrap().character, "Luna");

        // Stale values expire independently, even if another same-scope sample arrives.
        let mut aged = source("Eevee", 1, 0, [5, 2]);
        aged.observation = Some(SummaryObservation { character: "Luna".into(), document_token: "doc-2".into() });
        aged.hunt_target_at = Some(now().saturating_sub(10));
        aged.species_history_at = Some(now().saturating_sub(90));
        aged.pc_counts_at = Some(now().saturating_sub(10));
        write(&path(&dir, 1, "jogo.json"), &aged).unwrap();
        telemetry_from_observation(&dir, 1, Telemetry {
            hunt_target: Some(target("Eevee")),
            ..Default::default()
        }, "Luna", "doc-2").unwrap();
        let aged_history = read_telemetry(&dir, 1).unwrap().unwrap();
        assert!(matches!(aged_history.species_history, SummaryReading::Unavailable));
        assert_eq!(aged_history.pc_counts.value(), Some(&[5, 2]));

        let mut aged = source("Eevee", 1, 0, [5, 2]);
        aged.observation = Some(SummaryObservation { character: "Luna".into(), document_token: "doc-2".into() });
        aged.hunt_target_at = Some(now().saturating_sub(10));
        aged.species_history_at = Some(now().saturating_sub(10));
        aged.pc_counts_at = Some(now().saturating_sub(90));
        write(&path(&dir, 1, "jogo.json"), &aged).unwrap();
        telemetry_from_observation(&dir, 1, Telemetry {
            hunt_target: Some(target("Eevee")),
            ..Default::default()
        }, "Luna", "doc-2").unwrap();
        let aged_pc = read_telemetry(&dir, 1).unwrap().unwrap();
        assert_eq!(aged_pc.species_history.value().unwrap().seen, 1);
        assert!(matches!(aged_pc.pc_counts, SummaryReading::Unavailable));

        let unavailable: Telemetry = serde_json::from_value(serde_json::json!({
            "hunt_target": null,
            "species_history": null,
            "pc_counts": null
        })).unwrap();
        telemetry_from_observation(&dir, 1, unavailable, "Luna", "doc-2").unwrap();
        let cleared = read_telemetry(&dir, 1).unwrap().unwrap();
        assert!(matches!(cleared.species_history, SummaryReading::Unavailable));
        assert!(matches!(cleared.pc_counts, SummaryReading::Unavailable));
        assert!(cleared.hunt_target.is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    fn summary_legacy_pc_fallback_requires_matching_character_and_no_current_probe() {
        let dir = std::env::temp_dir().join(format!("pokehub-39-legacy-{}-{}", std::process::id(), now()));
        fs::create_dir(&dir).unwrap();
        let (host, mut status) = calculator_host(&dir);
        status.document_token = Some("doc-1".into());
        crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
        record_collection(&dir, 1, [12, 4]).unwrap();
        assert_eq!(read_period(&dir, 1, 0).unwrap().in_pc, Some([12, 4]));

        // New identity without a PC sample can still use a character-bound legacy receipt.
        telemetry_from_observation(&dir, 1, Telemetry::default(), "Atlas", "doc-1").unwrap();
        assert_eq!(read_period(&dir, 1, 0).unwrap().in_pc, Some([12, 4]));

        // A current probe reporting unavailable suppresses the old file immediately.
        telemetry_from_observation(&dir, 1, Telemetry {
            pc_counts: SummaryReading::Unavailable,
            ..Default::default()
        }, "Atlas", "doc-1").unwrap();
        assert_eq!(read_period(&dir, 1, 0).unwrap().in_pc, None);

        // An expired current probe also suppresses legacy counts for the same character.
        let mut saved = read_telemetry(&dir, 1).unwrap().unwrap();
        saved.pc_counts = SummaryReading::Value([3, 1]);
        saved.pc_counts_at = Some(now().saturating_sub(90));
        write(&path(&dir, 1, "jogo.json"), &saved).unwrap();
        telemetry_from_observation(&dir, 1, Telemetry::default(), "Atlas", "doc-1").unwrap();
        assert_eq!(read_period(&dir, 1, 0).unwrap().in_pc, None);

        // A character switch cannot reuse the previous character's legacy file.
        status.character = Some("Luna".into());
        status.document_token = Some("doc-2".into());
        write(&dir.join("conta-1-status.json"), &status).unwrap();
        crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
        telemetry_from_observation(&dir, 1, Telemetry::default(), "Luna", "doc-2").unwrap();
        assert_eq!(read_period(&dir, 1, 0).unwrap().in_pc, None);
        drop(host);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "toolbar")]
    #[test]
    #[ignore = "requires an isolated GTK display"]
    fn summary_shiny_widgets_do_not_show_unverified_session_counts() {
        use gtk4 as gtk;
        use gtk::prelude::*;
        use std::{cell::Cell, rc::Rc};
        fn find(widget: &gtk::Widget, class: &str) -> Option<gtk::Widget> {
            if widget.has_css_class(class) { return Some(widget.clone()); }
            let mut child = widget.first_child();
            while let Some(current) = child {
                if let Some(found) = find(&current, class) { return Some(found); }
                child = current.next_sibling();
            }
            None
        }
        fn values(widget: &gtk::Widget, output: &mut Vec<String>) {
            if widget.has_css_class("resumo-stat-value") {
                output.push(widget.downcast_ref::<gtk::Label>().unwrap().text().to_string());
            }
            let mut child = widget.first_child();
            while let Some(current) = child { values(&current, output); child = current.next_sibling(); }
        }
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-39-gtk-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        #[cfg(feature = "lives-media")]
        let (host, status) = calculator_host(&dir);
        record_collection(&dir, 1, [12, 4]).unwrap();
        telemetry(&dir, 1, Telemetry {
            missing_calculator: Some(MissingCalculator {
                character: "Atlas".into(), document_token: "doc-1".into(), observed_at: 0,
            }),
            hunt: Some(Hunt { shiny_seen: Some(7), shiny_caught: Some(3), details: vec![] }),
            ..Default::default()
        }).unwrap();
        #[cfg(feature = "lives-media")]
        {
            write(&dir.join("conta-1-status.json"), &status).unwrap();
            telemetry_from_observation(&dir, 1, Telemetry {
                missing_calculator: Some(MissingCalculator {
                    character: "Atlas".into(), document_token: "doc-1".into(), observed_at: 0,
                }),
                hunt: Some(Hunt { shiny_seen: Some(7), shiny_caught: Some(3), details: vec![] }),
                hunt_target: Some(HuntTarget { name: "Wartortle".into(), level: Some(35), sprite: None }),
                species_history: SummaryReading::Value(SpeciesHistory {
                    name: "Wartortle".into(), seen: 8, caught: 3,
                }),
                pc_counts: SummaryReading::Value([8, 2]),
                ..Default::default()
            }, "Atlas", "doc-1").unwrap();
        }
        record_collection(&dir, 2, [6, 2]).unwrap();
        telemetry(&dir, 2, Telemetry {
            hunt: Some(Hunt { shiny_seen: Some(0), shiny_caught: Some(0), details: vec![] }),
            hunt_target: Some(HuntTarget { name: "Wartortle".into(), level: Some(35), sprite: None }),
            ..Default::default()
        }).unwrap();
        let current = Rc::new(Cell::new(1));
        let page = crate::chrome_summary::build(&dir, current.clone(), Rc::new(|_| {}), Rc::new(|| {}), None);
        let check = |widget: &gtk::Widget, shiny: [&str; 2], stocks: [&str; 2]| {
            for (class, expected) in [
                ("resumo-stat-shiny", shiny),
                ("resumo-stat-t1", [stocks[0], "0"]),
                ("resumo-stat-t2", [stocks[1], "0"]),
            ] {
                let card = find(widget, class).unwrap();
                let mut actual = Vec::new();
                values(&card, &mut actual);
                assert_eq!(actual, expected, "{class}");
            }
        };
        #[cfg(feature = "lives-media")]
        check(page.upcast_ref(), ["8", "3"], ["8", "2"]);
        #[cfg(not(feature = "lives-media"))]
        check(page.upcast_ref(), ["—", "—"], ["—", "—"]);
        let warning = find(page.upcast_ref(), "resumo-calculator")
            .unwrap().downcast::<gtk::MenuButton>().unwrap();
        assert_eq!(warning.is_visible(), cfg!(feature = "lives-media"));
        assert!(warning.first_child().unwrap().can_focus());
        assert!(warning.prev_sibling().unwrap().has_css_class("resumo-protection-shiny"));
        let help = warning.popover().unwrap().child().unwrap().downcast::<gtk::Label>().unwrap();
        assert!(help.text().contains("Calculadora Simples"));
        fn accounts(widget: &gtk::Widget, out: &mut Vec<gtk::Button>) {
            if widget.has_css_class("resumo-account") {
                out.push(widget.clone().downcast::<gtk::Button>().unwrap());
            }
            let mut child = widget.first_child();
            while let Some(item) = child { accounts(&item, out); child = item.next_sibling(); }
        }
        let mut buttons = Vec::new();
        accounts(page.upcast_ref(), &mut buttons);
        assert_eq!(buttons.len(), 4);
        buttons[1].emit_clicked();
        assert_eq!(current.get(), 2);
        // An unbound legacy collection cannot identify its owner.
        check(page.upcast_ref(), ["—", "—"], ["—", "—"]);
        #[cfg(feature = "lives-media")]
        {
            let host2 = File::create(dir.join("conta-2.lock")).unwrap();
            host2.try_lock().unwrap();
            let mut second = status.clone();
            second.character = Some("Luna".into());
            second.document_token = Some("doc-2".into());
            second.session = Some(format!("{}:2", std::process::id()));
            crate::chrome_restock::fixture_write_live_document(&dir, 2, &second).unwrap();
            write(&dir.join("conta-2-status.json"), &second).unwrap();
            telemetry_from_observation(&dir, 2, Telemetry {
                pc_counts: SummaryReading::Value([6, 2]),
                ..Default::default()
            }, "Luna", "doc-2").unwrap();
            assert_eq!(read_period(&dir, 2, 0).unwrap().in_pc, Some([6, 2]));
            buttons[1].emit_clicked();
            check(page.upcast_ref(), ["—", "—"], ["6", "2"]);
        }
        assert!(!warning.is_visible());
        #[cfg(feature = "lives-media")]
        {
            buttons[0].emit_clicked();
            assert!(warning.is_visible());
            check(page.upcast_ref(), ["8", "3"], ["8", "2"]);
            telemetry_from_observation(&dir, 1, Telemetry {
                missing_calculator: Some(MissingCalculator {
                    character: "Atlas".into(), document_token: "doc-1".into(), observed_at: 0,
                }),
                hunt_target: Some(HuntTarget { name: "Eevee".into(), level: Some(35), sprite: None }),
                ..Default::default()
            }, "Atlas", "doc-1").unwrap();
            buttons[0].emit_clicked();
            check(page.upcast_ref(), ["—", "—"], ["8", "2"]);
            handoff_before_status_update(&dir, &status);
            buttons[0].emit_clicked();
            assert!(!warning.is_visible(), "stale status after document handoff");
            check(page.upcast_ref(), ["—", "—"], ["—", "—"]);
            crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
            buttons[0].emit_clicked();
            assert!(warning.is_visible());
            check(page.upcast_ref(), ["—", "—"], ["8", "2"]);
            drop(host);
            buttons[0].emit_clicked();
            assert!(!warning.is_visible(), "host exited with connected status on disk");
            check(page.upcast_ref(), ["—", "—"], ["—", "—"]);
        }
        let restarted = crate::chrome_summary::build(&dir, Rc::new(Cell::new(2)), Rc::new(|_| {}), Rc::new(|| {}), None);
        // With no writer after restart, an ordinary disconnect must not look parked.
        check(restarted.upcast_ref(), ["—", "—"], ["—", "—"]);
        fs::remove_dir_all(dir).unwrap();
    }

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
        let connection = rusqlite::Connection::open(dir.join("historico.sqlite3")).unwrap();
        let retained: i64 = connection
            .query_row(
                "SELECT count(*) FROM history WHERE account = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(retained, 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn first_read_imports_only_the_legacy_window_and_keeps_the_source_files() {
        let dir = std::env::temp_dir().join(format!(
            "pokeafk-history-migration-{}-{}",
            std::process::id(),
            now()
        ));
        fs::create_dir(&dir).unwrap();
        let history = path(&dir, 1, "historico.jsonl");
        let marker = path(&dir, 1, "inicio.json");
        let before = r#"{"ts":10,"kind":"compra","name":"Ultra Ball","quantity":3,"amount":450,"iv":null,"minimum_iv":null,"extra":"kept"}"#;
        let after = r#"{"ts":10,"kind":"venda","name":"Loot","quantity":2,"amount":900,"iv":null,"minimum_iv":null,"receipt":{"lines":[{"name":"Pedra","quantity":2,"level":null,"price":450}]}}"#;
        fs::write(&history, format!("{before}\n{after}\n")).unwrap();
        write(
            &marker,
            &Window {
                since: 5,
                offset: before.len() as u64 + 1,
            },
        )
        .unwrap();
        let legacy_history = fs::read(&history).unwrap();
        let legacy_marker = fs::read(&marker).unwrap();

        let data = read(&dir, 1).unwrap();

        assert_eq!(data.orders.len(), 1);
        assert_eq!(data.orders[0].name, "Loot");
        assert_eq!(
            data.orders[0].receipt.as_ref().unwrap().lines[0].name,
            "Pedra"
        );
        assert_eq!(fs::read(history).unwrap(), legacy_history);
        assert_eq!(fs::read(marker).unwrap(), legacy_marker);
        assert!(dir.join("historico.sqlite3").is_file());
        fs::remove_dir_all(dir).unwrap();
    }
}
