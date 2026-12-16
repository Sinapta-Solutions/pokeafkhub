// Idleterino d98ba6bb platforms/twitch.js:248–358,524–598,981–1063.
// The installed 0.3.90 adds package targets and the 50-point switching margin.
#[path = "chrome_lives_balances.rs"]
mod balances;

use super::*;
use crate::chrome_lives_auto::{Channel as Stream, Destination, Scope, TwitchOwner};
use gtk::glib;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    io,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Kind {
    #[default]
    Xp,
    Capture,
    Drop,
}
pub(super) const KINDS: [Kind; 3] = [Kind::Xp, Kind::Capture, Kind::Drop];
pub(super) const HOURS: [u8; 4] = [1, 3, 5, 10];
impl Kind {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Xp => "XP",
            Self::Capture => "Captura",
            Self::Drop => "Drop",
        }
    }
    fn estimate(self) -> u64 {
        match self {
            Self::Xp => 300,
            Self::Capture => 450,
            Self::Drop => 200,
        }
    }
}
#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub(super) struct Package {
    pub kind: Kind,
    pub hours: u8,
}

#[derive(Debug, Clone, Eq, PartialEq, Deserialize, Serialize)]
pub(super) struct Offer {
    #[serde(flatten)]
    pub package: Package,
    pub cost: u64,
    pub title: String,
    pub available: bool,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(super) enum Gains {
    #[default]
    Watching,
    Always,
    Never,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub intro_version: String,
    pub limit: usize,
    pub rotation: bool,
    pub minimum: bool,
    pub target: Option<Package>,
    pub favorites: BTreeSet<String>,
    // Idleterino twitch.js:1254–1266. A removed partner stays out on the next catalog.
    pub added: BTreeSet<String>,
    pub removed: BTreeSet<String>,
    pub excluded: BTreeSet<String>,
    pub gains: Gains,
    pub auto_follow: bool,
    pub auto_chest: bool,
    pub notify_chest: bool,
    pub notify_bonus: bool,
    pub notify_chat: bool,
    pub quiet: bool,
    pub sleep_mode: bool,
    pub keep_awake: bool,
    pub automatic: bool,
    pub awaiting_price: [bool; 3],
    pub order: [Kind; 3],
    pub enabled: [bool; 3],
    pub hours: [u8; 3],
    pub authorized: Vec<super::rewards::Purchase>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            intro_version: String::new(),
            limit: 2,
            rotation: true,
            minimum: true,
            target: None,
            favorites: Default::default(),
            added: Default::default(),
            removed: Default::default(),
            excluded: Default::default(),
            gains: Gains::Watching,
            auto_follow: false,
            auto_chest: true,
            notify_chest: true,
            notify_bonus: true,
            notify_chat: true,
            quiet: false,
            sleep_mode: false,
            keep_awake: false,
            automatic: false,
            awaiting_price: [false; 3],
            order: KINDS,
            enabled: [true, false, false],
            hours: [1; 3],
            authorized: Vec::new(),
        }
    }
}
impl Preferences {
    pub(super) fn target(&self) -> Option<Package> {
        self.order
            .iter()
            .copied()
            .find(|k| self.automatic && self.enabled[*k as usize])
            .map(|kind| Package {
                kind,
                hours: self.hours[kind as usize],
            })
            .or(self.target)
    }
    pub(super) fn valid(&self) -> bool {
        (1..=2).contains(&self.limit)
            && KINDS.iter().all(|k| self.order.contains(k))
            && self.hours.iter().all(|h| HOURS.contains(h))
            && self.authorized.len() <= 1200
            && self.authorized.iter().all(super::rewards::Purchase::valid)
            && self.target.is_none_or(|p| HOURS.contains(&p.hours))
            && self.added.len() <= 64
            && self.added.is_disjoint(&self.removed)
            && self.removed.is_disjoint(&self.favorites)
            && self
                .favorites
                .iter()
                .chain(&self.added)
                .chain(&self.removed)
                .chain(&self.excluded)
                .all(|n| valid_slug(n))
    }
}

pub(super) fn valid_slug(slug: &str) -> bool {
    Channel::named(Platform::Twitch, slug).is_some_and(|c| c.name == slug)
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Day {
    pub earned: u64,
    pub spent: u64,
    pub chests: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub debits: Vec<Debit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shop_spent: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held: Option<Debit>,
}

// Observations are for history only. They cannot extend a bonus or authorize renewal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Debit {
    pub time: u64,
    pub amount: u64,
    pub estimate: Option<Package>,
    // Only a drop observed during this request can be replaced by its receipt.
    #[serde(skip)]
    pub observed_at: Option<Instant>,
}

// Idleterino twitch.js:361–370. A watch credit can mask part of a confirmed spend.
// Never turn that difference into an award. Preserve an unrelated shop-sized debit.
const WATCH_CREDIT: u64 = 60;

fn covers_cost(amount: u64, cost: u64) -> bool {
    amount > 0 && amount.saturating_add(WATCH_CREDIT) >= cost
}

fn covers_chat(amount: u64, cost: u64, reserved: u64) -> bool {
    covers_cost(amount, cost)
        && (amount <= cost || amount > reserved || !covers_cost(amount, reserved))
}

// Only the pairing is provisional. A chat receipt always counts exactly once.
fn chat_first(first: u64, second: u64, shop: u64, chat: u64) -> Option<bool> {
    let fits = |net, cost| net <= cost && covers_cost(net, cost);
    [(true, first, second), (false, second, first)]
        .into_iter()
        .filter(|&(_, c, s)| fits(c, chat) && fits(s, shop))
        .min_by_key(|&(_, c, s)| (u8::from(c != chat) + u8::from(s != shop), chat - c))
        .map(|(first, _, _)| first)
}

impl Day {
    pub(super) fn push_debit(&mut self, debit: Debit, released: bool) {
        let index = if released {
            self.debits.partition_point(|d| d.time < debit.time)
        } else {
            self.debits.len()
        };
        self.debits.insert(index, debit);
        if self.debits.len() > 256 {
            self.debits.remove(0);
        }
    }
    fn outside_shop(&self) -> u64 {
        self.spent
            .saturating_sub(self.shop_spent.unwrap_or_default())
    }
    fn valid(&self) -> bool {
        self.debits.len() <= 256
            && self.debits.iter().chain(&self.held).all(|d| {
                (1..=253_402_300_799).contains(&d.time)
                    && (1..=rewards::MAX_POINTS).contains(&d.amount)
                    && d.estimate.is_none_or(|p| HOURS.contains(&p.hours))
            })
            && self
                .debits
                .iter()
                .chain(&self.held)
                .map(|d| d.amount)
                .sum::<u64>()
                <= self.outside_shop()
            && self.shop_spent.unwrap_or_default() <= self.spent
    }
}
#[derive(Default, Serialize, Deserialize)]
pub(super) enum LegacyOrigin {
    #[default]
    Unknown,
    ViewerOnly,
    Imported(String),
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Saved {
    pub follow_handled: BTreeSet<String>,
    pub legacy_origin: LegacyOrigin,
    pub game_key: Option<String>,
    pub prefs: Preferences,
    pub daily: BTreeMap<String, BTreeMap<String, Day>>,
    pub ledger: super::rewards::Ledger,
    pub measurement: Option<Measurement>,
    pub serial: u64,
}
#[derive(Default)]
pub(super) struct Live {
    pub balance: Option<u64>,
    // Rehydrated values are display-only until the next confirmed live reading.
    pub(super) restored_balance: bool,
    pub(super) balance_unsaved: bool,
    pub chat_receipt_at: Option<Instant>,
    pub chat_costs: Vec<rewards::Entry>,
    pub chat_during_shop: u64,
    // First net change during this attempt and the chat price it provisionally covered.
    pub shop_first: Option<(Debit, Option<rewards::Entry>)>,
    // Keep the actual chat observation until a concurrent shop order is resolved.
    pub paired_chat: Option<(Debit, rewards::Entry)>,
    pub gain_shown: u64,
    pub(super) gained: u64,
    pub balance_at: Option<Instant>,
    // 1..=3 are explicit Twitch levels, 4 is subscribed with no stated level.
    pub tier: u8,
    pub points_disabled: bool,
    pub watched: Duration,
    pub offers: Vec<Offer>,
    pub price_change: Option<(Instant, String)>,
    pub offers_at: Option<Instant>,
    pub shop_checked: Option<Instant>,
    pub cooling: Option<Instant>,
    pub chest: bool,
}
#[derive(Default)]
pub(super) struct Account {
    pub file: Option<PathBuf>,
    slot: u8,
    new_file: bool,
    pub viewer: String,
    pub generation: u64,
    pub character: String,
    pub session: String,
    pub saved: Saved,
    pub channels: BTreeMap<String, Live>,
    gain_day: Option<String>,
    pub scope: Option<Scope>,
    pub partners: BTreeSet<String>,
    pub write_failed: bool,
    pub chest_notice: Option<Instant>,
    pub game_until: [Option<u64>; 3],
    pub game_sample: [Option<u64>; 3],
    pub scoped_since: u64,
    pub warned: [Option<u64>; 3],
    pub failed_shops: BTreeMap<String, Instant>,
    pub failed_attempt: [Option<Instant>; 3],
    pub revision: u64,
    pub owner: Rc<()>,
    pub trial: Option<Trial>,
    pub rotate_after: Option<Instant>,
    pub chat_notices: BTreeMap<(String, u8), Instant>,
    pub notices: std::collections::VecDeque<options::Notice>,
    pub recent_redemptions: std::collections::VecDeque<String>,
    pub outside: std::collections::VecDeque<rewards::Outside>,
}

// Idleterino 0.3.10 twitch.js:1066–1134. The Hub's cap permits only the
// two-channel step. The result describes observed balance changes, not a credit promise.
pub(super) type Pair = [(String, Instant); 2];
const STEP: u64 = 20 * 60;
const WARMUP: u64 = 7 * 60;

#[derive(Default, Serialize, Deserialize, PartialEq, Debug)]
pub(super) struct Measurement {
    pub points: u64,
    pub seconds: u64,
}
impl Measurement {
    pub fn summary(&self) -> String {
        let rate = self.points as f64 * 30.0 / self.seconds.max(1) as f64;
        format!(
            "+{} pts em {} min · estimativa de {:.1} canais a 2 pts/min",
            grouped_digits(self.points),
            self.seconds / 60,
            rate
        )
    }
}
pub(super) struct Trial {
    pair: Pair,
    start: Instant,
    baseline: Option<(Instant, u64)>,
}

impl Trial {
    fn new(pair: Pair, start: Instant) -> Self {
        Self {
            pair,
            start,
            baseline: None,
        }
    }
    pub fn status(&self) -> String {
        let minutes = match self.baseline {
            None => STEP.saturating_sub(self.start.elapsed().as_secs()),
            Some((at, _)) => (STEP - WARMUP).saturating_sub(at.elapsed().as_secs()),
        }
        .div_ceil(60);
        let phase = if self.baseline.is_none() {
            "Preparando"
        } else {
            "Medindo"
        };
        format!(
            "{phase} · {} e {} · {} min restantes",
            self.pair[0].0, self.pair[1].0, minutes
        )
    }
    fn sample(&mut self, now: Instant, earned: u64) -> Option<Measurement> {
        let elapsed = now.saturating_duration_since(self.start).as_secs();
        if elapsed < WARMUP {
            return None;
        }
        let &(at, base) = &*self.baseline.get_or_insert((now, earned));
        let seconds = now.saturating_duration_since(at).as_secs();
        (seconds >= STEP - WARMUP).then(|| Measurement {
            points: earned.saturating_sub(base),
            seconds,
        })
    }
}

impl LivesPage {
    #[cfg(test)]
    pub(crate) fn fixture_trial_running(&self, slot: u8) -> bool {
        self.program.borrow()[usize::from(slot - 1)].trial.is_some()
    }
    pub(crate) fn start_twitch_trial(&self, slot: u8) -> bool {
        let Some(pair) = self.playing_pair(slot, true) else {
            return false;
        };
        let mut accounts = self.program.borrow_mut();
        let a = &mut accounts[usize::from(slot - 1)];
        if a.trial.is_some() || a.saved.prefs.limit != 2 {
            return false;
        }
        a.trial = Some(Trial::new(pair, Instant::now()));
        true
    }
    pub(crate) fn tick_twitch_trials(&self) {
        for slot in 1..=4 {
            let i = usize::from(slot - 1);
            if self.program.borrow()[i].trial.is_none() {
                continue;
            }
            let current = self.playing_pair(slot, false);
            let mut states = self.program.borrow_mut();
            let state = &mut states[i];
            let Some(trial) = &mut state.trial else {
                continue;
            };
            let notice = if current.as_ref() != Some(&trial.pair) {
                "Medição interrompida. Confira os dois canais e a sessão.".to_owned()
            } else {
                let sum = trial.pair.iter().fold(0u64, |sum, (slug, _)| {
                    sum.saturating_add(state.channels[slug].gained)
                });
                let Some(result) = trial.sample(Instant::now(), sum) else {
                    continue;
                };
                let text = result.summary();
                state.saved.measurement = Some(result);
                if !state.save() {
                    self.error.show(
                        "Não foi possível salvar a medição.",
                        "Confira o resultado em Alertas.",
                    );
                }
                text
            };
            state.trial = None;
            drop(states);
            self.twitch_notice(slot, "Dois canais", &notice);
        }
    }
}

fn day_of(stamp: u64) -> Option<String> {
    Some(
        glib::DateTime::from_unix_local(stamp.try_into().ok()?)
            .ok()?
            .format("%F")
            .ok()?
            .to_string(),
    )
}

fn local_day() -> Option<String> {
    Some(
        glib::DateTime::now_local()
            .ok()?
            .format("%F")
            .ok()?
            .to_string(),
    )
}

impl Account {
    fn profile_file(
        dir: &Path,
        account: u8,
        viewer: &str,
        legacy_character: Option<&str>,
    ) -> io::Result<PathBuf> {
        let key = match legacy_character {
            Some(character) => format!("{account}:{}:{character}:{viewer}", character.len()),
            None => format!("{account}:viewer:{viewer}"),
        };
        let checksum = glib::compute_checksum_for_string(glib::ChecksumType::Sha256, key)
            .ok_or_else(|| io::Error::other("hash do perfil"))?;
        let folder = dir.join("twitch");
        crate::private_dir(&folder)?;
        Ok(folder.join(format!("c{account}-{checksum}.json")))
    }

    fn load_owner(
        dir: &Path,
        account: u8,
        viewer: &str,
        game: Option<(&str, &str)>,
    ) -> io::Result<Self> {
        let file = Self::profile_file(dir, account, viewer, None)?;
        let (character, session) = game.unwrap_or_default();
        let mut state = Self::read(file.clone(), character, session, viewer)?;
        state.slot = account;
        let Some((character, session)) = game else {
            if state.new_file {
                state.saved.legacy_origin = LegacyOrigin::ViewerOnly;
            }
            return Ok(state);
        };
        let old = Self::profile_file(dir, account, viewer, Some(character))?;
        let key = old
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| io::Error::other("chave do personagem"))?;
        let imported = matches!(&state.saved.legacy_origin, LegacyOrigin::Imported(k) if k == key);
        if !imported && old.try_exists()? {
            let _legacy_lock = Self::lock(&old)?;
            let legacy = Self::read(old.clone(), character, session, viewer)?;
            if legacy.new_file || legacy.saved.game_key.as_deref().is_some_and(|k| k != key) {
                return Err(io::Error::other("origem do histórico da Twitch alterada"));
            }
            // Prior versions linked the two names until the first atomic save.
            use std::os::unix::fs::MetadataExt;
            let same_file =
                if !state.new_file && matches!(state.saved.legacy_origin, LegacyOrigin::Unknown) {
                    let a = std::fs::metadata(&file)?;
                    let b = std::fs::metadata(&old)?;
                    a.dev() == b.dev() && a.ino() == b.ino()
                } else {
                    false
                };
            if !same_file
                && !state.new_file
                && matches!(state.saved.legacy_origin, LegacyOrigin::Unknown)
            {
                // Atomic writes break the old hard link. Keep a verified superset once, never add the two copies.
                let current = &mut state.saved;
                let prior = &legacy.saved;
                let preserved = current.game_key.is_none()
                    && current.serial > prior.serial
                    && current.ledger.pending == prior.ledger.pending
                    && current.ledger.entries.starts_with(&prior.ledger.entries)
                    && prior.daily.iter().all(|(date, rows)| {
                        rows.iter().all(|(slug, before)| {
                            current
                                .daily
                                .get(date)
                                .and_then(|day| day.get(slug))
                                .is_some_and(|after| {
                                    after.earned >= before.earned
                                        && after.chests >= before.chests
                                        && after.outside_shop() >= before.outside_shop()
                                        && after.shop_spent.unwrap_or_default()
                                            >= before.shop_spent.unwrap_or_default()
                                        && after.held == before.held
                                        && after.debits.starts_with(&before.debits)
                                })
                        })
                    });
                if !preserved {
                    return Err(io::Error::other("históricos da Twitch em conflito"));
                }
                // The old viewer-only format cannot prove who granted a paid renewal.
                current.prefs.automatic = false;
                current.prefs.authorized.clear();
            } else if !same_file {
                state.adopt_legacy(legacy.saved)?;
            }
            state.saved.legacy_origin = LegacyOrigin::Imported(key.to_owned());
            state.saved.game_key = Some(key.to_owned());
            // Persist the marker and pending hold together, under the viewer revision check.
            if !state.save() {
                return Err(io::Error::other("migração do perfil da Twitch"));
            }
        } else if state.saved.game_key.as_deref() != Some(key) {
            state.saved.game_key = Some(key.to_owned());
            let prefs = &mut state.saved.prefs;
            if prefs.automatic || !prefs.authorized.is_empty() {
                prefs.automatic = false;
                prefs.authorized.clear();
                if !state.save() {
                    return Err(io::Error::other("revogação da renovação da Twitch"));
                }
            }
        }
        Ok(state)
    }

    fn adopt_legacy(&mut self, mut legacy: Saved) -> io::Result<()> {
        let current = &mut self.saved;
        // Only a never-bound viewer can contribute observations. Never combine payment journals.
        if !self.new_file
            && (!matches!(current.legacy_origin, LegacyOrigin::ViewerOnly)
                || current.game_key.is_some()
                || current.ledger.pending.is_some()
                || !current.ledger.entries.is_empty()
                || current.prefs.automatic
                || !current.prefs.authorized.is_empty())
        {
            return Err(io::Error::other("históricos da Twitch em conflito"));
        }
        for (date, rows) in std::mem::take(&mut current.daily) {
            let days = legacy.daily.entry(date).or_default();
            for (slug, fresh) in rows {
                let day = days.entry(slug).or_default();
                day.earned = day.earned.saturating_add(fresh.earned);
                day.chests = day.chests.saturating_add(fresh.chests);
                day.spent = day.spent.saturating_add(fresh.spent);
                for debit in fresh.debits {
                    day.push_debit(debit, false);
                }
                if fresh.shop_spent.unwrap_or_default() != 0 || !day.valid() {
                    return Err(io::Error::other("histórico de pontos em conflito"));
                }
            }
        }
        if current.prefs == Preferences::default() {
            current.prefs = legacy.prefs;
        }
        if current.measurement.is_none() {
            current.measurement = legacy.measurement;
        }
        current.daily = legacy.daily;
        current.ledger = legacy.ledger;
        Ok(())
    }

    pub(super) fn load(
        dir: &Path,
        account: u8,
        character: &str,
        session: &str,
        viewer: &str,
    ) -> io::Result<Self> {
        if Self::profile_file(dir, account, viewer, None)?.try_exists()? {
            return Self::load_owner(dir, account, viewer, Some((character, session)));
        }
        let file = Self::profile_file(dir, account, viewer, Some(character))?;
        let mut state = Self::read(file, character, session, viewer)?;
        state.slot = account;
        Ok(state)
    }

    fn read(file: PathBuf, character: &str, session: &str, viewer: &str) -> io::Result<Self> {
        let (saved, new_file): (Saved, _) = match std::fs::read(&file) {
            Ok(bytes) if bytes.len() <= 2 * 1024 * 1024 => (serde_json::from_slice(&bytes)?, false),
            Ok(_) => return Err(io::Error::other("histórico acima do limite")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (Saved::default(), true),
            Err(e) => return Err(e),
        };
        let mut held = saved
            .daily
            .values()
            .flat_map(|rows| rows.iter())
            .filter_map(|(slug, day)| day.held.as_ref().map(|d| (slug, d)));
        let matching_hold = held.next().is_none_or(|(slug, d)| {
            saved.ledger.pending.as_ref().is_some_and(|p| {
                p.order.slug == *slug
                    && d.amount <= p.before
                    && covers_cost(d.amount, p.order.offer.cost)
                    && d.estimate.is_none()
            }) && held.next().is_none()
        });
        if !matching_hold
            || !saved.prefs.valid()
            || !saved.follow_handled.iter().all(|name| valid_slug(name))
            || !saved.ledger.valid()
            || saved
                .daily
                .values()
                .any(|items| items.iter().any(|(n, day)| !valid_slug(n) || !day.valid()))
        {
            return Err(io::Error::other("preferências da Twitch inválidas"));
        }
        Ok(Self {
            file: Some(file),
            new_file,
            viewer: viewer.into(),
            character: character.into(),
            session: session.into(),
            saved,
            ..Self::default()
        })
    }
    fn lock(file: &Path) -> io::Result<std::fs::File> {
        use std::os::unix::fs::OpenOptionsExt;
        let guard = std::fs::File::options()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .mode(0o600)
            .open(file.with_extension("lock"))?;
        guard.try_lock().map_err(io::Error::other)?;
        Ok(guard)
    }

    pub(super) fn save(&mut self) -> bool {
        let was = self.saved.serial;
        let was_failed = self.write_failed;
        let result = (|| -> io::Result<()> {
            let file = self
                .file
                .as_ref()
                .ok_or_else(|| io::Error::other("perfil indisponível"))?;
            // A stale toolbar must never erase a pending redemption written by another one.
            let _guard = Self::lock(file)?;
            // Legacy journals may already contain a pending charge at serial zero.
            let serial = match std::fs::read(file) {
                Ok(bytes) if !self.new_file && bytes.len() <= 2 * 1024 * 1024 => {
                    serde_json::from_slice::<Saved>(&bytes)?.serial
                }
                Err(e) if self.new_file && e.kind() == io::ErrorKind::NotFound => 0,
                _ => return Err(io::Error::other("histórico indisponível")),
            };
            if self.saved.serial != serial {
                return Err(io::Error::other("histórico alterado"));
            }
            self.saved.serial = serial
                .checked_add(1)
                .ok_or_else(|| io::Error::other("histórico cheio"))?;
            let bytes = serde_json::to_vec(&self.saved)?;
            if bytes.len() > 2 * 1024 * 1024 {
                return Err(io::Error::other("histórico acima do limite"));
            }
            glib::file_set_contents_full(
                file,
                &bytes,
                glib::FileSetContentsFlags::CONSISTENT | glib::FileSetContentsFlags::DURABLE,
                0o600,
            )
            .map_err(io::Error::other)
        })();
        if result.is_err() {
            self.saved.serial = was;
            if !was_failed
                && let Some(state) = self.file.as_deref().and_then(|file| file.ancestors().nth(3))
            {
                // profile_file stores the profile below state/automacao/twitch.
                crate::chrome_telemetry::report_failure(
                    state,
                    crate::chrome_telemetry::Diagnostic::LiveProfilePersistFailed,
                );
            }
        } else {
            self.new_file = false;
        }
        self.write_failed = result.is_err();
        result.is_ok()
    }
    pub(super) fn earned_today(&self) -> Option<u64> {
        Some(
            self.saved
                .daily
                .get(&local_day()?)
                .into_iter()
                .flat_map(|d| d.values())
                .fold(0u64, |n, day| n.saturating_add(day.earned)),
        )
    }
    pub(super) fn today(&self, slug: &str) -> Option<&Day> {
        self.saved.daily.get(&local_day()?)?.get(slug)
    }
    fn day(&mut self, day: String, slug: &str) -> &mut Day {
        while self.saved.daily.len() >= 10 && !self.saved.daily.contains_key(&day) {
            self.saved.daily.pop_first();
        }
        self.saved
            .daily
            .entry(day)
            .or_default()
            .entry(slug.into())
            .or_default()
    }
    pub(super) fn record_chest_click(&mut self, slug: &str) -> bool {
        let Some(date) = local_day() else {
            return false;
        };
        self.channels.entry(slug.into()).or_default().chest = false;
        let day = self.day(date, slug);
        day.chests = day.chests.saturating_add(1);
        self.save()
    }
    pub(super) fn clear_gains(&mut self) {
        for live in self.channels.values_mut() {
            live.gain_shown = 0;
        }
    }
    pub(super) fn roll_day(&mut self) -> bool {
        let Some(day) = local_day() else {
            self.gain_day = None;
            return false;
        };
        if self.gain_day.as_ref() == Some(&day) {
            return false;
        }
        let reset = self.gain_day.replace(day).is_some();
        if reset {
            self.clear_gains();
        }
        reset
    }
    // An earlier provisional assignment may have crossed midnight. Move the
    // exact receipt, not another purchase of the same price or a guessed cost.
    fn move_chat_entry(&mut self, entry: &mut rewards::Entry, time: u64) {
        if entry.time == time {
            return;
        }
        let Some((slug, cost)) = &entry.source else {
            return;
        };
        let (Some(old), Some(new)) = (day_of(entry.time), day_of(time)) else {
            return;
        };
        let Some(i) = self.saved.ledger.entries.iter().rposition(|e| e == entry) else {
            return;
        };
        if old != new {
            let Some(from) = self
                .saved
                .daily
                .get_mut(&old)
                .and_then(|rows| rows.get_mut(slug))
            else {
                return;
            };
            from.spent = from.spent.saturating_sub(*cost);
            if let Some(total) = &mut from.shop_spent {
                *total = total.saturating_sub(*cost);
            }
            let dest = self.day(new, slug);
            if dest.spent == 0 {
                dest.shop_spent = Some(0);
            }
            dest.spent = dest.spent.saturating_add(*cost);
            if let Some(total) = &mut dest.shop_spent {
                *total = total.saturating_add(*cost);
            }
        }
        entry.time = time;
        self.saved.ledger.entries[i].time = time;
        self.saved.ledger.entries.sort_by_key(|e| e.time);
    }

    // A later chat reply can identify the very observation that was assigned
    // to an earlier chat. Only the earlier request may use the earlier debit.
    fn rematch_late_chat(&mut self, slug: &str, started: Instant, cost: u64) -> Option<Debit> {
        let (later, mut entry) = self.channels.get(slug)?.paired_chat.clone()?;
        let price = entry.source.as_ref()?.1;
        if later.observed_at? < started || later.amount > cost || !covers_cost(later.amount, cost) {
            return None;
        }
        let (previous, day) = self
            .saved
            .daily
            .values_mut()
            .filter_map(|rows| rows.get_mut(slug))
            .find_map(|day| Some((day.held.clone()?, day)))?;
        if previous.observed_at? >= started
            || previous.amount > price
            || !covers_cost(previous.amount, price)
        {
            return None;
        }
        day.held = None;
        day.spent = day.spent.saturating_sub(previous.amount);
        self.move_chat_entry(&mut entry, previous.time);
        Some(later)
    }
    // Idleterino twitch.js:377–425. The chat supplies a confirmed, unique operation.
    pub(super) fn record_chat_receipt(
        &mut self,
        order: &rewards::Purchase,
        started: Instant,
    ) -> bool {
        if !order.valid() {
            return false;
        }
        let Some(date) = local_day() else {
            return false;
        };
        let slug = &order.slug;
        let cost = order.offer.cost;
        let previous = self.saved.daily.clone();
        let reserved = self
            .saved
            .ledger
            .pending
            .as_ref()
            .filter(|p| p.order.slug == *slug)
            .map_or(0, |p| p.order.offer.cost);
        // When both readings preceded the reply, match the two together. Never
        // trade a shop debit from before the user started this chat redemption.
        let pair = self
            .channels
            .get(slug)
            .and_then(|l| l.shop_first.as_ref())
            .filter(|(_, paid)| reserved > 0 && paid.is_none())
            .and_then(|(first, _)| {
                let a = first.observed_at.filter(|&at| at >= started)?;
                let drops = self
                    .saved
                    .daily
                    .values()
                    .filter_map(|r| r.get(slug))
                    .flat_map(|d| d.debits.iter().chain(&d.held))
                    .filter_map(|d| Some((d.observed_at?, d.amount)))
                    .filter(|&(at, _)| at >= a);
                let first_present = drops.clone().any(|d| d == (a, first.amount));
                if !first_present {
                    return None;
                }
                let (b, second) = drops.filter(|&(at, _)| at > a).min_by_key(|d| d.0)?;
                Some(if chat_first(first.amount, second, reserved, cost)? {
                    (a, b)
                } else {
                    (b, a)
                })
            });
        // Look across the whole request, including a midnight boundary. An exact
        // match beats a watch-credit estimate, even if the shop held it first.
        let candidate = self
            .saved
            .daily
            .values_mut()
            .rev()
            .filter_map(|rows| {
                let day = rows.get_mut(slug)?;
                let (rank, index) = day
                    .debits
                    .iter()
                    .enumerate()
                    .rev()
                    .map(|(i, d)| (Some(i), d))
                    .chain(day.held.as_ref().map(|d| (None, d)))
                    .filter(|(i, d)| {
                        d.observed_at.is_some_and(|at| at >= started)
                            && pair.is_none_or(|(chat, _)| d.observed_at == Some(chat))
                            && covers_chat(d.amount, cost, if i.is_none() { reserved } else { 0 })
                    })
                    .map(|(i, d)| ((d.amount.abs_diff(cost), i.is_none()), i))
                    .min_by_key(|(rank, _)| *rank)?;
                Some((rank, day, index))
            })
            .min_by_key(|(rank, _, _)| *rank);
        let mut released = false;
        let mut matched_debit = None;
        let matched = candidate.and_then(|(_, day, index)| {
            let debit = match index {
                Some(i) => &mut day.debits[i],
                None => day.held.as_mut()?,
            };
            matched_debit = Some(debit.clone());
            day.spent = day.spent.saturating_add(cost.saturating_sub(debit.amount));
            debit.amount = debit.amount.saturating_sub(cost);
            debit.estimate = None;
            let observed = (debit.time, debit.observed_at?);
            day.debits.retain(|d| d.amount > 0);
            if day
                .held
                .as_ref()
                .is_some_and(|d| !covers_cost(d.amount, reserved))
                && let Some(rest) = day.held.take()
            {
                released = true;
                if rest.amount > 0 {
                    day.push_debit(rest, true);
                }
            }
            if let Some(total) = &mut day.shop_spent {
                *total = total.saturating_add(cost);
            }
            Some(observed)
        });
        // A free observation always wins. Only revisit a provisional assignment
        // if this confirmation has no eligible debit of its own.
        let mut previous_entries = None;
        let mut reassigned = None;
        if matched.is_none()
            && reserved > 0
            && self
                .channels
                .get(slug)
                .is_some_and(|l| l.paired_chat.is_some())
        {
            let entries = self.saved.ledger.entries.clone();
            if let Some(debit) = self.rematch_late_chat(slug, started, cost) {
                previous_entries = Some(entries);
                reassigned = Some(debit.time);
            }
        }
        let time = if let Some((time, observed)) = matched {
            // Only a confirmed chat order can release the provisional shop drop.
            // A later balance sample may already contain the actual shop debit.
            if let Some((_, shop)) = pair {
                for day in self
                    .saved
                    .daily
                    .values_mut()
                    .filter_map(|r| r.get_mut(slug))
                {
                    if let Some(i) = day.debits.iter().position(|d| d.observed_at == Some(shop)) {
                        day.held = Some(day.debits.remove(i));
                        break;
                    }
                }
            } else if released && let Some(p) = self.saved.ledger.pending.as_ref() {
                for rows in self.saved.daily.values_mut() {
                    let Some(day) = rows.get_mut(slug) else {
                        continue;
                    };
                    if let Some((i, _)) = day
                        .debits
                        .iter()
                        .enumerate()
                        .filter(|(_, d)| {
                            d.observed_at.is_some_and(|at| at > observed)
                                && d.amount <= p.before
                                && covers_cost(d.amount, reserved)
                        })
                        .min_by_key(|(_, d)| d.amount.abs_diff(reserved))
                    {
                        day.held = Some(day.debits.remove(i));
                        break;
                    }
                }
            }
            time
        } else {
            // Record a reassigned receipt directly. Temporarily inserting the
            // observation would evict a real debit on days with 256 entries.
            let time = reassigned.unwrap_or_else(rewards::now);
            let day = self.day(day_of(time).unwrap_or(date), slug);
            if day.spent == 0 {
                day.shop_spent = Some(0);
            }
            day.spent = day.spent.saturating_add(cost);
            if let Some(total) = &mut day.shop_spent {
                *total = total.saturating_add(cost);
            }
            time
        };
        let entry = rewards::Entry {
            time,
            package: order.offer.package,
            source: Some((slug.clone(), cost)),
        };
        if !self.record_bonus(entry.clone()) {
            self.saved.daily = previous;
            if let Some(entries) = previous_entries {
                self.saved.ledger.entries = entries;
            }
            return false;
        }
        let live = self.channels.entry(slug.clone()).or_default();
        live.chat_receipt_at = Some(Instant::now());
        if reserved > 0 {
            live.chat_during_shop = live.chat_during_shop.saturating_add(cost);
        }
        if reassigned.is_some() || released {
            live.paired_chat = None;
        }
        if let Some((_, observed)) = matched {
            if let Some((chat, shop)) = pair
                && chat > shop
            {
                live.paired_chat = matched_debit.map(|d| (d, entry.clone()));
            }
            if pair.is_some()
                || released
                    && self
                        .saved
                        .daily
                        .values()
                        .any(|r| r.get(slug).is_some_and(|d| d.held.is_some()))
            {
                live.shop_first = None;
            } else if let Some((d, price)) = &mut live.shop_first
                && d.observed_at == Some(observed)
                && d.amount <= cost
            {
                *price = Some(entry);
            }
            self.outside
                .retain(|d| d.slug != *slug || d.observed_at != observed);
        } else if reassigned.is_none()
            && !live.restored_balance
            && live.balance.is_some_and(|n| covers_cost(n, cost))
        {
            // The offset is tied to the in-memory sample. Reload starts with no balance.
            live.chat_costs.push(entry);
        }
        true
    }
    pub(super) fn record(&mut self, slug: &str, value: u64, now: Instant) -> bool {
        self.roll_day();
        if value > rewards::MAX_POINTS {
            return false;
        }
        let live = self.channels.entry(slug.into()).or_default();
        if live.balance_at.is_some_and(|at| at > now) {
            return false;
        }
        if self.generation != 0 && (1..=4).contains(&self.slot)
            && (live.balance != Some(value) || live.balance_unsaved)
            && let Some(dir) = self.file.as_deref().and_then(Path::parent)
        {
            match balances::record(dir, self.slot, &self.viewer, slug, value) {
                Ok(balances::Observation::Stale) => return false,
                Ok(_) => live.balance_unsaved = false,
                Err(_) => {
                    if !live.balance_unsaved && let Some(parent) = dir.parent().filter(|_| dir.is_dir()) {
                        crate::chrome_activity::emit(parent, Some(self.slot), "erro",
                            "lives.saldo.gravacao", "Falha ao salvar saldo da Twitch no SQLite.");
                    }
                    live.balance_unsaved = true;
                }
            }
        }
        if live.restored_balance {
            live.balance = Some(value);
            live.balance_at = Some(now);
            live.restored_balance = false;
            return false;
        }
        let Some(old) = live.balance.filter(|&old| old != value) else {
            live.balance = Some(value);
            live.balance_at = Some(now);
            return false;
        };
        let t = rewards::now();
        let drop = old.saturating_sub(value);
        let pending = self
            .saved
            .ledger
            .pending
            .as_ref()
            .filter(|p| p.order.slug == slug);
        let pending = pending.filter(|_| {
            !self
                .saved
                .daily
                .values()
                .any(|rows| rows.get(slug).is_some_and(|d| d.held.is_some()))
        });
        let raw = Debit {
            time: t,
            amount: drop,
            estimate: None,
            observed_at: Some(now),
        };
        let mut remap = None;
        // A second confirmed chat takes priority over an unconfirmed shop order.
        let paired_shop = pending.filter(|_| drop > 0).and_then(|p| {
            if matches!(live.shop_first, Some((_, Some(_)))) {
                let (first, chat) = live.shop_first.take()?;
                if live.chat_costs.iter().any(|e| {
                    e.source
                        .as_ref()
                        .is_some_and(|(_, price)| covers_cost(drop, *price))
                }) {
                    return None;
                }
                let entry = chat?;
                let price = entry.source.as_ref()?.1;
                if chat_first(first.amount, drop, p.order.offer.cost, price)? {
                    return Some(raw.clone());
                }
                remap = Some(entry);
                return Some(first);
            }
            if live.shop_first.is_none() && old == p.before {
                live.shop_first = Some((raw.clone(), None));
            }
            None
        });
        // The shop still owns its part of a combined drop until it resolves.
        let reserve = pending
            .filter(|p| {
                covers_cost(drop, p.order.offer.cost)
                    && drop <= p.before
                    && (p.before == old
                        || (p.before..=p.before.saturating_add(WATCH_CREDIT))
                            .contains(&old.saturating_add(live.chat_during_shop)))
            })
            .map_or(0, |p| p.order.offer.cost);
        let mut amount = if paired_shop.is_some() { 0 } else { drop };
        // Receipt order and the order of balance updates can differ.
        while let Some((index, price)) = live
            .chat_costs
            .iter()
            .enumerate()
            .filter_map(|(i, e)| Some((i, e.source.as_ref()?.1)))
            .filter(|&(_, price)| covers_chat(amount, price, reserve))
            .min_by_key(|&(_, price)| amount.abs_diff(price))
        {
            let entry = live.chat_costs.swap_remove(index);
            if let Some((d, paid)) = &mut live.shop_first
                && d.observed_at == Some(now)
                && drop <= price
            {
                *paid = Some(entry);
            }
            amount = amount.saturating_sub(price);
        }
        if let Some(mut entry) = remap {
            self.move_chat_entry(&mut entry, t);
            self.channels.get_mut(slug).unwrap().paired_chat = Some((raw.clone(), entry));
        }
        let estimate = if amount == drop {
            self.check_outside(slug, value, now, t)
        } else {
            None
        };
        let live = self.channels.get_mut(slug).unwrap();
        live.balance_at = Some(now);
        live.balance = Some(value);
        if value > old {
            live.cooling = None;
            live.gain_shown = live.gain_shown.saturating_add(value - old);
            live.gained = live.gained.saturating_add(value - old);
        } else {
            live.gain_shown = 0;
        }
        let Some(date) = self.gain_day.clone() else {
            return false;
        };
        if value > old {
            let day = self.day(date, slug);
            day.earned = day.earned.saturating_add(value - old);
        } else if amount > 0 || paired_shop.is_some() {
            // Keep the reserved change on its observation day when reversing the pair.
            let held = paired_shop.is_some() || (reserve > 0 && covers_cost(amount, reserve));
            let debit = paired_shop.unwrap_or(Debit {
                amount,
                estimate,
                ..raw
            });
            let date = day_of(debit.time).unwrap_or(date);
            let day = self.day(date, slug);
            if day.spent == 0 {
                day.shop_spent = Some(0);
            }
            day.spent = day.spent.saturating_add(debit.amount);
            if held {
                day.held = Some(debit);
            } else {
                day.push_debit(debit, false);
            }
        }
        true
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    cooling: bool,
    ordinary: bool,
    missing: bool,
    no_bonus: bool,
    tier: u64,
    left: u64,
}
impl Rank {
    fn replaces(self, old: Self) -> bool {
        if self.cooling || !old.ordinary {
            return false;
        }
        if old.cooling || !self.ordinary {
            return true;
        }
        // The open chats update before the closed ones. Unknown is not a measured zero.
        if self.missing || old.missing {
            return false;
        }
        if self.no_bonus != old.no_bonus {
            return !self.no_bonus;
        }
        self.tier < old.tier || (self.tier == old.tier && self.left.saturating_add(50) < old.left)
    }
}
impl Live {
    // Idleterino twitch.js:560–566,1160. Compare the same kind and duration.
    pub(super) fn replace_offers(&mut self, offers: Vec<Offer>, now: Instant) -> Option<String> {
        let mut changes = Vec::new();
        for new in &offers {
            if let Some(old) = self.offers.iter().find(|o| o.package == new.package)
                && old.cost != new.cost
            {
                changes.push(format!(
                    "{} {} h · {} → {} pts",
                    new.package.kind.label(),
                    new.package.hours,
                    grouped_digits(old.cost),
                    grouped_digits(new.cost)
                ));
            }
        }
        self.offers = offers;
        self.offers_at = Some(now);
        if changes.is_empty() {
            return None;
        }
        let text = changes.join("  ·  ");
        self.price_change = Some((now, text.clone()));
        Some(text)
    }
    pub(super) fn changed_price(&self, now: Instant) -> Option<&str> {
        let (at, change) = self.price_change.as_ref()?;
        (now.saturating_duration_since(*at) < Duration::from_secs(24 * 3600))
            .then_some(change.as_str())
    }
    pub(super) fn current_offers(&self, now: Instant) -> &[Offer] {
        if self
            .offers_at
            .is_some_and(|t| now.saturating_duration_since(t) <= Duration::from_secs(180))
        {
            &self.offers
        } else {
            &[]
        }
    }
    fn shortest(&self, kind: Kind, now: Instant) -> Option<&Offer> {
        self.current_offers(now)
            .iter()
            .filter(|o| o.available && o.package.kind == kind)
            .min_by_key(|o| o.package.hours)
    }
    // Idleterino checkBonus. Estimates belong in the countdown, never in a shop link.
    fn reached(&self, next: u64, target: Option<Package>, now: Instant) -> Option<&Offer> {
        let old = self.recent_balance(now)?;
        if let Some(package) = target {
            let offer = self
                .current_offers(now)
                .iter()
                .find(|o| o.available && o.package == package)?;
            return (next / offer.cost > old / offer.cost).then_some(offer);
        }
        KINDS
            .into_iter()
            .filter_map(|kind| self.shortest(kind, now))
            .filter(|offer| old < offer.cost && next >= offer.cost)
            .max_by_key(|offer| offer.cost)
    }
    fn hourly(&self, kind: Kind, now: Instant) -> u64 {
        self.shortest(kind, now)
            .map(|o| {
                let h = u64::from(o.package.hours);
                (o.cost + h / 2) / h
            })
            .unwrap_or_else(|| kind.estimate())
            .max(1)
    }
    pub(super) fn goal(&self, target: Option<Package>, now: Instant) -> (u64, u64) {
        let p = if self.restored_balance {
            0
        } else {
            self.balance.unwrap_or_default()
        };
        if let Some(package) = target {
            let unit = self
                .current_offers(now)
                .iter()
                .find(|o| o.available && o.package == package)
                .map(|o| o.cost)
                .unwrap_or_else(|| self.hourly(package.kind, now) * u64::from(package.hours))
                .max(1);
            return (p / unit, unit - p % unit);
        }
        let prices = KINDS
            .map(|k| self.hourly(k, now))
            .into_iter()
            .collect::<BTreeSet<_>>();
        if let Some((tier, goal)) = prices.iter().enumerate().find(|(_, v)| **v > p) {
            (tier as u64, goal - p)
        } else {
            let top = *prices.last().unwrap();
            (prices.len() as u64 - 1 + p / top, top - p % top)
        }
    }
    // Idleterino renderer/app.js:231 and platforms/twitch.js:520. Estimate only.
    pub(super) fn minutes_left(&self, points: u64) -> u64 {
        let rate = match self.tier {
            1 => 12,
            2 => 14,
            3 => 20,
            _ => 10,
        };
        points.saturating_mul(5).div_ceil(rate)
    }
    fn rank(&self, target: Option<Package>, now: Instant) -> Rank {
        let (tier, left) = self.goal(target, now);
        let cooling = self.cooling.is_some_and(|t| t > now);
        Rank {
            cooling,
            ordinary: cooling || self.tier == 0,
            missing: self.balance.is_none() || self.restored_balance,
            no_bonus: !self.current_offers(now).iter().any(|o| o.available),
            tier,
            left,
        }
    }
}

impl Account {
    pub(super) fn wants_follow(&self, owner: &TwitchOwner, slug: &str) -> bool {
        let prefs = &self.saved.prefs;
        prefs.auto_follow && !self.write_failed && self.matches_owner(owner)
            && self.partners.contains(slug) && !prefs.removed.contains(slug)
            && !prefs.excluded.contains(slug) && !self.saved.follow_handled.contains(slug)
    }

    // Persist before dispatch so a restart or a later manual unfollow cannot trigger another click.
    pub(super) fn claim_follow(&mut self, owner: &TwitchOwner, slug: &str) -> bool {
        if !self.wants_follow(owner, slug) { return false; }
        self.saved.follow_handled.insert(slug.to_owned());
        if self.save() { return true; }
        self.saved.follow_handled.remove(slug);
        false
    }

    pub(super) fn matches_owner(&self, owner: &TwitchOwner) -> bool {
        self.file.is_some() && self.viewer == owner.viewer && self.generation == owner.generation
    }

    // Only remove or reorder already authorized partners. Manual and the other provider stay outside this selection.
    fn choose(
        &self,
        eligible: &BTreeSet<&Stream>,
        running: &BTreeSet<&Stream>,
        manual: bool,
        now: Instant,
    ) -> BTreeSet<Stream> {
        let prefs = &self.saved.prefs;
        let limit = prefs.limit.saturating_sub(usize::from(manual));
        let rotate = prefs.rotation && self.trial.is_none();
        let unknown = Live::default();
        let mut kept = Vec::new();
        let mut waiting = Vec::new();
        for &stream in eligible {
            let Some(Destination::Twitch(slug)) = stream.destination() else {
                continue;
            };
            let live = self.channels.get(slug).unwrap_or(&unknown);
            if prefs.removed.contains(slug) || prefs.excluded.contains(slug) || live.points_disabled
            {
                continue;
            }
            let entry = (live.rank(prefs.target(), now), stream);
            if running.contains(stream) {
                kept.push(entry)
            } else {
                waiting.push(entry)
            }
        }
        if rotate {
            waiting.sort_by_key(|v| v.0);
            kept.sort_by_key(|v| v.0);
        }
        kept.truncate(limit);
        let mut waiting = waiting.into_iter();
        kept.extend(waiting.by_ref().take(limit - kept.len()));
        // Idleterino rotates at the points poll, not on every UI tick. Filling
        // vacancies and removing unavailable channels must remain immediate.
        if rotate && self.rotate_after.is_none_or(|deadline| now >= deadline) {
            kept.sort_by_key(|v| std::cmp::Reverse(v.0));
            for slot in &mut kept {
                let Some(candidate) = waiting.next() else {
                    break;
                };
                if !candidate.0.replaces(slot.0) {
                    break;
                }
                *slot = candidate;
            }
        }
        kept.into_iter().map(|(_, s)| s.clone()).collect()
    }
}

impl LivesPage {
    pub(crate) fn sync_twitch_owner(&self, account: u8) {
        if !idleterino::enabled() || !(1..=4).contains(&account) {
            return;
        }
        let Some(owner) = self.twitch_owner(account) else {
            self.program.borrow_mut()[usize::from(account - 1)] = Account::default();
            self.twitch_profile_changed(account);
            return;
        };
        let game = (self.account.get() == account && self.shown_account.get() == account)
            .then(|| self.auto_scope.borrow().clone())
            .flatten();
        self.bind_twitch_profile(
            account,
            &owner.viewer,
            owner.generation,
            game.as_ref().map(|(c, s)| (c.as_str(), s.as_str())),
        );
    }

    pub(super) fn bind_current_twitch_program(&self) {
        if self.direct_points_session().is_some()
            && let Some((character, session)) = self.auto_scope.borrow().clone()
            && let Some(viewer) = self.points.viewer.borrow().clone()
        {
            self.bind_program(self.account.get(), &character, &session, &viewer);
        }
    }

    pub(super) fn bind_program(&self, account: u8, character: &str, session: &str, name: &str) {
        if !idleterino::enabled()
            || !(1..=4).contains(&account)
            || character.is_empty()
            || session.is_empty()
        {
            return;
        }
        let viewer = name.to_ascii_lowercase();
        let owner = self.twitch_owner(account);
        if owner.as_ref().is_some_and(|o| o.viewer != viewer)
            || (owner.is_none() && self.program.borrow()[usize::from(account - 1)].generation != 0)
        {
            return;
        }
        self.bind_twitch_profile(
            account,
            &viewer,
            owner.map_or(0, |o| o.generation),
            Some((character, session)),
        );
    }

    fn bind_twitch_profile(
        &self,
        account: u8,
        viewer: &str,
        generation: u64,
        game: Option<(&str, &str)>,
    ) {
        let Some(dir) = self.auto_dir.as_deref().filter(|_| valid_slug(viewer)) else {
            return;
        };
        let i = usize::from(account - 1);
        let mut accounts = self.program.borrow_mut();
        let a = &mut accounts[i];
        let same = a.viewer == viewer && a.generation == generation;
        if same && game.is_none_or(|(c, s)| a.character == c && a.session == s) {
            return;
        }
        let changed_viewer = !a.viewer.is_empty() && a.viewer != viewer;
        let prior = a.file.is_some();
        let result = if generation != 0 {
            Account::load_owner(dir, account, viewer, game)
        } else {
            let Some((character, session)) = game else {
                return;
            };
            Account::load(dir, account, character, session, viewer)
        };
        match result {
            Ok(mut next) => {
                next.generation = generation;
                if same && a.file == next.file {
                    // A new game document must not interrupt a verified Twitch observation.
                    a.character = next.character;
                    a.session = next.session;
                    a.saved = next.saved;
                    a.new_file = next.new_file;
                    a.reset_game_scope(None);
                } else {
                    *a = next;
                }
            }
            Err(_) => {
                self.error.show(
                    "Não foi possível ler as preferências da Twitch.",
                    "O histórico salvo foi preservado.",
                );
                let (character, session) = game.unwrap_or_default();
                *a = Account {
                    viewer: viewer.into(),
                    slot: account,
                    generation,
                    character: character.into(),
                    session: session.into(),
                    write_failed: true,
                    ..Default::default()
                };
            }
        }
        if generation != 0 && !same && balances::restore(a, account, viewer).is_err() {
            crate::chrome_activity::emit(dir, Some(account), "erro", "lives.saldo.leitura",
                "Falha ao recuperar os saldos da Twitch no SQLite.");
            self.error.show("Não foi possível ler os saldos salvos.", "Aguardando uma nova leitura da Twitch.");
        }
        drop(accounts);
        if changed_viewer {
            self.refresh_profile_chats(account);
        }
        // Verified login changes already clear the slot's balances in publish_twitch_profile.
        if generation == 0 && prior && !same {
            self.clear_twitch_owner_balances(account);
        }
        self.twitch_profile_changed(account);
    }

    fn twitch_profile_changed(&self, account: u8) {
        if self.shown_account.get() == account {
            self.twitch_menu.popdown();
            self.points.list_changed.set(true);
            self.refresh_twitch_feed();
        }
    }

    // The shop, foreground chat, Auto and list can finish out of order.
    pub(crate) fn current_points_read(&self, account: u8, slug: &str, started: Instant) -> bool {
        self.program
            .borrow()
            .get(usize::from(account.wrapping_sub(1)))
            .is_some_and(|a| {
                a.channels
                    .get(slug)
                    .and_then(|l| l.balance_at.max(l.chat_receipt_at))
                    .is_none_or(|at| at <= started)
            })
    }

    pub(super) fn track_points(&self, account: u8, slug: &str, value: u64) {
        let mut accounts = self.program.borrow_mut();
        let Some(state) = accounts.get_mut(usize::from(account.saturating_sub(1))) else {
            return;
        };
        if state.file.is_none() {
            return;
        }
        let scoped = if state.generation != 0 {
            self.twitch_owner(account)
                .is_some_and(|owner| state.matches_owner(&owner))
        } else {
            self.current_auto_balance_scope(account)
                .is_some_and(|s| s.character == state.character && s.session == state.session)
                || (self.account.get() == account
                    && self.shown_account.get() == account
                    && self.direct_points_session().is_some()
                    && self
                        .auto_scope
                        .borrow()
                        .as_ref()
                        .is_some_and(|(c, s)| *c == state.character && *s == state.session)
                    && self.points.viewer.borrow().as_deref() == Some(state.viewer.as_str()))
        };
        if !scoped {
            return;
        }
        let now = Instant::now();
        let reached = state
            .channels
            .get(slug)
            .filter(|_| state.saved.prefs.notify_bonus && state.partners.contains(slug))
            .and_then(|l| l.reached(value, state.saved.prefs.target(), now))
            .map(|o| {
                format!(
                    "Meta atingida · {} de {} h por {} pts",
                    o.package.kind.label(),
                    o.package.hours,
                    grouped_digits(o.cost)
                )
            });
        let was_failed = state.write_failed;
        if state.record(slug, value, now) && !state.save() && !was_failed {
            self.error.show(
                "Não foi possível salvar os pontos.",
                "O saldo atual continua na lista.",
            );
        }
        drop(accounts);
        if let Some(message) = reached {
            self.twitch_alert(account, slug, &message, Some(options::Jump::Store));
        }
    }

    pub(crate) fn twitch_owner_limit(&self, owner: &TwitchOwner) -> usize {
        if self.twitch_owner(owner.account).as_ref() != Some(owner) {
            return 2;
        }
        let accounts = self.program.borrow();
        let a = &accounts[usize::from(owner.account - 1)];
        if a.matches_owner(owner) {
            a.saved.prefs.limit
        } else {
            2
        }
    }

    pub(crate) fn choose_twitch_for_owner(
        &self,
        owner: &TwitchOwner,
        eligible: &BTreeSet<&Stream>,
        running: &BTreeSet<&Stream>,
        manual: bool,
    ) -> Option<BTreeSet<Stream>> {
        if self.twitch_owner(owner.account).as_ref() != Some(owner) {
            return None;
        }
        self.plan_twitch(
            owner.account,
            |a| a.matches_owner(owner),
            eligible,
            running,
            manual,
        )
    }

    pub(crate) fn twitch_limit(&self, scope: &Scope) -> usize {
        let accounts = self.program.borrow();
        let Some(a) = accounts.get(usize::from(scope.account.saturating_sub(1))) else {
            return 2;
        };
        if a.character == scope.character && a.session == scope.session {
            a.saved.prefs.limit
        } else {
            2
        }
    }

    pub(crate) fn choose_twitch(
        &self,
        scope: &Scope,
        eligible: &BTreeSet<&Stream>,
        running: &BTreeSet<&Stream>,
        manual: bool,
    ) -> Option<BTreeSet<Stream>> {
        self.plan_twitch(
            scope.account,
            |a| a.file.is_some() && a.character == scope.character && a.session == scope.session,
            eligible,
            running,
            manual,
        )
    }

    fn plan_twitch(
        &self,
        account: u8,
        matches: impl FnOnce(&Account) -> bool,
        eligible: &BTreeSet<&Stream>,
        running: &BTreeSet<&Stream>,
        manual: bool,
    ) -> Option<BTreeSet<Stream>> {
        let now = Instant::now();
        let mut accounts = self.program.borrow_mut();
        let a = accounts.get_mut(usize::from(account.checked_sub(1)?))?;
        if !matches(a) {
            return None;
        }
        let mut recycle = BTreeSet::new();
        let mut idle = Vec::new();
        // A user-requested two-channel measurement holds the current pair.
        if a.trial.is_some() {
            return Some(a.choose(eligible, running, manual, now));
        }
        for stream in running {
            let Some(Destination::Twitch(slug)) = stream.destination() else {
                continue;
            };
            if self.recycle_twitch(account, &stream.url, now) {
                recycle.insert((*stream).clone());
            }
            if self.stalled_twitch(account, &stream.url)
                && let Some(live) = a.channels.get_mut(slug)
                && live.cooling.is_none_or(|until| until <= now)
                && live
                    .balance_at
                    .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(90))
            {
                live.cooling = Some(now + Duration::from_secs(1800));
                idle.push(slug.to_owned());
                recycle.insert((*stream).clone());
            }
        }
        // A single empty turn retires an expired player even if no alternative is live.
        let mut chosen = a.choose(eligible, running, manual, now);
        if a.rotate_after.is_none_or(|deadline| now >= deadline) {
            a.rotate_after = Some(now + points::INTERVAL);
        }
        chosen.retain(|c| !recycle.contains(c));
        drop(accounts);
        for slug in idle {
            self.twitch_notice(
                account,
                &slug,
                "Sem novos pontos há 13 min. Pausa de 30 min no rodízio.",
            );
        }
        Some(chosen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chrome_lives_auto::Platform as Provider;

    fn stream(slug: &str) -> Stream {
        Stream {
            platform: Provider::Twitch,
            url: format!("https://www.twitch.tv/{slug}"),
        }
    }
    fn data(points: u64) -> Live {
        Live {
            balance: Some(points),
            ..Default::default()
        }
    }
    #[test]
    fn only_the_measured_pair_counts_after_seven_minutes() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let pair = [("a".into(), start), ("b".into(), start)];
        let mut trial = Trial::new(pair, start);
        assert!(trial.sample(at(419), 10).is_none());
        assert!(trial.baseline.is_none());
        assert!(trial.sample(at(420), 20).is_none());
        assert!(trial.sample(at(1199), 60).is_none());
        let measured = trial.sample(at(1200), 72).unwrap();
        assert_eq!(
            measured,
            Measurement {
                points: 52,
                seconds: 780
            }
        );
        assert!(measured.summary().contains("2.0 canais"));
        let mut late = Trial::new(trial.pair.clone(), start);
        assert!(late.sample(at(1000), 80).is_none());
        assert!(late.sample(at(1200), 90).is_none());
        assert_eq!(late.sample(at(1780), 100).unwrap().points, 20);
        let mut a = Account::default();
        a.record("a", 10, start);
        a.record("a", 20, at(50));
        a.record("a", 0, at(55));
        a.clear_gains();
        assert_eq!(a.channels["a"].gained, 10);
    }
    #[test]
    fn rotation_accounts_for_thresholds_membership_offers_and_the_manual_place() {
        let now = Instant::now();
        let (a, b, c, d) = (stream("a"), stream("b"), stream("c"), stream("d"));
        let all = BTreeSet::from([&a, &b, &c, &d]);
        let running = BTreeSet::from([&a, &b]);
        let mut state = Account::default();
        state.channels = BTreeMap::from([
            ("a".into(), data(50)),
            ("b".into(), data(145)),
            ("c".into(), data(100)),
            ("d".into(), data(950)),
        ]);
        let chosen = |s: &Account| s.choose(&all, &running, false, now);
        assert_eq!(
            chosen(&state),
            BTreeSet::from([a.clone(), b.clone()]),
            "margin must exceed 50"
        );
        state.channels.insert("c".into(), data(101));
        assert_eq!(chosen(&state), BTreeSet::from([b.clone(), c.clone()]));
        state.rotate_after = Some(now + points::INTERVAL);
        let peer = BTreeSet::from([&a]);
        let rest = BTreeSet::from([&a, &c]);
        assert_eq!(
            state.choose(&rest, &peer, true, now),
            BTreeSet::from([a.clone()])
        );
        assert_eq!(
            state.choose(&rest, &peer, true, now + points::INTERVAL),
            BTreeSet::from([c.clone()])
        );
        assert_eq!(
            state.choose(&rest, &BTreeSet::new(), true, now),
            BTreeSet::from([c.clone()])
        );
        state.rotate_after = None;
        state.trial = Some(Trial::new(
            [("a".to_owned(), now), ("b".to_owned(), now)],
            now,
        ));
        assert_eq!(chosen(&state), BTreeSet::from([a.clone(), b.clone()]));
        state.trial = None;
        state.channels.get_mut("a").unwrap().tier = 1;
        assert!(chosen(&state).contains(&a));
        state.channels.get_mut("c").unwrap().tier = 1;
        assert_eq!(chosen(&state), BTreeSet::from([a.clone(), c.clone()]));
        state.channels.get_mut("c").unwrap().cooling = Some(now + Duration::from_secs(1800));
        assert_eq!(chosen(&state), BTreeSet::from([a.clone(), b.clone()]));
        let offer = state.channels.get_mut("d").unwrap();
        offer.offers_at = Some(now);
        offer.offers.push(Offer {
            package: Package {
                kind: Kind::Xp,
                hours: 1,
            },
            cost: 300,
            title: "XP PokeIdle".into(),
            available: true,
        });
        assert_eq!(chosen(&state), BTreeSet::from([a.clone(), d.clone()]));
        assert_eq!(
            state.choose(&all, &running, true, now),
            BTreeSet::from([a.clone()])
        );
        state.saved.prefs.limit = 1;
        assert!(state.choose(&all, &running, true, now).is_empty());
        state.saved.prefs.rotation = false;
        state.saved.prefs.excluded.insert("a".into());
        state.channels.get_mut("b").unwrap().points_disabled = true;
        assert_eq!(chosen(&state), BTreeSet::from([c.clone()]));
    }

    #[test]
    fn offline_vacancy_fills_before_rotation_deadline_and_stays_empty_without_an_alternative() {
        let now = Instant::now();
        let (ended, remaining, next) = (stream("ended"), stream("remaining"), stream("next"));
        let mut state = Account::default();
        state.saved.prefs.limit = 2;
        state.saved.prefs.rotation = true;
        state.rotate_after = Some(now + points::INTERVAL);
        state.channels = BTreeMap::from([
            ("ended".into(), data(700)),
            ("remaining".into(), data(500)),
            ("next".into(), data(100)),
        ]);

        assert_eq!(
            state.choose(
                &BTreeSet::from([&remaining, &next]),
                &BTreeSet::from([&ended, &remaining]),
                false,
                now,
            ),
            BTreeSet::from([remaining.clone(), next.clone()]),
            "an unavailable active stream leaves an immediate vacancy even before rotate_after"
        );
        assert_eq!(
            state.choose(
                &BTreeSet::from([&remaining]),
                &BTreeSet::from([&ended, &remaining]),
                false,
                now,
            ),
            BTreeSet::from([remaining]),
            "without another eligible stream, retain the healthy player and leave the slot empty"
        );
        assert_eq!(state.rotate_after, Some(now + points::INTERVAL));
    }
    #[test]
    fn unknown_or_late_reader_cannot_evict_healthy_streams() {
        let now = Instant::now();
        let (a, b, c) = (stream("alpha"), stream("beta"), stream("gamma"));
        let mut state = Account::default();
        state.channels.insert("alpha".into(), data(731));
        state.channels.insert("beta".into(), data(521));
        let chosen = |s: &Account| {
            s.choose(
                &BTreeSet::from([&a, &b, &c]),
                &BTreeSet::from([&a, &b]),
                false,
                now,
            )
        };
        assert_eq!(chosen(&state), BTreeSet::from([a.clone(), b.clone()]));
        state.channels.get_mut("alpha").unwrap().cooling = Some(now + Duration::from_secs(1800));
        assert_eq!(chosen(&state), BTreeSet::from([b.clone(), c.clone()]));
        state.channels.get_mut("alpha").unwrap().cooling = None;
        state.channels.insert("gamma".into(), data(0));
        assert!(chosen(&state).contains(&c));
    }
    #[test]
    fn shop_tracks_the_same_product_for_one_day_without_renewing_old_prices() {
        let mut l = Live::default();
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let offer = |hours, cost| Offer {
            package: Package {
                kind: Kind::Xp,
                hours,
            },
            cost,
            available: true,
            title: format!("pokeAFK +10% XP · {hours}h"),
        };
        assert!(l.replace_offers(vec![offer(1, 300)], t).is_none());
        assert!(
            l.replace_offers(vec![offer(3, 900), offer(1, 300)], at(1))
                .is_none()
        );
        assert_eq!(
            l.replace_offers(vec![offer(1, 350)], at(2)).as_deref(),
            Some("XP 1 h · 300 → 350 pts")
        );
        assert!(l.replace_offers(vec![offer(1, 350)], at(20)).is_none());
        assert!(l.current_offers(at(240)).is_empty());
        assert!(l.changed_price(at(86401)).is_some());
        assert!(l.changed_price(at(86402)).is_none());
    }
    #[test]
    fn shop_links_require_newly_affordable_packages_and_current_partner_balances() {
        let t = Instant::now();
        let one = Package {
            kind: Kind::Xp,
            hours: 1,
        };
        let three = Package {
            kind: Kind::Xp,
            hours: 3,
        };
        let mut a = Account::default();
        for (slug, points) in [("alpha", 299), ("beta", 650), ("gamma", 1100)] {
            let l = a.channels.entry(slug.into()).or_default();
            l.balance_at = Some(t);
            l.balance = Some(points);
            l.replace_offers(
                vec![Offer {
                    package: one,
                    cost: 300,
                    available: true,
                    title: "pokeAFK +10% XP · 1h".into(),
                }],
                t,
            );
        }
        a.partners.extend(["alpha".into(), "beta".into()]);
        let live = &a.channels["alpha"];
        assert_eq!(live.reached(305, None, t).unwrap().package, one);
        assert!(live.reached(299, None, t).is_none());
        assert!(live.reached(999, Some(three), t).is_none());
        assert!(a.channels["beta"].reached(910, None, t).is_none());
        assert!(a.channels["beta"].reached(910, Some(one), t).is_some());
        assert_eq!(a.renewal_channel(Kind::Xp, t), Some(("beta", 650)));
        assert_eq!(a.renewal_channel(Kind::Drop, t), None);
        assert_eq!(
            a.renewal_channel(Kind::Xp, t + Duration::from_secs(91)),
            None
        );
        let beta = a.channels.get_mut("beta").unwrap();
        beta.offers[0].available = false;
        assert_eq!(a.renewal_channel(Kind::Xp, t), None);
    }
    #[test]
    fn package_goal_uses_current_channel_price_then_its_hourly_rate() {
        let now = Instant::now();
        let mut live = data(1200);
        assert_eq!(live.goal(None, now), (4, 150));
        let p = Package {
            kind: Kind::Xp,
            hours: 3,
        };
        assert_eq!(live.goal(Some(p), now), (1, 600));
        live.offers_at = Some(now);
        live.offers.push(Offer {
            package: p,
            cost: 700,
            title: "XP PokeIdle".into(),
            available: true,
        });
        assert_eq!(live.goal(Some(p), now), (1, 200));
        assert_eq!(live.goal(Some(p), now + Duration::from_secs(181)), (1, 600));
        let mut prefs = Preferences {
            target: Some(p),
            ..Default::default()
        };
        assert_eq!(prefs.target(), Some(p));
        prefs.automatic = true;
        prefs.enabled = [false, true, true];
        prefs.hours = [1, 5, 3];
        assert_eq!(
            prefs.target(),
            Some(Package {
                kind: Kind::Capture,
                hours: 5
            })
        );
    }
    #[test]
    fn changing_the_day_only_resets_the_counter_and_never_estimates_credit() {
        let mut state = Account::default();
        let now = Instant::now();
        state.record("a", 100, now);
        state.record("a", 110, now);
        state.gain_day = Some("2001-01-01".to_owned());
        assert!(state.roll_day());
        assert!(!state.roll_day());
        assert_eq!(state.channels["a"].gain_shown, 0);
        assert_eq!(state.channels["a"].balance, Some(110));
        assert_eq!(state.today("a").unwrap().earned, 10);
        let mut live = Live::default();
        for (tier, expected) in [(0, 60), (1, 50), (2, 43), (3, 30), (4, 60)] {
            live.tier = tier;
            assert_eq!(live.minutes_left(120), expected);
        }
    }
    #[test]
    fn repeated_chat_debits_are_distinct_and_estimates_never_grant_hours() {
        use super::super::report::{RecordKind, Report};
        let mut a = Account::default();
        let at = Instant::now();
        let item = Offer {
            available: true,
            cost: 450,
            package: Package {
                kind: Kind::Capture,
                hours: 1,
            },
            title: "pokeAFK +10% Captura · 1h".into(),
        };
        a.partners.insert("alpha".into());
        assert!(!a.record("alpha", 1350, at));
        a.channels
            .get_mut("alpha")
            .unwrap()
            .replace_offers(vec![item.clone()], at);
        assert!(a.record("alpha", 900, at));
        assert!(!a.record("alpha", 900, at));
        let mut another = item.clone();
        another.package.kind = Kind::Xp;
        another.title = "pokeAFK +10% XP · 1h".into();
        a.channels
            .get_mut("alpha")
            .unwrap()
            .replace_offers(vec![item.clone(), another], at);
        assert!(a.record("alpha", 450, at));
        assert!(!a.record("alpha", u64::MAX, at));
        assert!(a.record("alpha", 0, at));
        let report = Report::week(&a, rewards::now()).unwrap();
        assert_eq!(report.records.len(), 3);
        assert_eq!(
            report.records[0].kind,
            RecordKind::Observed(Some(item.package))
        );
        assert_eq!(report.records[1].kind, RecordKind::Observed(None));
        assert!(report.records.iter().all(|r| r.amount == 450));
        assert_eq!(report.sums.spent, 1350);
        assert_eq!(report.hours, [0; 3]);
        assert!(a.saved.ledger.entries.is_empty() && a.saved.ledger.pending.is_none());
        let mut day = a.today("alpha").unwrap().clone();
        assert!(day.valid());
        day.debits[0].estimate.as_mut().unwrap().hours = 2;
        assert!(!day.valid());
        day.debits[0].estimate = None;
        day.debits[0].amount += 1;
        assert!(!day.valid());
    }

    fn chat_test_order() -> rewards::Purchase {
        rewards::Purchase {
            slug: "alpha".into(),
            offer: Offer {
                package: Package {
                    kind: Kind::Xp,
                    hours: 1,
                },
                cost: 300,
                title: "pokeAFK +10% XP · 1h".into(),
                available: true,
            },
        }
    }

    #[test]
    fn chat_receipts_identify_equal_prices_in_either_order_after_reload() {
        use super::super::report::{RecordKind, Report};
        let dir = std::env::temp_dir().join(format!("twitch-chat-{}", glib::uuid_string_random()));
        let load = || Account::load(&dir, 1, "trainer", "session", "chat").unwrap();
        let mut a = load();
        let mut xp = chat_test_order();
        xp.offer.cost = 450;
        let mut capture = xp.clone();
        capture.offer.package.kind = Kind::Capture;
        capture.offer.title = "pokeAFK +10% Captura · 1h".into();
        let at = Instant::now();
        a.partners.insert("alpha".into());
        a.record("alpha", 1500, at);
        a.channels
            .get_mut("alpha")
            .unwrap()
            .replace_offers(vec![xp.offer.clone(), capture.offer.clone()], at);
        assert!(a.record("alpha", 1050, at));
        assert!(a.saved.ledger.entries.is_empty());
        assert!(a.record_chat_receipt(&capture, at));
        assert!(!a.record("alpha", 1050, at));
        assert!(a.record_chat_receipt(&xp, Instant::now()));
        assert_eq!(a.channels["alpha"].balance, Some(1050));
        assert_eq!(load().today("alpha").unwrap().spent, 900);
        assert!(!a.record("alpha", 1050, Instant::now()));
        assert!(a.record("alpha", 600, Instant::now()));
        assert!(!a.record("alpha", 1050, at));
        assert!(!a.record("alpha", 600, Instant::now()));
        assert!(a.save());
        let a = load();
        let w = Report::week(&a, rewards::now()).unwrap();
        assert_eq!(w.sums.spent, 900);
        assert_eq!(w.sums.earned, 0);
        assert_eq!(w.hours, [1, 1, 0]);
        assert_eq!(w.records.len(), 2);
        for order in [xp, capture] {
            assert!(w.records.iter().any(|r| r.slug == "alpha"
                && r.kind == RecordKind::Bonus(order.offer.package)
                && r.amount == 450));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn chat_receipt_preserves_earlier_and_unrelated_debits_and_rolls_back_on_error() {
        use super::super::report::Report;
        let dir = std::env::temp_dir().join(format!("twitch-chat-{}", glib::uuid_string_random()));
        let mut a = Account::load(&dir, 1, "trainer", "session", "chat").unwrap();
        let order = chat_test_order();
        let at = Instant::now();
        let earlier = at - Duration::from_secs(1);
        a.record("alpha", 1500, earlier);
        a.record("alpha", 1200, earlier);
        a.record("beta", 600, at);
        a.record("beta", 300, at);
        let file = a.file.take();
        assert!(!a.record_chat_receipt(&order, at));
        assert!(a.saved.ledger.entries.is_empty());
        assert_eq!(a.today("alpha").unwrap().spent, 300);
        a.file = file;
        assert!(a.record_chat_receipt(&order, at));
        assert!(a.record("alpha", 1100, Instant::now()));
        assert!(a.record("alpha", 800, Instant::now()));
        let day = a.today("alpha").unwrap();
        assert_eq!(day.spent, 700);
        assert_eq!(
            day.debits.iter().map(|d| d.amount).collect::<Vec<_>>(),
            [300, 100]
        );
        assert_eq!(a.today("beta").unwrap().debits.len(), 1);
        assert_eq!(Report::week(&a, rewards::now()).unwrap().sums.spent, 1000);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn chat_receipt_splits_only_its_share_of_a_pending_shop_drop() {
        use super::super::{
            report::Report,
            rewards::{Attempt, Resolution},
        };
        let dir = std::env::temp_dir().join(format!("twitch-chat-{}", glib::uuid_string_random()));
        for (viewer, receipt_first, separate) in [
            ("first", true, false),
            ("last", false, false),
            ("splitfirst", true, true),
            ("splitlast", false, true),
        ] {
            let load = || Account::load(&dir, 1, "trainer", "session", viewer).unwrap();
            let mut a = load();
            let at = Instant::now();
            let attempt = Attempt {
                order: chat_test_order(),
                time: rewards::now(),
                before: 1500,
            };
            let mut chat = chat_test_order();
            chat.offer.cost = 450;
            a.record("alpha", 1500, at);
            a.saved.ledger.pending = Some(attempt.clone());
            if receipt_first {
                assert!(a.record_chat_receipt(&chat, at));
            }
            assert!(a.record("alpha", if separate { 1050 } else { 650 }, Instant::now()));
            if !receipt_first {
                assert!(a.record_chat_receipt(&chat, at));
            }
            if separate {
                assert_eq!(a.today("alpha").unwrap().spent, 450);
                assert!(a.record("alpha", 650, Instant::now()));
            }
            assert_eq!(a.today("alpha").unwrap().held.as_ref().unwrap().amount, 400);
            assert!(a.save());
            let mut a = load();
            assert_eq!(a.saved.ledger.pending.as_ref(), Some(&attempt));
            assert!(a.resolve(&attempt, Resolution::Receipt));
            let a = load();
            let w = Report::week(&a, rewards::now()).unwrap();
            assert_eq!(w.sums.spent, 850);
            assert_eq!(w.hours, [2, 0, 0]);
            assert_eq!(a.today("alpha").unwrap().debits[0].amount, 100);
            assert_eq!(w.records.len(), 3);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn equal_chat_and_pending_shop_are_not_two_debits_until_both_are_confirmed() {
        use super::super::{
            report::Report,
            rewards::{Attempt, Resolution},
        };
        let dir = std::env::temp_dir().join(format!("twitch-chat-{}", glib::uuid_string_random()));
        for (viewer, decision, expected) in [
            ("cancelled", Resolution::Cancelled, 300),
            ("confirmed", Resolution::Receipt, 600),
        ] {
            let load = || Account::load(&dir, 1, "trainer", "session", viewer).unwrap();
            let mut a = load();
            let at = Instant::now();
            let order = chat_test_order();
            let attempt = Attempt {
                order: order.clone(),
                time: rewards::now(),
                before: 1500,
            };
            a.record("alpha", 1500, at);
            a.saved.ledger.pending = Some(attempt.clone());
            a.record("alpha", 1200, Instant::now());
            assert!(a.record_chat_receipt(&order, at));
            assert_eq!(
                Report::week(&load(), rewards::now()).unwrap().sums.spent,
                300
            );
            assert!(a.resolve(&attempt, decision));
            assert_eq!(
                Report::week(&load(), rewards::now()).unwrap().sums.spent,
                expected
            );
            a.record("alpha", 1500 - expected, Instant::now());
            assert!(a.save());
            let week = Report::week(&load(), rewards::now()).unwrap();
            assert_eq!(week.sums.spent, expected);
            assert_eq!(week.records.len() as u64, expected / 300);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn confirmed_chat_spend_is_not_doubled_by_watch_credit_in_the_same_read() {
        use super::super::report::Report;
        let dir = std::env::temp_dir().join(format!("twitch-chat-{}", glib::uuid_string_random()));
        for first in [true, false] {
            let viewer = if first { "first" } else { "last" };
            let mut a = Account::load(&dir, 1, "trainer", "session", viewer).unwrap();
            let at = Instant::now();
            let order = chat_test_order();
            a.record("alpha", 900, at);
            if first {
                assert!(a.record_chat_receipt(&order, at));
            }
            a.record("alpha", 610, Instant::now());
            if !first {
                assert!(a.record_chat_receipt(&order, at));
            }
            let w = Report::week(&a, rewards::now()).unwrap();
            assert_eq!(w.sums.spent, 300);
            assert_eq!(w.records.len(), 1);
            a.record("alpha", 310, Instant::now());
            assert_eq!(a.today("alpha").unwrap().spent, 600);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn chat_and_shop_share_a_drop_with_watch_credit() {
        use super::super::{
            report::Report,
            rewards::{Attempt, Resolution},
        };
        let dir = std::env::temp_dir().join(format!("twitch-chat-{}", glib::uuid_string_random()));
        // The chat response can precede, follow, or fall between the two balance changes.
        for (case, balances) in [
            &[1060, 760][..],
            &[1050, 760],
            &[1200, 760],
            &[1210, 760],
            &[1050, 750],
            &[1200, 750],
            &[760],
            &[750],
        ]
        .iter()
        .enumerate()
        {
            for response in 0..=balances.len() {
                for decision in [Resolution::Receipt, Resolution::Cancelled] {
                    let confirmed = decision == Resolution::Receipt;
                    let viewer = format!("case{case}at{response}ok{confirmed}");
                    let load = || Account::load(&dir, 1, "trainer", "session", &viewer).unwrap();
                    let mut a = load();
                    let at = Instant::now();
                    let attempt = Attempt {
                        order: chat_test_order(),
                        before: 1500,
                        time: rewards::now(),
                    };
                    let mut chat = chat_test_order();
                    chat.offer.cost = 450;
                    a.record("alpha", 1500, at);
                    a.saved.ledger.pending = Some(attempt.clone());
                    for i in 0..=balances.len() {
                        if i == response {
                            assert!(a.record_chat_receipt(&chat, at));
                        }
                        if let Some(&v) = balances.get(i) {
                            assert!(a.record("alpha", v, Instant::now()));
                        }
                    }
                    assert!(a.save());
                    assert!(load().resolve(&attempt, decision));
                    let w = Report::week(&load(), rewards::now()).unwrap();
                    let total = if confirmed || matches!(case, 0 | 2) {
                        750
                    } else {
                        1500 - balances.last().unwrap()
                    };
                    assert_eq!(
                        w.sums.spent, total,
                        "balances={balances:?} receipt={response} confirmed={confirmed}"
                    );
                    assert_eq!(w.records.len(), 2);
                    assert_eq!(w.hours, [if confirmed { 2 } else { 1 }, 0, 0]);
                }
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shop_debit_before_chat_survives_an_equal_late_receipt() {
        chat_after_shop_drop(1210, 300, false);
    }

    #[test]
    fn already_held_shop_does_not_block_a_chat_discounted_by_watch_credit() {
        chat_after_shop_drop(1200, 350, true);
    }

    fn chat_after_shop_drop(first: u64, cost: u64, early: bool) {
        use super::super::{
            report::Report,
            rewards::{Attempt, Resolution},
        };
        let dir = std::env::temp_dir().join(format!("twitch-chat-{}", glib::uuid_string_random()));
        for decision in [Resolution::Receipt, Resolution::Cancelled] {
            let confirmed = decision == Resolution::Receipt;
            let viewer = if confirmed { "receipt" } else { "cancel" };
            let load = || Account::load(&dir, 1, "trainer", "session", viewer).unwrap();
            let mut a = load();
            let attempt = Attempt {
                order: chat_test_order(),
                before: 1500,
                time: rewards::now(),
            };
            let mut chat = chat_test_order();
            chat.offer.cost = cost;
            let at = Instant::now();
            let previous = at - Duration::from_secs(1);
            a.record("alpha", 1500, previous);
            a.saved.ledger.pending = Some(attempt.clone());
            assert!(a.record("alpha", first, previous));
            if early {
                assert!(a.record_chat_receipt(&chat, at));
            }
            assert!(a.record("alpha", first - 300, Instant::now()));
            if !early {
                assert!(a.record_chat_receipt(&chat, at));
            }
            assert!(a.save());
            assert!(load().resolve(&attempt, decision));
            let w = Report::week(&load(), rewards::now()).unwrap();
            let expected = cost + if confirmed { 300 } else { 1500 - first };
            assert_eq!(w.sums.spent, expected);
            assert_eq!(w.records.iter().map(|r| r.amount).sum::<u64>(), expected);
            assert_eq!(w.records.len(), 2);
            assert_eq!(w.hours, [if confirmed { 2 } else { 1 }, 0, 0]);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn chat_matches_each_drop_once_in_any_order() {
        use super::super::{
            report::Report,
            rewards::{Attempt, Resolution},
        };
        let dir = std::env::temp_dir().join(format!("twitch-chat-{}", glib::uuid_string_random()));
        let mut errors = Vec::new();
        for (n, (shop, cost, first, second, observed_shop)) in [
            (300, 350, 290, 280, 280),
            (300, 350, 280, 290, 280),
            (300, 350, 300, 280, 280),
            (300, 350, 280, 300, 280),
            (350, 300, 290, 280, 290),
            (350, 300, 280, 290, 290),
            (350, 300, 300, 280, 300),
            (350, 300, 280, 300, 300),
            (300, 350, 350, 300, 300),
            (300, 350, 340, 300, 300),
            (300, 350, 300, 350, 300),
            (300, 350, 290, 350, 290),
            (350, 300, 300, 350, 350),
            (350, 300, 350, 300, 350),
            (350, 300, 340, 300, 340),
            (350, 300, 290, 350, 350),
        ]
        .into_iter()
        .enumerate()
        {
            for reply in 0..3 {
                for decision in [Resolution::Receipt, Resolution::Cancelled] {
                    for midnight in [false, true] {
                        let confirmed = decision == Resolution::Receipt;
                        let user = format!("c{n}r{reply}ok{confirmed}day{midnight}");
                        let load = || Account::load(&dir, 1, "trainer", "session", &user).unwrap();
                        let mut a = load();
                        let mut order = chat_test_order();
                        order.offer.cost = shop;
                        let attempt = Attempt {
                            order,
                            before: 1500,
                            time: rewards::now(),
                        };
                        let mut chat = chat_test_order();
                        chat.offer.cost = cost;
                        let at = Instant::now();
                        a.record("alpha", 1500, at);
                        a.saved.ledger.pending = Some(attempt.clone());
                        if reply == 0 {
                            assert!(a.record_chat_receipt(&chat, at));
                        }
                        assert!(a.record("alpha", 1500 - first, at));
                        if reply == 1 {
                            assert!(a.record_chat_receipt(&chat, at));
                        }
                        if midnight {
                            let yesterday = glib::DateTime::now_local()
                                .unwrap()
                                .add_days(-1)
                                .unwrap()
                                .format("%F")
                                .unwrap()
                                .to_string();
                            let (_, rows) = a.saved.daily.pop_first().unwrap();
                            a.saved.daily.insert(yesterday, rows);
                        }
                        assert!(a.record(
                            "alpha",
                            1500 - first - second,
                            at + Duration::from_millis(1)
                        ));
                        if reply == 2 {
                            assert!(a.record_chat_receipt(&chat, at));
                        }
                        assert!(a.save());
                        assert!(load().resolve(&attempt, decision));
                        let w = Report::week(&load(), rewards::now()).unwrap();
                        assert!(a.channels["alpha"].chat_costs.is_empty());
                        assert_eq!(w.hours, [if confirmed { 2 } else { 1 }, 0, 0]);
                        let expected = cost + if confirmed { shop } else { observed_shop };
                        if w.sums.spent != expected
                            || w.records.len() != 2
                            || w.records.iter().map(|r| r.amount).sum::<u64>() != expected
                        {
                            errors.push(format!("shop={shop} chat={cost} drops={first},{second} reply={reply} midnight={midnight} confirmed={confirmed} got={} want={expected} records={}",w.sums.spent,w.records.len()));
                        }
                    }
                }
            }
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn two_chat_receipts_do_not_pay_for_a_cancelled_shop_order() {
        use super::super::{
            report::Report,
            rewards::{Attempt, Resolution},
        };
        let dir = std::env::temp_dir().join(format!("twitch-chat-{}", glib::uuid_string_random()));
        let load = || Account::load(&dir, 1, "trainer", "session", "twochats").unwrap();
        let mut a = load();
        let at = Instant::now();
        let chat = chat_test_order();
        let attempt = Attempt {
            order: chat.clone(),
            before: 1500,
            time: rewards::now(),
        };
        a.record("alpha", 1500, at);
        a.saved.ledger.pending = Some(attempt.clone());
        assert!(a.record_chat_receipt(&chat, at));
        assert!(a.record_chat_receipt(&chat, at));
        assert!(a.record("alpha", 1200, Instant::now()));
        assert!(a.record("alpha", 900, Instant::now()));
        assert!(a.resolve(&attempt, Resolution::Cancelled));
        let w = Report::week(&load(), rewards::now()).unwrap();
        assert_eq!(w.sums.spent, 600);
        assert_eq!(w.records.len(), 2);
        assert!(a.channels["alpha"].chat_costs.is_empty());
        assert!(a.record("alpha", 600, Instant::now()));
        assert_eq!(a.today("alpha").unwrap().spent, 900);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn two_chats_include_a_late_receipt_after_the_shop_pair_was_reversed() {
        use super::super::{
            report::Report,
            rewards::{Attempt, Resolution},
        };
        let dir = std::env::temp_dir().join(format!("twitch-chat-{}", glib::uuid_string_random()));
        for (i, (cost, first, second)) in [(300, 290, 300), (350, 300, 350), (350, 290, 340)]
            .into_iter()
            .enumerate()
        {
            for late_first in [false, true] {
                for confirmed in [false, true] {
                    let user = format!("late{i}r{late_first}s{confirmed}");
                    let load = || Account::load(&dir, 1, "trainer", "session", &user).unwrap();
                    let mut a = load();
                    let at = Instant::now();
                    let attempt = Attempt {
                        order: chat_test_order(),
                        before: 1500,
                        time: rewards::now(),
                    };
                    let mut chat = chat_test_order();
                    chat.offer.cost = cost;
                    a.record("alpha", 1500, at);
                    a.saved.ledger.pending = Some(attempt.clone());
                    if !late_first {
                        assert!(a.record_chat_receipt(&chat, at));
                    }
                    assert!(a.record("alpha", 1500 - first, at + Duration::from_millis(1)));
                    let later = at + Duration::from_millis(2);
                    assert!(a.record(
                        "alpha",
                        1500 - first - second,
                        at + Duration::from_millis(3)
                    ));
                    if late_first {
                        assert!(a.record_chat_receipt(&chat, at));
                    }
                    let file = a.file.take();
                    assert!(!a.record_chat_receipt(&chat, later));
                    assert_eq!(a.saved.ledger.entries.len(), 1);
                    a.file = file;
                    assert!(a.record_chat_receipt(&chat, later));
                    assert!(a.save());
                    let mut a = load();
                    assert!(a.resolve(
                        &attempt,
                        if confirmed {
                            Resolution::Receipt
                        } else {
                            Resolution::Cancelled
                        }
                    ));
                    let w = Report::week(&load(), rewards::now()).unwrap();
                    assert_eq!(w.sums.spent, 2 * cost + if confirmed { 300 } else { 0 });
                    assert_eq!(w.records.len(), if confirmed { 3 } else { 2 });
                    assert_eq!(w.hours, [if confirmed { 3 } else { 2 }, 0, 0]);
                }
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reversed_chat_pair_moves_the_confirmed_amount_to_the_observation_day() {
        use super::super::{
            report::Report,
            rewards::{Attempt, Resolution},
        };
        let dir = std::env::temp_dir().join(format!("twitch-chat-{}", glib::uuid_string_random()));
        let load = || Account::load(&dir, 1, "trainer", "session", "midnight").unwrap();
        let mut a = load();
        let at = Instant::now();
        let today = glib::DateTime::now_local().unwrap();
        let yesterday = today
            .add_days(-1)
            .unwrap()
            .format("%F")
            .unwrap()
            .to_string();
        let prior =
            glib::DateTime::from_local(today.year(), today.month(), today.day_of_month(), 0, 0, 0.)
                .unwrap()
                .to_unix() as u64
                - 1;
        let attempt = Attempt {
            order: chat_test_order(),
            before: 1500,
            time: prior,
        };
        let mut chat = chat_test_order();
        chat.offer.cost = 350;
        a.record("alpha", 1500, at);
        a.saved.ledger.pending = Some(attempt.clone());
        assert!(a.record("alpha", 1200, at));
        let (_, mut rows) = a.saved.daily.pop_first().unwrap();
        rows.get_mut("alpha").unwrap().held.as_mut().unwrap().time = prior;
        a.channels
            .get_mut("alpha")
            .unwrap()
            .shop_first
            .as_mut()
            .unwrap()
            .0
            .time = prior;
        a.saved.daily.insert(yesterday.clone(), rows);
        assert!(a.record_chat_receipt(&chat, at));
        let second_time = rewards::now();
        assert!(a.record("alpha", 850, at + Duration::from_millis(1)));
        assert!(a.save());
        assert!(load().resolve(&attempt, Resolution::Receipt));
        let a = load();
        assert_eq!(a.saved.daily[&yesterday]["alpha"].spent, 300);
        assert_eq!(a.today("alpha").unwrap().spent, 350);
        let w = Report::week(&a, rewards::now()).unwrap();
        assert_eq!(w.records.len(), 2);
        assert!(w.records.iter().any(|r| r.time == prior && r.amount == 300));
        assert!(
            w.records
                .iter()
                .any(|r| r.time >= second_time && r.amount == 350)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn check_late_chat_history(full: bool, third: Option<u64>, decision: rewards::Resolution) {
        use super::super::{
            report::Report,
            rewards::{Attempt, Resolution},
        };
        let dir = std::env::temp_dir().join(format!("twitch-chat-{}", glib::uuid_string_random()));
        let load = || Account::load(&dir, 1, "trainer", "session", "preserve").unwrap();
        let mut a = load();
        let now = rewards::now();
        let at = Instant::now();
        let attempt = Attempt {
            order: chat_test_order(),
            before: 1500,
            time: now,
        };
        let mut chat = chat_test_order();
        chat.offer.cost = 350;
        a.record("alpha", 1500, at);
        let (count, history) = if full { (256, 2560) } else { (0, 0) };
        if full {
            let day = a.day(local_day().unwrap(), "alpha");
            day.spent = history;
            day.shop_spent = Some(0);
            for t in 0..count {
                day.push_debit(
                    Debit {
                        amount: 10,
                        time: now - 300 + t as u64,
                        estimate: None,
                        observed_at: None,
                    },
                    false,
                );
            }
        }
        a.saved.ledger.pending = Some(attempt.clone());
        assert!(a.record_chat_receipt(&chat, at));
        assert!(a.record("alpha", 1200, at + Duration::from_millis(1)));
        let second = at + Duration::from_millis(2);
        assert!(a.record("alpha", 850, at + Duration::from_millis(3)));
        if let Some(net) = third {
            assert!(a.record("alpha", 850 - net, at + Duration::from_millis(4)));
        }
        assert!(a.record_chat_receipt(&chat, second));
        let day = a.today("alpha").unwrap();
        if full {
            assert_eq!(day.debits.len(), count);
            assert_eq!(day.debits[0].time, now - 300);
        }
        assert!(a.channels["alpha"].chat_costs.is_empty());
        let mut restored = load();
        assert!(restored.resolve(&attempt, decision));
        let a = load();
        let w = Report::week(&a, rewards::now()).unwrap();
        let confirmed = decision == Resolution::Receipt;
        let shop_spend = if confirmed || third.is_some() { 300 } else { 0 };
        assert_eq!(w.sums.spent, history + 700 + shop_spend);
        assert_eq!(w.records.len(), count + 2 + usize::from(shop_spend > 0));
        assert_eq!(w.hours, [if confirmed { 3 } else { 2 }, 0, 0]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn late_chat_uses_a_free_third_debit_before_changing_the_shop() {
        for decision in [rewards::Resolution::Receipt, rewards::Resolution::Cancelled] {
            for drop in [350, 340, 290] {
                check_late_chat_history(false, Some(drop), decision);
            }
        }
    }

    #[test]
    fn rematching_at_the_daily_capacity_keeps_the_oldest_debit() {
        check_late_chat_history(true, None, rewards::Resolution::Cancelled);
    }

    #[test]
    fn watch_credit_can_fund_the_redeemed_chat_bonus() {
        use super::super::report::Report;
        let dir = std::env::temp_dir().join(format!("twitch-chat-{}", glib::uuid_string_random()));
        let load = || Account::load(&dir, 1, "trainer", "session", "viewer").unwrap();
        let mut a = load();
        let at = Instant::now();
        let mut chat = chat_test_order();
        chat.offer.cost = 450;
        a.record("alpha", 445, at);
        assert!(a.record_chat_receipt(&chat, at));
        assert!(a.record("alpha", 5, Instant::now()));
        assert!(a.save());
        let w = Report::week(&load(), rewards::now()).unwrap();
        assert_eq!(w.sums.spent, 450);
        assert_eq!(w.records.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn chat_receipts_match_exact_drops_out_of_order() {
        use super::super::report::Report;
        let dir = std::env::temp_dir().join(format!("twitch-chat-{}", glib::uuid_string_random()));
        let load = || Account::load(&dir, 1, "trainer", "session", "viewer").unwrap();
        let mut a = load();
        let at = Instant::now();
        a.record("alpha", 1500, at);
        let mut chat = chat_test_order();
        assert!(a.record_chat_receipt(&chat, at));
        chat.offer.cost = 450;
        assert!(a.record_chat_receipt(&chat, at));
        assert!(a.record("alpha", 1050, Instant::now()));
        assert!(a.record("alpha", 750, Instant::now()));
        assert_eq!(Report::week(&a, rewards::now()).unwrap().sums.spent, 750);
        assert!(a.channels["alpha"].chat_costs.is_empty());
        assert!(a.record("alpha", 300, Instant::now()));
        assert!(a.save());
        assert_eq!(
            Report::week(&load(), rewards::now()).unwrap().sums.spent,
            1200
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn receipt_splits_a_combined_chat_drop_and_preserves_the_later_balance() {
        use super::super::{
            report::{RecordKind, Report},
            rewards::{Attempt, Resolution},
        };
        let dir =
            std::env::temp_dir().join(format!("twitch-review-{}", glib::uuid_string_random()));
        crate::private_dir(&dir).unwrap();
        let now = Instant::now();
        let order = chat_test_order();
        let load = || Account::load(&dir, 1, "trainer", "restart", "combined").unwrap();
        let mut a = load();
        let attempt = Attempt {
            order,
            time: rewards::now(),
            before: 900,
        };
        a.record("alpha", 900, now);
        a.saved.ledger.pending = Some(attempt.clone());
        a.record("alpha", 150, now);
        assert!(a.save());
        let pending = Report::week(&a, rewards::now()).unwrap();
        assert_eq!(
            pending.records[0].amount, 750,
            "no assumed receipt while pending"
        );
        assert!(a.resolve(&attempt, Resolution::Receipt));
        assert_eq!(a.channels["alpha"].balance, Some(150));
        let a = load();
        let r = Report::week(&a, rewards::now()).unwrap();
        assert_eq!(r.records.iter().map(|d| d.amount).sum::<u64>(), 750);
        assert_eq!(r.sums.spent, 750);
        assert_eq!(r.records.len(), 2);
        assert!(
            r.records
                .iter()
                .any(|d| d.kind == RecordKind::Observed(None) && d.amount == 450)
        );
        assert_eq!(r.hours, [1, 0, 0]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn midnight_receipt_and_observation_share_one_accounting_day() {
        use super::super::{
            report::Report,
            rewards::{Attempt, Resolution},
        };
        let dir =
            std::env::temp_dir().join(format!("twitch-review-{}", glib::uuid_string_random()));
        crate::private_dir(&dir).unwrap();
        let now = Instant::now();
        let order = chat_test_order();
        let midnight = glib::DateTime::from_local(2026, 12, 7, 0, 0, 0.)
            .unwrap()
            .to_unix() as u64;
        let mut a = Account::load(&dir, 1, "trainer", "session", "midnight").unwrap();
        let attempt = Attempt {
            order,
            time: midnight - 1,
            before: 900,
        };
        a.record("alpha", 900, now);
        a.saved.ledger.pending = Some(attempt.clone());
        a.record("alpha", 600, now);
        let (_, mut rows) = a.saved.daily.pop_first().unwrap();
        rows.get_mut("alpha").unwrap().held.as_mut().unwrap().time = midnight + 1;
        a.saved.daily.insert("2026-12-07".to_owned(), rows);
        assert!(a.resolve(&attempt, Resolution::Receipt));
        let w = Report::week(&a, midnight + 6 * 86400 + 3600).unwrap();
        assert_eq!(w.sums.spent, 300);
        assert_eq!(w.records.len(), 1);
        assert_eq!(w.records[0].time, midnight + 1);
        let last = Report::week(&a, midnight + 7 * 86400).unwrap();
        assert_eq!(last.sums.spent, 300);
        assert_eq!(
            Report::week(&a, midnight + 7 * 86400 + 2)
                .unwrap()
                .sums
                .spent,
            0
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reporting_a_redemption_keeps_the_observed_spend_without_inventing_a_receipt() {
        use super::super::{
            report::{RecordKind, Report},
            rewards::{Attempt, Resolution},
        };
        let dir =
            std::env::temp_dir().join(format!("twitch-review-{}", glib::uuid_string_random()));
        crate::private_dir(&dir).unwrap();
        let now = Instant::now();
        let order = chat_test_order();
        let load = || Account::load(&dir, 1, "trainer", "session", "reported").unwrap();
        let mut a = load();
        let attempt = Attempt {
            order,
            time: rewards::now(),
            before: 900,
        };
        a.record("alpha", 900, now);
        a.saved.ledger.pending = Some(attempt.clone());
        a.record("alpha", 600, now);
        assert!(a.save());
        assert!(load().resolve(&attempt, Resolution::Reported));
        let a = load();
        let w = Report::week(&a, rewards::now()).unwrap();
        assert_eq!(a.saved.ledger.entries[0].source, None);
        assert!(
            w.records.iter().any(|r| r.slug == "alpha"
                && r.kind == RecordKind::Observed(None)
                && r.amount == 300)
        );
        assert_eq!(w.records.iter().map(|r| r.amount).sum::<u64>(), 300);
        assert_eq!(w.sums.spent, 300);
        assert_eq!(w.hours, [1, 0, 0]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn uncertain_shop_never_consumes_independent_chat_debits() {
        use super::super::{
            report::Report,
            rewards::{Attempt, Resolution},
        };
        let dir =
            std::env::temp_dir().join(format!("twitch-review-{}", glib::uuid_string_random()));
        crate::private_dir(&dir).unwrap();
        let now = Instant::now();
        let order = chat_test_order();
        let read = |a: &Account| {
            Report::week(a, rewards::now())
                .unwrap()
                .records
                .iter()
                .map(|r| r.amount)
                .collect::<Vec<_>>()
        };
        let load = |viewer| Account::load(&dir, 1, "trainer", "restart", viewer).unwrap();
        let mut a = load("independent");
        let attempt = Attempt {
            order,
            time: rewards::now(),
            before: 1500,
        };
        a.record("alpha", 1500, now);
        a.saved.ledger.pending = Some(attempt.clone());
        a.record("alpha", 1050, now);
        a.record("alpha", 600, now);
        assert_eq!(read(&a), [450, 450]);
        assert!(a.save());
        let mut a = load("independent");
        assert!(a.resolve(&attempt, Resolution::Cancelled));
        assert_eq!(read(&load("independent")), [450, 450]);
        for (who, decision) in [
            ("rejected", Resolution::Cancelled),
            ("notsent", Resolution::NotSent),
            ("approved", Resolution::Receipt),
        ] {
            let mut a = load(who);
            a.record("alpha", 1500, now);
            a.saved.ledger.pending = Some(attempt.clone());
            a.record("alpha", 1200, now);
            a.record("alpha", 750, now);
            a.record("alpha", 300, now);
            assert_eq!(read(&a), [450, 450]);
            assert!(a.save());
            let mut a = load(who);
            let file = a.file.take();
            assert!(!a.resolve(&attempt, decision));
            assert_eq!(a.saved.ledger.pending.as_ref(), Some(&attempt));
            assert_eq!(read(&a), [450, 450]);
            a.file = file;
            assert!(a.resolve(&attempt, decision));
            let a = load(who);
            assert_eq!(read(&a), [300, 450, 450]);
            assert_eq!(a.today("alpha").unwrap().spent, 1200);
            assert_eq!(
                a.saved.ledger.entries.len(),
                usize::from(decision == Resolution::Receipt)
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn verified_viewer_adopts_only_the_exact_legacy_hold_after_cold_login() {
        let dir = std::env::temp_dir().join(format!("twitch-owner-{}", glib::uuid_string_random()));
        let mut old = Account::load(&dir, 1, "trainer", "before", "alpha").unwrap();
        old.saved.prefs.limit = 1;
        old.saved.ledger.pending = Some(rewards::Attempt {
            order: chat_test_order(),
            time: rewards::now(),
            before: 1500,
        });
        let now = Instant::now();
        old.record("alpha", 1500, now);
        old.record("alpha", 1050, now);
        let original = old.file.unwrap();
        let bytes = serde_json::to_vec(&old.saved).unwrap();
        std::fs::write(&original, &bytes).unwrap();
        let load =
            |slot, viewer: &str, game| Account::load_owner(&dir, slot, viewer, game).unwrap();
        let mut cold = load(1, "alpha", None);
        assert!(!cold.file.as_ref().unwrap().exists());
        assert!(cold.character.is_empty() && cold.session.is_empty() && cold.scope.is_none());
        for (slot, viewer, character) in [
            (2, "alpha", "trainer"),
            (1, "beta", "trainer"),
            (1, "alpha", "other"),
        ] {
            let state = load(slot, viewer, Some((character, "new")));
            assert!(state.saved.ledger.pending.is_none() && state.saved.daily.is_empty());
        }
        let mut bound = load(1, "alpha", Some(("trainer", "new")));
        assert_eq!(bound.file, cold.file);
        assert!(
            !cold.save(),
            "the cold login cannot replace a migrated hold"
        );
        assert_eq!(bound.saved.prefs.limit, 1);
        assert_eq!(bound.saved.ledger.pending, old.saved.ledger.pending);
        assert_eq!(
            bound.today("alpha").unwrap().held.as_ref().unwrap().amount,
            450
        );
        bound.saved.prefs.favorites.insert("live".into());
        assert!(bound.save());
        let restored = load(1, "alpha", None);
        assert!(restored.saved.prefs.favorites.contains("live"));
        assert_eq!(restored.saved.ledger.pending, old.saved.ledger.pending);
        assert_eq!(std::fs::read(original).unwrap(), bytes);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn auto_follow_is_opt_in_and_once_per_viewer_even_after_restart() {
        let dir = std::env::temp_dir().join(format!("twitch-follow-{}", glib::uuid_string_random()));
        let mut a = Account::load_owner(&dir, 1, "viewer", None).unwrap();
        let mut owner = TwitchOwner { account: 1, viewer: "viewer".into(), generation: 1 };
        a.generation = 1;
        a.partners.insert("alpha".into());
        assert!(!a.claim_follow(&owner, "alpha"));
        a.saved.prefs.auto_follow = true;
        assert!(!a.claim_follow(&owner, "other"));
        owner.generation = 2;
        assert!(!a.claim_follow(&owner, "alpha"));
        owner.generation = 1;
        a.saved.prefs.excluded.insert("alpha".into());
        assert!(!a.claim_follow(&owner, "alpha"));
        a.saved.prefs.excluded.clear();
        assert!(a.claim_follow(&owner, "alpha"));
        let mut reopened = Account::load_owner(&dir, 1, "viewer", None).unwrap();
        reopened.generation = 1;
        reopened.partners.insert("alpha".into());
        assert!(reopened.saved.prefs.auto_follow);
        assert!(!reopened.claim_follow(&owner, "alpha"));
        for (slot, viewer) in [(1,"another"), (2,"viewer")] {
            let other = Account::load_owner(&dir, slot, viewer, None).unwrap();
            assert!(!other.saved.prefs.auto_follow && other.saved.follow_handled.is_empty());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn verified_profiles_survive_game_changes_and_never_merge() {
        let dir = std::env::temp_dir().join(format!("twitch-owner-{}", glib::uuid_string_random()));
        let mut legacy = Account::load(&dir, 1, "other", "before", "viewer").unwrap();
        legacy.saved.prefs.favorites.insert("other".into());
        assert!(legacy.save());
        let mut new = Account::load_owner(&dir, 1, "viewer", None).unwrap();
        let mut owner = TwitchOwner {
            account: 1,
            viewer: "viewer".into(),
            generation: 1,
        };
        new.generation = owner.generation;
        assert!(new.matches_owner(&owner));
        owner.generation += 1;
        assert!(!new.matches_owner(&owner));
        new.saved.prefs.limit = 1;
        assert!(new.save());
        let restored = Account::load_owner(&dir, 1, "viewer", Some(("other", "new"))).unwrap();
        assert_eq!(restored.file, new.file);
        assert_eq!(restored.saved.prefs.limit, 1);
        assert!(restored.saved.prefs.favorites.is_empty());
        for (slot, viewer) in [(1, "another"), (2, "viewer")] {
            let other = Account::load_owner(&dir, slot, viewer, None).unwrap();
            assert_ne!(other.file, new.file);
            assert_eq!(other.saved.prefs.limit, 2);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn disconnected_writes_preserve_legacy_hold_and_fresh_activity_once() {
        let dir = std::env::temp_dir().join(format!("twitch-cold-{}", glib::uuid_string_random()));
        let mut old = Account::load(&dir, 1, "trainer", "before", "alpha").unwrap();
        let attempt = rewards::Attempt {
            order: chat_test_order(),
            time: rewards::now(),
            before: 1500,
        };
        let now = Instant::now();
        old.saved.ledger.pending = Some(attempt.clone());
        old.record("alpha", 1500, now);
        old.record("alpha", 1200, now);
        old.record("alpha", 1210, now);
        assert!(old.save());
        let old_path = old.file.unwrap();
        let bytes = std::fs::read(&old_path).unwrap();
        let load = |game| Account::load_owner(&dir, 1, "alpha", game).unwrap();
        let mut cold = load(None);
        cold.saved.prefs.limit = 1;
        assert!(cold.record_chest_click("alpha"));
        cold.record("alpha", 1210, now);
        cold.record("alpha", 1230, now);
        assert!(cold.save());
        let mut active = load(Some(("trainer", "first")));
        assert_eq!(active.saved.ledger.pending.as_ref(), Some(&attempt));
        assert_eq!(
            active.today("alpha").unwrap().held.as_ref().unwrap().amount,
            300
        );
        assert!(active.resolve(&attempt, rewards::Resolution::Cancelled));
        for game in [
            None,
            Some(("trainer", "again")),
            Some(("other", "second")),
            Some(("trainer", "return")),
        ] {
            let state = load(game);
            let day = state.today("alpha").unwrap();
            assert_eq!((day.earned, day.spent, day.chests), (30, 300, 1));
            assert!(day.held.is_none() && state.saved.ledger.pending.is_none());
            assert_eq!(state.saved.prefs.limit, 1);
        }
        assert_eq!(std::fs::read(old_path).unwrap(), bytes);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn paid_consent_does_not_cross_characters_even_after_reopen() {
        let dir = std::env::temp_dir().join(format!("twitch-paid-{}", glib::uuid_string_random()));
        let load = |game| Account::load_owner(&dir, 1, "alpha", game).unwrap();
        let mut a = load(Some(("trainer", "first")));
        a.saved.prefs.automatic = true;
        a.saved.prefs.authorized = vec![chat_test_order()];
        a.saved.prefs.limit = 1;
        assert!(a.save());
        assert!(load(None).saved.prefs.automatic);
        assert!(load(Some(("trainer", "again"))).saved.prefs.automatic);
        let other = Account::load(&dir, 1, "other", "second", "alpha").unwrap();
        assert!(!other.saved.prefs.automatic && other.saved.prefs.authorized.is_empty());
        for game in [None, Some(("other", "again")), Some(("trainer", "return"))] {
            let state = load(game);
            assert!(!state.saved.prefs.automatic && state.saved.prefs.authorized.is_empty());
            assert_eq!(state.saved.prefs.limit, 1);
            assert!(state.saved.prefs.rotation && state.saved.prefs.auto_chest);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn previously_linked_legacy_profile_is_not_counted_twice() {
        let dir =
            std::env::temp_dir().join(format!("twitch-linked-{}", glib::uuid_string_random()));
        let mut old = Account::load(&dir, 1, "trainer", "before", "alpha").unwrap();
        assert!(old.record_chest_click("alpha"));
        let viewer = Account::profile_file(&dir, 1, "alpha", None).unwrap();
        std::fs::hard_link(old.file.unwrap(), viewer).unwrap();
        for _ in 0..2 {
            let bound = Account::load_owner(&dir, 1, "alpha", Some(("trainer", "new"))).unwrap();
            assert_eq!(bound.today("alpha").unwrap().chests, 1);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn atomic_save_after_legacy_link_keeps_the_newer_profile_once() {
        let dir =
            std::env::temp_dir().join(format!("twitch-atomic-{}", glib::uuid_string_random()));
        let mut old = Account::load(&dir, 1, "trainer", "before", "alpha").unwrap();
        old.saved.prefs.automatic = true;
        old.saved.prefs.authorized = vec![chat_test_order()];
        assert!(old.record_chest_click("alpha"));
        let legacy = old.file.unwrap();
        let viewer = Account::profile_file(&dir, 1, "alpha", None).unwrap();
        std::fs::hard_link(&legacy, &viewer).unwrap();
        let mut unbound = Account::load_owner(&dir, 1, "alpha", None).unwrap();
        assert!(unbound.record_chest_click("alpha"));
        let original = std::fs::read(&legacy).unwrap();
        for _ in 0..2 {
            let bound = Account::load_owner(&dir, 1, "alpha", Some(("trainer", "new"))).unwrap();
            assert_eq!(bound.today("alpha").unwrap().chests, 2);
            assert!(!bound.saved.prefs.automatic && bound.saved.prefs.authorized.is_empty());
        }
        assert_eq!(original, std::fs::read(legacy).unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn detached_legacy_hold_cannot_be_silently_discarded() {
        let dir = std::env::temp_dir().join(format!("twitch-hold-{}", glib::uuid_string_random()));
        let mut old = Account::load(&dir, 1, "trainer", "before", "alpha").unwrap();
        old.saved.ledger.pending = Some(rewards::Attempt {
            order: chat_test_order(),
            time: rewards::now(),
            before: 1500,
        });
        assert!(old.save());
        let legacy = old.file.unwrap();
        let viewer = Account::profile_file(&dir, 1, "alpha", None).unwrap();
        std::fs::hard_link(&legacy, &viewer).unwrap();
        let mut copy = Account::load_owner(&dir, 1, "alpha", None).unwrap();
        copy.saved.ledger.pending = None;
        assert!(copy.record_chest_click("alpha"));
        let files = || [&legacy, &viewer].map(|p| std::fs::read(p).unwrap());
        let before = files();
        assert!(Account::load_owner(&dir, 1, "alpha", Some(("trainer", "new"))).is_err());
        assert_eq!(files(), before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn detached_profile_must_preserve_unitemized_spend_outside_the_shop() {
        let dir =
            std::env::temp_dir().join(format!("twitch-totals-{}", glib::uuid_string_random()));
        let mut old = Account::load(&dir, 1, "trainer", "before", "alpha").unwrap();
        let date = local_day().unwrap();
        let day = old.day(date.clone(), "alpha");
        day.debits = vec![
            Debit {
                time: rewards::now(),
                amount: 10,
                estimate: None,
                observed_at: None
            };
            256
        ];
        day.spent = 2860;
        day.shop_spent = Some(0);
        assert!(old.save());
        let legacy = old.file.unwrap();
        let viewer = Account::profile_file(&dir, 1, "alpha", None).unwrap();
        std::fs::hard_link(&legacy, &viewer).unwrap();
        let mut copy = Account::load_owner(&dir, 1, "alpha", None).unwrap();
        copy.day(date, "alpha").shop_spent = Some(300);
        assert!(copy.save());
        let files = || [&legacy, &viewer].map(|p| std::fs::read(p).unwrap());
        let before = files();
        assert!(Account::load_owner(&dir, 1, "alpha", Some(("trainer", "new"))).is_err());
        assert_eq!(files(), before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn conflicting_payment_journals_are_never_overwritten() {
        let dir =
            std::env::temp_dir().join(format!("twitch-conflict-{}", glib::uuid_string_random()));
        let mut old = Account::load(&dir, 1, "trainer", "old", "alpha").unwrap();
        let mut viewer = Account::load_owner(&dir, 1, "alpha", None).unwrap();
        for (state, before) in [(&mut old, 1500), (&mut viewer, 1200)] {
            state.saved.ledger.pending = Some(rewards::Attempt {
                order: chat_test_order(),
                time: rewards::now(),
                before,
            });
            assert!(state.save());
        }
        let read = || [&old, &viewer].map(|a| std::fs::read(a.file.as_ref().unwrap()).unwrap());
        let before = read();
        assert!(Account::load_owner(&dir, 1, "alpha", Some(("trainer", "new"))).is_err());
        assert_eq!(before, read());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn game_scope_loss_revokes_quotes_but_keeps_verified_readings() {
        let mut a = Account::default();
        a.generation = 1;
        let old = a.owner.clone();
        let now = Instant::now();
        let live = a.channels.entry("alpha".into()).or_default();
        live.balance = Some(500);
        live.balance_at = Some(now);
        live.tier = 2;
        live.replace_offers(vec![chat_test_order().offer], now);
        a.game_until[0] = Some(500);
        a.reset_game_scope(None);
        assert!(!Rc::ptr_eq(&old, &a.owner));
        assert!(a.scope.is_none() && a.game_until[0].is_none());
        assert!(a.channels["alpha"].current_offers(now).is_empty());
        assert_eq!(a.channels["alpha"].recent_balance(now), Some(500));
        assert_eq!(a.channels["alpha"].tier, 2);
    }

    #[test]
    fn private_preferences_restart_without_auth_or_fake_points() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "hub-twitch-program-{}-{}",
            std::process::id(),
            glib::uuid_string_random()
        ));
        let mut state = Account::load(&dir, 1, "trainer", "session-a", "alpha").unwrap();
        state.saved.prefs.added.insert("manual".into());
        state.saved.prefs.removed.insert("removed".into());
        state.saved.prefs.limit = 1;
        let now = Instant::now();
        assert!(!state.record("a", 500, now));
        assert!(!state.record("a", 500, now));
        assert!(state.record("a", 510, now));
        assert_eq!(state.channels["a"].gain_shown, 10);
        assert!(state.record("a", 0, now));
        assert_eq!(state.channels["a"].gain_shown, 0);
        assert!(state.save());
        let path = state.file.unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("session-a") && !text.contains("alpha") && !text.contains("trainer")
        );
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let restored = Account::load(&dir, 1, "trainer", "new", "alpha").unwrap();
        assert_eq!(restored.saved.prefs.limit, 1);
        assert!(restored.saved.prefs.added.contains("manual"));
        assert!(restored.saved.prefs.removed.contains("removed"));
        let mut invalid = restored.saved.prefs.clone();
        invalid.removed.insert("manual".into());
        assert!(!invalid.valid());
        invalid.removed.remove("manual");
        invalid.added.insert("https://example.org".into());
        assert!(!invalid.valid());
        assert_eq!(restored.today("a").unwrap().earned, 10);
        assert_eq!(restored.today("a").unwrap().spent, 510);
        assert!(restored.channels.is_empty());
        for (i, c, v) in [
            (2, "trainer", "alpha"),
            (1, "other", "alpha"),
            (1, "trainer", "beta"),
        ] {
            let other = Account::load(&dir, i, c, "fresh", v).unwrap();
            assert!(other.saved.daily.is_empty());
            assert_eq!(other.saved.prefs.limit, 2);
            assert!(other.saved.prefs.added.is_empty() && other.saved.prefs.removed.is_empty());
        }
        std::fs::write(&path, "{\"prefs\":{\"limit\":3}}").unwrap();
        assert!(Account::load(&dir, 1, "trainer", "new", "alpha").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
