// Idleterino d98ba6bb platforms/twitch.js:429–499.
use super::program::{Account, Day, KINDS, Package};
use gtk4::glib;
use std::collections::BTreeMap;

impl Day {
    fn add(&mut self, next: &Self) {
        self.earned = self.earned.saturating_add(next.earned);
        self.spent = self.spent.saturating_add(next.spent);
        self.chests = self.chests.saturating_add(next.chests);
    }
}

// Keep the display history separate from the ledger used to time renewals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Record {
    pub time: u64,
    pub slug: String,
    pub amount: u64,
    pub kind: RecordKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RecordKind {
    Bonus(Package),
    Observed(Option<Package>),
    Daily,
}

pub(super) struct Report {
    pub(super) sums: Day,
    pub(super) hours: [u64; 3],
    minutes: u64,
    pub records: Vec<Record>,
}
impl Report {
    pub(super) fn week(a: &Account, time: u64) -> Option<Self> {
        let since = time.checked_sub(7 * 86400)?;
        let today = glib::DateTime::from_unix_local(time.try_into().ok()?).ok()?;
        let mut days = BTreeMap::new();
        for n in 0..7 {
            let day = today.add_days(-n).ok()?;
            days.insert(day.format("%F").ok()?.to_string(), day);
        }
        let mut sums = Day::default();
        let mut hours = [0; 3];
        let mut records = Vec::new();
        let mut receipts = BTreeMap::new();
        for e in a
            .saved
            .ledger
            .entries
            .iter()
            .filter(|e| (since..=time).contains(&e.time))
        {
            hours[e.package.kind as usize] += u64::from(e.package.hours);
            let (slug, amount) = e
                .source
                .clone()
                .unwrap_or_else(|| ("Registro manual".into(), 0));
            if amount > 0 {
                let day = glib::DateTime::from_unix_local(e.time as i64)
                    .ok()?
                    .format("%F")
                    .ok()?;
                if !days.contains_key(day.as_str()) {
                    // Full days already include the shop in their daily spend.
                    sums.spent = sums.spent.saturating_add(amount);
                }
                *receipts
                    .entry((day.to_string(), slug.clone()))
                    .or_insert(0u64) += amount;
            }
            records.push(Record {
                time: e.time,
                slug,
                amount,
                kind: RecordKind::Bonus(e.package),
            });
        }
        // Timed events use 168 hours. Old aggregates only have a local date.
        for (date, rows) in &a.saved.daily {
            let full_day = days.get(date);
            for (slug, d) in rows {
                if full_day.is_some() {
                    sums.add(d);
                }
                if d.spent == 0 {
                    continue;
                }
                let shop = d.shop_spent.unwrap_or_else(|| {
                    receipts
                        .get(&(date.clone(), slug.clone()))
                        .copied()
                        .unwrap_or(0)
                });
                // Hide only an exact match while awaiting a receipt. A larger
                // simultaneous drop remains visible in full until reconciled.
                let mut remaining = d.spent.saturating_sub(shop);
                let held = d.held.as_ref().filter(|debit| {
                    if a.saved.ledger.pending.as_ref().is_some_and(|p| {
                        p.order.slug == *slug && p.order.offer.cost == debit.amount
                    }) {
                        remaining = remaining.saturating_sub(debit.amount);
                        return false;
                    }
                    true
                });
                for debit in d.debits.iter().chain(held) {
                    remaining = remaining.saturating_sub(debit.amount);
                    if (since..=time).contains(&debit.time) {
                        if full_day.is_none() {
                            sums.spent = sums.spent.saturating_add(debit.amount);
                        }
                        records.push(Record {
                            time: debit.time,
                            slug: slug.clone(),
                            amount: debit.amount,
                            kind: RecordKind::Observed(debit.estimate),
                        });
                    }
                }
                // Previous versions retained only the channel total, not individual timestamps.
                if let Some(day) = full_day.filter(|_| remaining > 0) {
                    let start = glib::DateTime::from_local(
                        day.year(),
                        day.month(),
                        day.day_of_month(),
                        0,
                        0,
                        0.,
                    )
                    .ok()?;
                    records.push(Record {
                        time: start.to_unix() as u64,
                        slug: slug.clone(),
                        amount: remaining,
                        kind: RecordKind::Daily,
                    });
                }
            }
        }
        records.sort_by_key(|e| e.time);
        // Sample each minute once, even when bonuses overlap.
        let mut ranges: Vec<_> = KINDS
            .into_iter()
            .flat_map(|kind| a.saved.ledger.intervals(kind))
            .filter(|&(start, end)| start <= time && end > since)
            .collect();
        ranges.sort_unstable();
        let mut t = since.div_ceil(60) * 60;
        let mut on = 0;
        let mut r = 0;
        while t < time && r < ranges.len() {
            if ranges[r].1 <= t {
                r += 1;
                continue;
            }
            if ranges[r].0 <= t {
                on += 1;
            }
            t += 60;
        }
        Some(Self {
            sums,
            records,
            hours,
            minutes: on,
        })
    }
    pub(super) fn duration(&self) -> String {
        format!(
            "{} h {:02} min · {}%",
            self.minutes / 60,
            self.minutes % 60,
            (self.minutes * 100 + 5040) / 10080
        )
    }
}

#[cfg(test)]
#[test]
fn weekly_twitch_report_stacks_same_kind_and_counts_overlaps_once() {
    use super::{
        program::{Kind, Package},
        rewards::Entry,
    };
    let mut a = Account::default();
    let t = 1800000000;
    let date = glib::DateTime::from_unix_local(t as i64)
        .unwrap()
        .format("%F")
        .unwrap()
        .to_string();
    a.saved.daily.entry(date).or_default().insert(
        "alpha".into(),
        Day {
            earned: 170,
            spent: 60,
            chests: 1,
            ..Day::default()
        },
    );
    for (start, kind) in [
        (t - 7200, Kind::Xp),
        (t - 6300, Kind::Capture),
        (t - 5500, Kind::Xp),
    ] {
        a.saved.ledger.entries.push(Entry {
            time: start,
            package: Package { kind, hours: 1 },
            source: Some(("alpha".to_string(), 300)),
        });
    }
    // Legacy records without a channel still contribute to the weekly totals.
    a.saved.ledger.entries[2].source = None;
    let w = Report::week(&a, t).unwrap();
    assert_eq!(w.minutes, 120);
    assert_eq!(w.hours, [2, 1, 0]);
    assert_eq!(w.duration(), "2 h 00 min · 1%");
    assert_eq!((w.sums.earned, w.sums.spent, w.sums.chests), (170, 60, 1));
    assert_eq!(Report::week(&a, t + 8 * 86400).unwrap().minutes, 0);
}

#[cfg(test)]
#[test]
fn old_day_shows_only_spend_not_already_in_the_store_history() {
    use super::{
        program::{Kind, Saved},
        rewards::Entry,
    };
    let t = glib::DateTime::from_local(2026, 12, 13, 12, 0, 0.)
        .unwrap()
        .to_unix() as u64;
    let mut a = Account::default();
    a.saved = serde_json::from_str::<Saved>(
        r#"{"daily":{"2026-12-13":{"alpha":{"spent":1350},"beta":{"spent":450}}}}"#,
    )
    .unwrap();
    a.saved.ledger.entries.push(Entry {
        time: t - 60,
        package: Package {
            kind: Kind::Xp,
            hours: 1,
        },
        source: Some(("alpha".into(), 450)),
    });
    let report = Report::week(&a, t).unwrap();
    assert_eq!(report.records.len(), 3);
    assert_eq!(report.records.iter().map(|e| e.amount).sum::<u64>(), 1800);
    assert!(
        report
            .records
            .iter()
            .any(|r| r.slug == "alpha" && r.kind == RecordKind::Daily && r.amount == 900)
    );
    assert!(
        report
            .records
            .iter()
            .any(|r| r.slug == "beta" && r.kind == RecordKind::Daily && r.amount == 450)
    );
    assert_eq!(report.hours, [1, 0, 0]);
    assert!(Report::week(&a, t + 8 * 86400).unwrap().records.is_empty());
}

#[cfg(test)]
#[test]
fn timed_history_includes_the_partial_first_day_only_within_the_week() {
    use super::program::Debit;
    let t = glib::DateTime::from_local(2026, 12, 13, 12, 0, 0.)
        .unwrap()
        .to_unix() as u64;
    let cutoff = t - 7 * 86400;
    let mut a = Account::default();
    a.saved
        .daily
        .entry("2026-12-06".into())
        .or_default()
        .insert(
            "alpha".into(),
            Day {
                spent: 1800,
                debits: [cutoff - 1, cutoff, cutoff + 3600]
                    .into_iter()
                    .map(|time| Debit {
                        time,
                        amount: 450,
                        estimate: None,
                        observed_at: None,
                    })
                    .collect(),
                ..Day::default()
            },
        );
    let report = Report::week(&a, t).unwrap();
    assert_eq!(
        report.records.iter().map(|r| r.time).collect::<Vec<_>>(),
        [cutoff, cutoff + 3600]
    );
    assert_eq!(report.sums.spent, 900);
    for when in [cutoff - 1, cutoff + 3600] {
        a.saved.ledger.entries.push(super::rewards::Entry {
            time: when,
            package: Package {
                kind: super::program::Kind::Xp,
                hours: 1,
            },
            source: Some(("alpha".to_owned(), 300)),
        });
    }
    let report = Report::week(&a, t).unwrap();
    assert_eq!(report.records.len(), 3);
    assert_eq!(report.sums.spent, 1200);
    assert_eq!(report.hours, [1, 0, 0]);
}
