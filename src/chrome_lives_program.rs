// Idleterino d98ba6bb platforms/twitch.js:248–358,524–598,981–1063.
// The installed 0.3.90 adds package targets and the 50-point switching margin.
use super::*;
use crate::chrome_lives_auto::{Channel as Stream, Destination, Scope};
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

#[derive(Clone, Serialize, Deserialize)]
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
    pub auto_chest: bool,
    pub notify_chest: bool,
    pub notify_bonus: bool,
    pub notify_chat: bool,
    pub quiet: bool,
    pub sleep_mode: bool,
    pub keep_awake: bool,
    pub automatic: bool,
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
            auto_chest: true,
            notify_chest: true,
            notify_bonus: true,
            notify_chat: true,
            quiet: false,
            sleep_mode: false,
            keep_awake: false,
            automatic: false,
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
            && (!self.automatic || self.enabled.contains(&true) && !self.authorized.is_empty())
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
                <= self
                    .spent
                    .saturating_sub(self.shop_spent.unwrap_or_default())
            && self.shop_spent.unwrap_or_default() <= self.spent
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Saved {
    pub prefs: Preferences,
    pub daily: BTreeMap<String, BTreeMap<String, Day>>,
    pub ledger: super::rewards::Ledger,
    pub measurement: Option<Measurement>,
    pub serial: u64,
}
#[derive(Default)]
pub(super) struct Live {
    pub balance: Option<u64>,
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
    pub viewer: String,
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
    pub game_sample: Option<u64>,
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
    pub(super) fn load(
        dir: &Path,
        account: u8,
        character: &str,
        session: &str,
        viewer: &str,
    ) -> io::Result<Self> {
        let checksum = glib::compute_checksum_for_string(
            glib::ChecksumType::Sha256,
            format!("{account}:{}:{character}:{viewer}", character.len()),
        )
        .ok_or_else(|| io::Error::other("hash do perfil"))?;
        let folder = dir.join("twitch");
        crate::private_dir(&folder)?;
        let file = folder.join(format!("c{account}-{checksum}.json"));
        let saved: Saved = match std::fs::read(&file) {
            Ok(bytes) if bytes.len() <= 2 * 1024 * 1024 => serde_json::from_slice(&bytes)?,
            Ok(_) => return Err(io::Error::other("histórico acima do limite")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Saved::default(),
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
                    && (p.order.offer.cost..=p.before).contains(&d.amount)
                    && d.estimate.is_none()
            }) && held.next().is_none()
        });
        if !matching_hold
            || !saved.prefs.valid()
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
            viewer: viewer.into(),
            character: character.into(),
            session: session.into(),
            saved,
            ..Self::default()
        })
    }
    pub(super) fn save(&mut self) -> bool {
        let was = self.saved.serial;
        let result = (|| -> io::Result<()> {
            let file = self
                .file
                .as_ref()
                .ok_or_else(|| io::Error::other("perfil indisponível"))?;
            // A stale toolbar must never erase a pending redemption written by another one.
            use std::os::unix::fs::OpenOptionsExt;
            let guard = std::fs::File::options()
                .create(true)
                .read(true)
                .write(true)
                .truncate(false)
                .mode(0o600)
                .open(file.with_extension("lock"))?;
            guard.try_lock().map_err(io::Error::other)?;
            let serial = match std::fs::read(file) {
                Ok(bytes) if bytes.len() <= 2 * 1024 * 1024 => {
                    serde_json::from_slice::<Saved>(&bytes)?.serial
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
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
    pub(super) fn record(&mut self, slug: &str, value: u64, now: Instant) -> bool {
        self.roll_day();
        if value > rewards::MAX_POINTS {
            return false;
        }
        let t = rewards::now();
        let estimate = self.check_outside(slug, value, now, t);
        let live = self.channels.entry(slug.into()).or_default();
        live.balance_at = Some(now);
        let Some(old) = live.balance.replace(value) else {
            return false;
        };
        if old == value {
            return false;
        }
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
        // A single sample can include both the order and a chat redemption.
        // Keep the whole drop intact until we know whether the order was sent.
        let hold = self.saved.ledger.pending.as_ref().is_some_and(|p| {
            p.order.slug == slug
                && p.before == old
                && old.saturating_sub(value) >= p.order.offer.cost
        }) && !self
            .saved
            .daily
            .values()
            .any(|rows| rows.get(slug).is_some_and(|d| d.held.is_some()));
        let day = self.day(date, slug);
        day.earned = day.earned.saturating_add(value.saturating_sub(old));
        if value < old {
            let amount = old - value;
            // Attribute a Hub debit to the day the balance changed, even across midnight.
            // For legacy days the report can only reconcile old receipts by date.
            if day.spent == 0 {
                day.shop_spent = Some(0);
            }
            day.spent = day.spent.saturating_add(amount);
            let debit = Debit {
                time: t,
                amount,
                estimate,
            };
            if hold {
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
        let p = self.balance.unwrap_or_default();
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
            missing: self.balance.is_none(),
            no_bonus: !self.current_offers(now).iter().any(|o| o.available),
            tier,
            left,
        }
    }
}

impl Account {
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
        if !valid_slug(&viewer) {
            return;
        }
        let Some(dir) = self.auto_dir.as_deref() else {
            return;
        };
        let i = usize::from(account - 1);
        let mut accounts = self.program.borrow_mut();
        let a = &mut accounts[i];
        if a.character == character && a.viewer == viewer && a.session == session {
            return;
        }
        let prior = a.file.is_some();
        let changed_viewer = !a.viewer.is_empty() && a.viewer != viewer;
        *a = match Account::load(dir, account, character, session, &viewer) {
            Ok(state) => state,
            Err(_) => {
                self.error.show(
                    "Não foi possível ler as preferências da Twitch.",
                    "O histórico salvo foi preservado.",
                );
                Account {
                    viewer,
                    character: character.into(),
                    session: session.into(),
                    write_failed: true,
                    ..Default::default()
                }
            }
        };
        drop(accounts);
        if changed_viewer {
            self.refresh_profile_chats(account);
        }
        if self.shown_account.get() == account {
            self.twitch_menu.popdown();
            self.points.list_changed.set(true);
            self.refresh_twitch_feed();
        }
        if prior {
            self.clear_auto_balance_history(account, Platform::Twitch);
            if self.shown_account.get() == account && self.account.get() == account {
                self.clear_platform_balance_history(Platform::Twitch);
                if self
                    .selected
                    .borrow()
                    .as_ref()
                    .is_some_and(|c| c.platform == Platform::Twitch)
                {
                    self.invalidate_chat_balance()
                }
            }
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
                    .and_then(|l| l.balance_at)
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
        let scoped = self
            .current_auto_balance_scope(account)
            .is_some_and(|s| s.character == state.character && s.session == state.session)
            || (self.account.get() == account
                && self.shown_account.get() == account
                && self.direct_points_session().is_some()
                && self
                    .auto_scope
                    .borrow()
                    .as_ref()
                    .is_some_and(|(c, s)| *c == state.character && *s == state.session)
                && self.points.viewer.borrow().as_deref() == Some(state.viewer.as_str()));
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
        let now = Instant::now();
        let mut accounts = self.program.borrow_mut();
        let a = accounts.get_mut(usize::from(scope.account.checked_sub(1)?))?;
        if a.file.is_none() || a.character != scope.character || a.session != scope.session {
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
            if self.recycle_twitch(scope.account, &stream.url, now) {
                recycle.insert((*stream).clone());
            }
            if self.stalled_twitch(scope.account, &stream.url)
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
                scope.account,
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
