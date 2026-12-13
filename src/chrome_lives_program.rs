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
    pub limit: usize,
    pub rotation: bool,
    pub minimum: bool,
    pub target: Option<Package>,
    pub favorites: BTreeSet<String>,
    pub excluded: BTreeSet<String>,
    pub gains: Gains,
    pub auto_chest: bool,
    pub notify_chest: bool,
    pub notify_bonus: bool,
    pub notify_chat: bool,
    pub quiet: bool,
    pub automatic: bool,
    pub order: [Kind; 3],
    pub enabled: [bool; 3],
    pub hours: [u8; 3],
    pub authorized: Vec<super::rewards::Purchase>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            limit: 2,
            rotation: true,
            minimum: true,
            target: None,
            favorites: Default::default(),
            excluded: Default::default(),
            gains: Gains::Watching,
            auto_chest: true,
            notify_chest: true,
            notify_bonus: true,
            notify_chat: true,
            quiet: false,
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
            && self
                .favorites
                .iter()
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
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Saved {
    pub prefs: Preferences,
    pub daily: BTreeMap<String, BTreeMap<String, Day>>,
    pub ledger: super::rewards::Ledger,
    pub serial: u64,
}
#[derive(Default)]
pub(super) struct Live {
    pub balance: Option<u64>,
    pub gain_shown: u64,
    pub balance_at: Option<Instant>,
    // 1..=3 are explicit Twitch levels, 4 is subscribed with no stated level.
    pub tier: u8,
    pub points_disabled: bool,
    pub offers: Vec<Offer>,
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
    pub chat_notices: BTreeMap<(String, u8), Instant>,
    pub notices: std::collections::VecDeque<(String, String, String)>,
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
        if !saved.prefs.valid()
            || !saved.ledger.valid()
            || saved
                .daily
                .values()
                .any(|items| !items.keys().all(|n| valid_slug(n)))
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
    pub(super) fn credit_chest(&mut self, slug: &str) -> bool {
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
        let Some(day) = local_day() else { return false };
        if self.gain_day.as_ref() == Some(&day) {
            return false;
        }
        let reset = self.gain_day.replace(day).is_some();
        if reset {
            self.clear_gains();
        }
        reset
    }
    fn record(&mut self, slug: &str, value: u64, now: Instant) -> bool {
        self.roll_day();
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
        } else {
            live.gain_shown = 0;
        }
        let Some(date) = self.gain_day.clone() else {
            return false;
        };
        let day = self.day(date, slug);
        day.earned = day.earned.saturating_add(value.saturating_sub(old));
        day.spent = day.spent.saturating_add(old.saturating_sub(value));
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
    fn hourly(&self, kind: Kind, now: Instant) -> u64 {
        self.current_offers(now)
            .iter()
            .filter(|o| o.available && o.package.kind == kind)
            .min_by_key(|o| o.package.hours)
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
        let unknown = Live::default();
        let mut kept = Vec::new();
        let mut waiting = Vec::new();
        for &stream in eligible {
            let Some(Destination::Twitch(slug)) = stream.destination() else {
                continue;
            };
            let live = self.channels.get(slug).unwrap_or(&unknown);
            if prefs.excluded.contains(slug) || live.points_disabled {
                continue;
            }
            let entry = (live.rank(prefs.target(), now), stream);
            if running.contains(stream) {
                kept.push(entry)
            } else {
                waiting.push(entry)
            }
        }
        if prefs.rotation {
            waiting.sort_by_key(|v| v.0);
            kept.sort_by_key(|v| v.0);
        }
        kept.truncate(limit);
        let mut waiting = waiting.into_iter();
        kept.extend(waiting.by_ref().take(limit - kept.len()));
        if prefs.rotation {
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
        if self.shown_account.get() == account {
            self.twitch_menu.popdown();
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
        let goal = state.saved.prefs.target();
        let tier = |a: &Account| {
            a.channels.get(slug).and_then(|l| {
                (l.balance.is_some()
                    && l.current_offers(now)
                        .iter()
                        .any(|o| o.available && goal.is_none_or(|p| p == o.package)))
                .then(|| l.goal(goal, now).0)
            })
        };
        let old = tier(state);
        let was_failed = state.write_failed;
        if state.record(slug, value, Instant::now()) && !state.save() && !was_failed {
            self.error.show(
                "Não foi possível salvar os pontos.",
                "O saldo atual continua na lista.",
            );
        }
        let reached =
            state.saved.prefs.notify_bonus && old.zip(tier(state)).is_some_and(|(a, b)| b > a);
        drop(accounts);
        if reached {
            self.twitch_notice(account, slug, "Você atingiu a meta de pontos");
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
    fn private_preferences_restart_without_auth_or_fake_points() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "hub-twitch-program-{}-{}",
            std::process::id(),
            glib::uuid_string_random()
        ));
        let mut state = Account::load(&dir, 1, "trainer", "session-a", "alpha").unwrap();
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
        }
        std::fs::write(&path, "{\"prefs\":{\"limit\":3}}").unwrap();
        assert!(Account::load(&dir, 1, "trainer", "new", "alpha").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
