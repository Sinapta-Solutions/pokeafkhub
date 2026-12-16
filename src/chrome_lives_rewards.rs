// Idleterino d98ba6bb platforms/twitch.js:245–329,360–499 and installed 0.3.90:498–572,
// 685–830,924–1055. Only an offer actually seen for the account can authorize a cost.
use super::{
    program::{Account, HOURS, Kind, Live, Offer, Package},
    store::RequestTarget,
    *,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

pub(super) fn now() -> u64 {
    std::time::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_secs()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Purchase {
    pub slug: String,
    pub offer: Offer,
}
impl Purchase {
    pub(super) fn valid(&self) -> bool {
        program::valid_slug(&self.slug) && self.offer.valid() && self.offer.available
    }
    pub(super) fn label(&self) -> String {
        let p = self.offer.package;
        format!(
            "{} · {} · {} h · {} pts",
            self.slug,
            p.kind.label(),
            p.hours,
            grouped_digits(self.offer.cost)
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Attempt {
    pub order: Purchase,
    pub time: u64,
    pub before: u64,
}

// Idleterino 0.3.10 twitch.js:363–384 and 0.3.90:414–451. A balance drop is
// a hint, never a receipt. Keep it outside the ledger and renewal decisions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Outside {
    pub slug: String,
    pub observed_at: Instant,
    pub time: u64,
    pub spent: u64,
    pub packages: Vec<Package>,
    alternatives: Vec<Package>,
    before: [Option<u64>; 3],
}

impl Outside {
    pub(super) fn current(&self, time: u64) -> bool {
        self.time <= time && time - self.time <= 1800
    }
    fn select(&mut self, until: [Option<u64>; 3]) {
        let mut growth = 0;
        let mut best = None;
        for p in &self.alternatives {
            let i = p.kind as usize;
            let previous = self.time.max(self.before[i].unwrap_or(0));
            let extra = until[i].unwrap_or(0).saturating_sub(previous);
            if extra > growth + 300 {
                best = Some(*p);
                growth = extra;
            }
        }
        if let Some(p) = best.filter(|_| growth > 1800) {
            self.packages[0] = p;
            self.alternatives.clear();
        }
    }
}

// At most twelve distinct offers. Packages can repeat, in nondecreasing duration order.
fn matching_packages(
    offers: &[Offer],
    spent: u64,
    target: Option<Kind>,
) -> Option<(Vec<Package>, Vec<Package>)> {
    if spent < 100 {
        return None;
    }
    let mut options: Vec<_> = offers
        .iter()
        .filter(|o| o.available && o.cost <= spent + 60)
        .collect();
    options.sort_by_key(|o| o.package.hours);
    let score = |packages: &[Package]| {
        packages
            .iter()
            .map(|p| 100 + p.kind as usize - 10 * usize::from(Some(p.kind) == target))
            .sum::<usize>()
    };
    let mut best: Vec<Package> = vec![];
    let mut singles = vec![];
    let mut stack = vec![(0, 0, Vec::new())];
    while let Some((i, sum, list)) = stack.pop() {
        if sum >= spent {
            if list.len() == 1 {
                singles.push(list[0]);
            }
            if best.is_empty() || score(&list) < score(&best) {
                best = list;
            }
        } else if list.len() < 4 && (best.is_empty() || list.len() < best.len()) {
            for j in (i..options.len()).rev() {
                let item = options[j];
                if sum + item.cost <= spent + 60 {
                    let mut next = list.clone();
                    next.push(item.package);
                    stack.push((j, sum + item.cost, next));
                }
            }
        }
    }
    (!best.is_empty()).then_some((best, singles))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Entry {
    pub time: u64,
    pub package: Package,
    pub source: Option<(String, u64)>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Ledger {
    pub pending: Option<Attempt>,
    pub entries: Vec<Entry>,
}
pub(super) const MAX_POINTS: u64 = 2_147_483_647;
const WEEK: u64 = 7 * 86400;
const RESERVE: u64 = 48 * 3600;
impl Ledger {
    pub(super) fn valid(&self) -> bool {
        let safe_time = |v: u64| v > 0 && v <= 253402300799;
        self.pending.as_ref().is_none_or(|a| {
            a.order.valid()
                && safe_time(a.time)
                && (a.order.offer.cost..=MAX_POINTS).contains(&a.before)
        }) && self.entries.len() <= 4096
            && self.entries.iter().all(|e| {
                safe_time(e.time)
                    && HOURS.contains(&e.package.hours)
                    && e.source.as_ref().is_none_or(|(slug, cost)| {
                        program::valid_slug(slug) && (1..=MAX_POINTS).contains(cost)
                    })
            })
            && self
                .entries
                .windows(2)
                .all(|pair| pair[0].time <= pair[1].time)
    }
    pub(super) fn intervals(&self, kind: Kind) -> Vec<(u64, u64)> {
        let mut result: Vec<(u64, u64)> = vec![];
        for e in self.entries.iter().filter(|e| e.package.kind == kind) {
            let duration = u64::from(e.package.hours) * 3600;
            if let Some(last) = result.last_mut().filter(|n| n.1 >= e.time) {
                last.1 = last
                    .1
                    .saturating_add(duration)
                    .min(e.time.saturating_add(RESERVE));
            } else {
                result.push((e.time, e.time.saturating_add(duration)));
            }
        }
        result
    }
}

impl Live {
    pub(super) fn recent_balance(&self, at: Instant) -> Option<u64> {
        self.balance.filter(|&n| {
            n <= MAX_POINTS
                && !self.points_disabled
                && self.balance_at.is_some_and(|seen| {
                    at.saturating_duration_since(seen) < Duration::from_secs(90)
                })
        })
    }
    pub(super) fn safe_offer(&self, package: Package, at: Instant) -> Option<&Offer> {
        let all = self.current_offers(at);
        let offer = all.iter().find(|o| o.available && o.package == package)?;
        (!all
            .iter()
            .any(|other| other.cost == offer.cost && other.package != package))
        .then_some(offer)
    }
}

impl Account {
    pub(super) fn check_outside(
        &mut self,
        slug: &str,
        after: u64,
        at: Instant,
        time: u64,
    ) -> Option<Package> {
        if !self.partners.contains(slug) || self.saved.ledger.pending.is_some() {
            return None;
        }
        let live = self.channels.get(slug)?;
        let spent = live.recent_balance(at)?.checked_sub(after)?;
        let goal = self.saved.prefs.target().map(|p| p.kind);
        let (packages, alternatives) = matching_packages(live.current_offers(at), spent, goal)?;
        // An ambiguous price or a combination does not identify one specific reward.
        let estimate = (packages.len() == 1 && alternatives.len() == 1).then(|| packages[0]);
        self.outside.retain(|d| d.current(time));
        self.outside.push_front(Outside {
            slug: slug.into(),
            observed_at: at,
            time,
            spent,
            packages,
            alternatives,
            before: self.game_until,
        });
        self.outside.truncate(8);
        estimate
    }
    pub(super) fn update_outside(&mut self, seen: u64) {
        for change in &mut self.outside {
            if change.alternatives.len() > 1 && change.current(seen) {
                change.select(self.game_until);
            }
        }
    }

    fn game_end(&self, kind: Kind, t: u64) -> Option<u64> {
        self.game_until[kind as usize].filter(|&end| {
            end > t && self.game_sample[kind as usize].is_some_and(|s| {
                s <= t && (t - s < 600 || (self.scope.is_none() && self.generation != 0 && !self.character.is_empty()))
            })
        })
    }

    fn purchase_end(&self, kind: Kind, t: u64) -> Option<u64> {
        self.saved
            .ledger
            .intervals(kind)
            .into_iter()
            .find(|&(start, end)| start <= t && t < end)
            .map(|r| r.1)
    }

    // Idleterino activeBonuses: the game's current timer takes precedence.
    pub(super) fn display_end(&self, kind: Kind, t: u64) -> Option<u64> {
        self.game_end(kind, t)
            .or_else(|| self.purchase_end(kind, t))
    }

    // A shorter timer must never make a paid renewal eligible earlier.
    pub(super) fn ends(&self, kind: Kind, t: u64) -> Option<u64> {
        self.game_end(kind, t).max(self.purchase_end(kind, t))
    }

    pub(super) fn room(&self, p: Package, t: u64) -> bool {
        self.ends(p.kind, t).unwrap_or(t).saturating_sub(t) + u64::from(p.hours) * 3600 <= RESERVE
    }
    pub(super) fn all_offers(&self, at: Instant) -> Vec<Purchase> {
        let mut result = vec![];
        for slug in &self.partners {
            if let Some(c) = self.channels.get(slug).filter(|c| !c.points_disabled) {
                for offer in c.current_offers(at) {
                    if c.safe_offer(offer.package, at) == Some(offer) {
                        result.push(Purchase {
                            slug: slug.clone(),
                            offer: offer.clone(),
                        });
                    }
                }
            }
        }
        result
    }
    // Idleterino renderer/app.js:641–669,1357–1396. Keep one current price per partner.
    pub(super) fn next_bonuses<'a>(
        &self,
        prices: &'a [Purchase],
        at: Instant,
    ) -> Vec<(&'a Purchase, u64)> {
        let target = self.saved.prefs.target();
        let mut list: Vec<_> = self
            .partners
            .iter()
            .filter_map(|slug| {
                let amount = self.channels.get(slug)?.recent_balance(at)?;
                let order = prices
                    .iter()
                    .filter(|p| {
                        p.slug == *slug
                            && p.offer.cost > 0
                            && target.is_none_or(|goal| goal == p.offer.package)
                    })
                    .min_by_key(|p| p.offer.cost)?;
                Some((order, amount))
            })
            .collect();
        list.sort_by_key(|(_, amount)| std::cmp::Reverse(*amount));
        list
    }
    pub(super) fn can_pay(&self, order: &Purchase, at: Instant) -> bool {
        self.partners.contains(&order.slug)
            && self.channels.get(&order.slug).is_some_and(|l| {
                l.safe_offer(order.offer.package, at) == Some(&order.offer)
                    && l.recent_balance(at).is_some_and(|b| b >= order.offer.cost)
            })
    }
    // Prefer the requested duration, then nearest, then shorter. A more expensive
    // fallback is never authorized by permission for a different package or channel.
    fn payers(&self, kind: Kind, at: Instant, less: Option<&Purchase>) -> Vec<Purchase> {
        let mut payers = vec![];
        let prefs = &self.saved.prefs;
        let want = prefs.hours[kind as usize];
        for slug in &self.partners {
            if prefs.excluded.contains(slug) {
                continue;
            }
            let Some(live) = self.channels.get(slug) else {
                continue;
            };
            let Some(balance) = live.recent_balance(at) else {
                continue;
            };
            let best = live
                .current_offers(at)
                .iter()
                .filter(|o| {
                    o.package.kind == kind
                        && live.safe_offer(o.package, at) == Some(*o)
                        && prefs
                            .authorized
                            .iter()
                            .any(|p| p.slug == *slug && p.offer == **o)
                })
                .min_by_key(|o| (o.package.hours.abs_diff(want), o.package.hours));
            let Some(offer) = best else { continue };
            let available = balance
                .saturating_sub(less.filter(|q| q.slug == *slug).map_or(0, |q| q.offer.cost));
            if available >= offer.cost {
                payers.push(Purchase {
                    slug: slug.clone(),
                    offer: offer.clone(),
                });
            }
        }
        payers.sort_by_key(|p| {
            (
                p.offer.package.hours != want,
                std::cmp::Reverse(self.channels[&p.slug].balance),
            )
        });
        payers
    }
    pub(super) fn next_auto(&self, at: Instant, t: u64) -> Option<Purchase> {
        let prefs = &self.saved.prefs;
        if !prefs.automatic || self.saved.ledger.pending.is_some() || self.write_failed {
            return None;
        }
        let mut above = vec![];
        for kind in prefs
            .order
            .into_iter()
            .filter(|k| prefs.enabled[*k as usize])
        {
            let ready = self
                .ends(kind, t)
                .is_none_or(|end| end <= t.saturating_add(300))
                && self.failed_attempt[kind as usize]
                    .is_none_or(|v| at.saturating_duration_since(v) >= Duration::from_secs(120))
                && !self
                    .saved
                    .ledger
                    .entries
                    .iter()
                    .rev()
                    .any(|p| p.package.kind == kind && t.saturating_sub(p.time) < 600);
            if ready {
                let mut payers = self.payers(kind, at, None);
                if payers
                    .iter()
                    .any(|p| p.offer.package.hours == prefs.hours[kind as usize])
                {
                    payers.retain(|p| p.offer.package.hours == prefs.hours[kind as usize]);
                }
                let viable = |p: &Purchase| self.failed_shops.get(&p.slug).is_none_or(|u| *u <= at);
                if payers.iter().any(viable) {
                    payers.retain(viable);
                }
                if let Some(order) = payers.into_iter().find(|p| {
                    self.room(p.offer.package, t)
                        && above.iter().all(|priority| {
                            self.payers(*priority, at, None).is_empty()
                                || !self.payers(*priority, at, Some(p)).is_empty()
                        })
                }) {
                    return Some(order);
                }
            }
            above.push(kind);
        }
        None
    }

    pub(super) fn record_bonus(&mut self, entry: Entry) -> bool {
        let old = self.saved.ledger.entries.clone();
        let cutoff = entry.time.saturating_sub(WEEK + RESERVE + 86400);
        self.saved.ledger.entries.retain(|p| p.time >= cutoff);
        self.saved.ledger.entries.push(entry);
        self.saved.ledger.entries.sort_by_key(|e| e.time);
        if self.saved.ledger.valid() && self.save() {
            true
        } else {
            self.saved.ledger.entries = old;
            false
        }
    }
    pub(super) fn resolve(&mut self, attempt: &Attempt, decision: Resolution) -> bool {
        if self.saved.ledger.pending.as_ref() != Some(attempt) {
            return false;
        }
        let prefs = self.saved.prefs.automatic;
        let slug = &attempt.order.slug;
        let mut receipt_time = attempt.time;
        let held = self.saved.daily.iter_mut().find_map(|(date, rows)| {
            let day = rows.get_mut(slug)?;
            day.held.as_ref()?;
            let backup = (date.clone(), day.clone());
            let mut debit = day.held.take()?;
            // Idleterino twitch.js:377–382. Only a receipt offsets the observed drop.
            // A manual confirmation has no amount or origin in the bonus ledger.
            if decision == Resolution::Receipt {
                receipt_time = debit.time;
                let cost = attempt.order.offer.cost;
                // A watch credit may have reduced the net drop. Only a receipt
                // establishes the full cost. Cancellation keeps the observed amount.
                day.spent = day.spent.saturating_add(cost.saturating_sub(debit.amount));
                debit.amount = debit.amount.saturating_sub(cost);
                if let Some(total) = &mut day.shop_spent {
                    *total = total.saturating_add(cost);
                }
            }
            if debit.amount > 0 {
                day.push_debit(debit, true);
            }
            Some(backup)
        });
        self.saved.ledger.pending = None;
        let ok = if decision == Resolution::Receipt && held.is_none() {
            // A same-price chat receipt may have already consumed the only visible drop.
            self.record_chat_receipt(&attempt.order, Instant::now())
        } else if matches!(decision, Resolution::Receipt | Resolution::Reported) {
            self.record_bonus(Entry {
                time: receipt_time,
                package: attempt.order.offer.package,
                source: (decision == Resolution::Receipt)
                    .then(|| (attempt.order.slug.clone(), attempt.order.offer.cost)),
            })
        } else {
            if decision == Resolution::Cancelled {
                self.saved.prefs.automatic = false;
            }
            self.save()
        };
        if !ok {
            if let Some((date, day)) = held {
                self.saved
                    .daily
                    .entry(date)
                    .or_default()
                    .insert(slug.clone(), day);
            }
            self.saved.ledger.pending = Some(attempt.clone());
            self.saved.prefs.automatic = prefs;
        } else if let Some(live) = self.channels.get_mut(slug) {
            live.chat_during_shop = 0;
            live.shop_first = None;
            live.paired_chat = None;
        }
        ok
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Resolution {
    Receipt,
    Reported,
    Cancelled,
    NotSent,
}

#[derive(Default)]
pub(super) struct Queue {
    pub(super) selection: Cell<u64>,
    pub(super) busy: Cell<bool>,
    pub(super) checked: Cell<Option<Instant>>,
    #[cfg(test)]
    pub(super) sample: RefCell<Option<String>>,
    #[cfg(test)]
    pub(super) sends: Cell<usize>,
    #[cfg(test)]
    pub(super) repeat_chat_before_receipt: Cell<bool>,
    pub(super) waiting: RefCell<VecDeque<Request>>,
}
#[derive(Clone)]
pub(super) struct Request {
    pub(super) target: RequestTarget,
    pub(super) order: Purchase,
    pub(super) revision: u64,
    pub(super) manual: Option<options::Profile>,
    pub(super) queued: Instant,
}

#[cfg(test)]
mod tests {
    use super::*;
    fn offer(kind: Kind, hours: u8, cost: u64) -> Offer {
        Offer {
            package: Package { kind, hours },
            cost,
            title: format!("pokeAFK +10% {} · {hours}h", kind.label()),
            available: true,
        }
    }
    fn make(state: &mut Account, slug: &str, amount: u64, list: Vec<Offer>, time: Instant) {
        state.partners.insert(slug.into());
        state.channels.insert(
            slug.into(),
            Live {
                offers: list,
                offers_at: Some(time),
                balance: Some(amount),
                balance_at: Some(time),
                ..Default::default()
            },
        );
        state.saved.prefs.authorized = state.all_offers(time);
    }
    #[test]
    fn outside_drop_uses_store_prices_but_never_confirms_spending() {
        let mut a = Account::default();
        let at = Instant::now();
        let t = now();
        let mut gone = offer(Kind::Xp, 1, 500);
        gone.available = false;
        make(
            &mut a,
            "alpha",
            5000,
            vec![
                offer(Kind::Xp, 10, 3000),
                offer(Kind::Drop, 3, 3000),
                offer(Kind::Capture, 1, 450),
                gone,
            ],
            at,
        );
        a.check_outside("alpha", 4901, at, t);
        a.check_outside("alpha", 4500, at, t);
        a.check_outside("alpha", 4611, at, t);
        a.check_outside("alpha", 2750, at, t);
        a.check_outside("alpha", 2000, at + Duration::from_secs(91), t);
        a.check_outside("beta", 2000, at, t);
        assert!(a.outside.is_empty());
        a.check_outside("alpha", 3260, at, t);
        assert_eq!(
            a.outside[0].packages,
            vec![
                Package {
                    kind: Kind::Capture,
                    hours: 1
                };
                4
            ]
        );
        a.check_outside("alpha", 2000, at, t);
        assert_eq!(a.outside[0].packages[0].kind, Kind::Xp);
        a.game_until[Kind::Drop as usize] = Some(t + 3 * 3600);
        a.update_outside(t + 30);
        assert_eq!(a.outside[0].packages[0].kind, Kind::Drop);
        a.game_until[Kind::Xp as usize] = Some(t + 10 * 3600);
        a.update_outside(t + 90);
        assert_eq!(
            a.outside[0].packages[0].kind,
            Kind::Drop,
            "later boost must not reassign a resolved alternative"
        );
        a.game_until[Kind::Xp as usize] = None;
        assert!(!a.outside[0].current(t + 1801));
        a.saved.prefs.target = Some(Package {
            kind: Kind::Drop,
            hours: 3,
        });
        a.check_outside("alpha", 2010, at, t + 40);
        assert_eq!(a.outside[0].packages[0].kind, Kind::Drop);
        assert!(a.saved.ledger.entries.is_empty() && a.saved.ledger.pending.is_none());
        assert!(a.saved.daily.is_empty());
        assert!(a.ends(Kind::Xp, t).is_none());
    }

    #[test]
    fn next_bonuses_use_the_selected_offer_once_per_current_partner() {
        let mut s = Account::default();
        let t = Instant::now();
        make(
            &mut s,
            "a",
            700,
            vec![offer(Kind::Xp, 3, 800), offer(Kind::Capture, 1, 300)],
            t,
        );
        make(&mut s, "b", 840, vec![offer(Kind::Xp, 3, 800)], t);
        make(&mut s, "old", 2000, vec![offer(Kind::Xp, 3, 800)], t);
        s.channels.get_mut("old").unwrap().balance_at = None;
        let prices = s.all_offers(t);
        let list = s.next_bonuses(&prices, t);
        assert_eq!(
            list.iter()
                .map(|(p, v)| (p.slug.as_str(), p.offer.cost, *v))
                .collect::<Vec<_>>(),
            vec![("b", 800, 840), ("a", 300, 700)]
        );
        s.saved.prefs.target = Some(Package {
            kind: Kind::Xp,
            hours: 3,
        });
        let list = s.next_bonuses(&prices, t);
        assert_eq!(list[1].0.offer.cost, 800);
        assert!(!s.can_pay(list[1].0, t));
        s.partners.remove("b");
        assert_eq!(s.next_bonuses(&prices, t).len(), 1);
        assert!(
            s.next_bonuses(&prices, t + Duration::from_secs(180))
                .is_empty()
        );
    }
    #[test]
    fn nearest_unambiguous_package_and_reserve_for_higher_priority() {
        let at = Instant::now();
        let t = 1700000000;
        let mut state = Account::default();
        let xp = Kind::Xp;
        let capture = Kind::Capture;
        make(
            &mut state,
            "alpha",
            2000,
            vec![
                offer(xp, 1, 300),
                offer(xp, 3, 800),
                offer(capture, 1, 800),
                offer(xp, 5, 1300),
            ],
            at,
        );
        assert!(state.next_auto(at, t).is_none());
        state.saved.prefs.automatic = true;
        state.saved.prefs.hours[0] = 3;
        state.game_sample[0] = Some(t);
        state.game_until[0] = Some(t + 301);
        assert!(state.next_auto(at, t).is_none());
        state.game_until[0] = Some(t + 300);
        assert_eq!(state.next_auto(at, t).unwrap().offer.package.hours, 1);
        make(
            &mut state,
            "beta",
            1050,
            vec![offer(xp, 3, 800), offer(capture, 1, 450)],
            at,
        );
        assert_eq!(state.next_auto(at, t).unwrap().slug, "beta");
        state.saved.prefs.enabled[1] = true;
        state.saved.ledger.entries.push(Entry {
            time: t - 900,
            package: Package { kind: xp, hours: 1 },
            source: None,
        });
        assert_eq!(state.next_auto(at, t).unwrap().slug, "beta");
        state.saved.prefs.excluded.insert("alpha".into());
        assert!(state.next_auto(at, t).is_none(), "must leave enough for XP");
        state.channels.get_mut("beta").unwrap().balance = Some(1400);
        assert_eq!(state.next_auto(at, t).unwrap().offer.package.kind, capture);
        state.failed_attempt[1] = Some(at);
        assert!(state.next_auto(at, t).is_none());
        assert!(
            state
                .next_auto(at + Duration::from_secs(121), t + 121)
                .is_none(),
            "stale balance"
        );
        state.saved.prefs.authorized.clear();
        assert!(state.next_auto(at, t + 4000).is_none());
    }

    #[test]
    fn parked_renewal_waits_for_the_observed_bonus_without_a_receipt() {
        let at = Instant::now();
        let t = 1700000000;
        let mut a = Account::default();
        a.generation = 1;
        a.character = "trainer".into();
        a.scope = Some(crate::chrome_lives_auto::Scope {
            account: 1, character: a.character.clone(), session: "test".into(),
            document_href: "https://pokeafk.io/".into(), document_token: "document".into(),
        });
        a.game_sample[0] = Some(t);
        a.game_until[0] = Some(t + 7200);
        a.reset_game_scope(None);
        make(&mut a, "alpha", 1000, vec![offer(Kind::Xp, 3, 500)], at);
        a.saved.prefs.enabled = [true, false, false];
        a.saved.prefs.hours[0] = 3;
        a.saved.prefs.automatic = true;
        assert!(a.next_auto(at, t + 601).is_none());
        assert!(a.next_auto(at, t + 6899).is_none());
        assert!(a.next_auto(at, t + 6900).is_some());
        a.character = "another".into();
        a.reset_game_scope(None);
        assert_eq!(a.ends(Kind::Xp, t + 601), None);
    }

    #[test]
    fn automatic_renews_each_selected_kind_at_the_five_minute_boundary() {
        let at = Instant::now();
        let t = 1700000000;
        for kind in program::KINDS {
            let mut state = Account::default();
            make(&mut state, "alpha", 1000, vec![offer(kind, 3, 500)], at);
            state.saved.prefs.enabled = [true; 3];
            assert!(
                state.next_auto(at, t).is_none(),
                "{} does not renew when master Auto is off",
                kind.label()
            );
            state.saved.prefs.automatic = true;
            state.saved.prefs.enabled = [false; 3];
            assert!(
                state.next_auto(at, t).is_none(),
                "{} does not renew when no type is selected",
                kind.label()
            );
            assert!(
                state.saved.prefs.automatic,
                "unselecting bonuses keeps Auto enabled"
            );

            state.saved.prefs.enabled[kind as usize] = true;
            state.saved.prefs.hours[kind as usize] = 3;
            state.game_sample[kind as usize] = Some(t);
            state.game_until[kind as usize] = Some(t + 301);
            assert!(
                state.next_auto(at, t).is_none(),
                "{} at 301 seconds",
                kind.label()
            );
            state.game_until[kind as usize] = Some(t + 300);
            let order = state
                .next_auto(at, t)
                .expect("selected quote is ready at 300 seconds");
            assert_eq!(order.offer.package, Package { kind, hours: 3 });
            assert_eq!(order.offer.cost, 500);
        }
    }

    #[test]
    fn automatic_renews_xp_capture_and_drop_serially_with_channel_reserves() {
        let at = Instant::now();
        let t = 1700000000;
        let mut state = Account::default();
        make(
            &mut state,
            "alpha",
            700,
            vec![
                offer(Kind::Xp, 3, 600),
                offer(Kind::Capture, 1, 400),
                offer(Kind::Drop, 1, 200),
            ],
            at,
        );
        state.saved.prefs.automatic = true;
        state.saved.prefs.enabled = [true; 3];
        state.saved.prefs.hours = [3, 1, 3];

        let xp = state.next_auto(at, t).expect("XP has first priority");
        assert_eq!(
            (xp.slug.as_str(), xp.offer.package.kind),
            ("alpha", Kind::Xp)
        );
        state.saved.ledger.entries.push(Entry {
            time: t,
            package: xp.offer.package,
            source: None,
        });
        assert!(
            state.next_auto(at, t).is_none(),
            "Capture cannot spend XP's reserved points"
        );

        make(
            &mut state,
            "beta",
            500,
            vec![
                offer(Kind::Xp, 3, 800),
                offer(Kind::Capture, 1, 300),
                offer(Kind::Drop, 1, 150),
            ],
            at,
        );
        let capture = state
            .next_auto(at, t)
            .expect("Capture can use another channel");
        assert_eq!(
            (capture.slug.as_str(), capture.offer.package.kind),
            ("beta", Kind::Capture)
        );
        state.saved.ledger.entries.push(Entry {
            time: t + 1,
            package: capture.offer.package,
            source: None,
        });

        let drop = state
            .next_auto(at + Duration::from_secs(1), t + 1)
            .expect("Drop can use the nearest authorized duration");
        assert_eq!(
            (drop.slug.as_str(), drop.offer.package.kind),
            ("beta", Kind::Drop)
        );
        assert_eq!(
            drop.offer.package.hours, 1,
            "the requested 3 h quote is unavailable"
        );
    }

    #[test]
    fn changed_offer_cost_requires_a_matching_authorized_quote() {
        let at = Instant::now();
        let t = 1700000000;
        let mut state = Account::default();
        make(&mut state, "alpha", 1000, vec![offer(Kind::Xp, 3, 800)], at);
        state.saved.prefs.automatic = true;
        state.saved.prefs.enabled = [true, false, false];
        state.saved.prefs.hours[Kind::Xp as usize] = 3;

        let live = state.channels.get_mut("alpha").unwrap();
        live.offers = vec![offer(Kind::Xp, 3, 900)];
        live.offers_at = Some(at);
        assert!(
            state.next_auto(at, t).is_none(),
            "the changed price was not authorized"
        );

        state.saved.prefs.authorized = state.all_offers(at);
        assert_eq!(state.next_auto(at, t).unwrap().offer.cost, 900);
    }

    #[test]
    fn pending_receipt_blocks_all_kinds_and_prevents_an_immediate_repeat() {
        let at = Instant::now();
        let t = 1700000000;
        let mut state = Account::default();
        make(
            &mut state,
            "alpha",
            5000,
            vec![
                offer(Kind::Xp, 1, 300),
                offer(Kind::Capture, 1, 450),
                offer(Kind::Drop, 1, 200),
            ],
            at,
        );
        state.saved.prefs.automatic = true;
        state.saved.prefs.enabled = [true; 3];
        state.saved.ledger.pending = Some(Attempt {
            order: Purchase {
                slug: "alpha".into(),
                offer: offer(Kind::Capture, 1, 450),
            },
            time: t,
            before: 5000,
        });
        assert!(
            state.next_auto(at, t).is_none(),
            "an ambiguous charge blocks every kind"
        );

        state.saved.ledger.pending = None;
        state.saved.ledger.entries.push(Entry {
            time: t,
            package: Package {
                kind: Kind::Capture,
                hours: 1,
            },
            source: None,
        });
        state.saved.prefs.enabled = [false, true, false];
        assert!(
            state
                .next_auto(at + Duration::from_secs(20), t + 20)
                .is_none()
        );
    }

    #[test]
    fn pending_spend_is_exclusive_after_reload_and_kept_on_uncertain_result() {
        let root =
            std::env::temp_dir().join(format!("reward-test-{}", gtk::glib::uuid_string_random()));
        crate::private_dir(&root).unwrap();
        let mut state = Account::load(&root, 1, "trainer", "session", "viewer").unwrap();
        let item = offer(Kind::Xp, 1, 300);
        let a = Attempt {
            order: Purchase {
                slug: "alpha".into(),
                offer: item.clone(),
            },
            time: now(),
            before: 1000,
        };
        make(&mut state, "alpha", 1000, vec![item], Instant::now());
        state.saved.prefs.automatic = true;
        state.saved.ledger.pending = Some(a.clone());
        let mut stale = Account::load(&root, 1, "trainer", "earlier", "viewer").unwrap();
        assert!(state.save());
        assert!(!stale.save(), "a second writer must not clear pending");
        let mut state = Account::load(&root, 1, "trainer", "restart", "viewer").unwrap();
        assert_eq!(state.saved.ledger.pending.as_ref(), Some(&a));
        assert!(state.next_auto(Instant::now(), now()).is_none());
        let mut other = a.clone();
        other.order.slug = "beta".into();
        assert!(!state.resolve(&other, Resolution::Receipt));
        assert!(state.resolve(&a, Resolution::Reported));
        assert!(!state.resolve(&a, Resolution::Reported));
        assert!(state.saved.ledger.entries[0].source.is_none());
        state.game_until[0] = Some(a.time + 15);
        state.game_sample[Kind::Xp as usize] = Some(a.time);
        assert_eq!(state.ends(Kind::Xp, a.time + 1), Some(a.time + 3600));
        assert_eq!(state.display_end(Kind::Xp, a.time + 1), Some(a.time + 15));
        state.game_until[0] = Some(a.time + 1800);
        assert_eq!(
            state.display_end(Kind::Xp, a.time + 599),
            Some(a.time + 1800)
        );
        assert_eq!(
            state.display_end(Kind::Xp, a.time + 600),
            Some(a.time + 3600)
        );
        let state = Account::load(&root, 1, "trainer", "second", "viewer").unwrap();
        assert!(state.saved.ledger.pending.is_none());
        assert_eq!(state.saved.ledger.entries.len(), 1);
        assert_eq!(
            Account::load(&root, 1, "trainer", "second", "someone_else")
                .unwrap()
                .saved
                .ledger
                .entries
                .len(),
            0
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
