// Idleterino d98ba6bb platforms/twitch.js:429–499.
use super::program::{Account, Day, KINDS};
use gtk4::glib;

impl Day {
    fn add(&mut self, next: &Self) {
        self.earned = self.earned.saturating_add(next.earned);
        self.spent = self.spent.saturating_add(next.spent);
        self.chests = self.chests.saturating_add(next.chests);
    }
}

pub(super) struct Report {
    pub(super) sums: Day,
    pub(super) hours: [u64; 3],
    minutes: u64,
}
impl Report {
    pub(super) fn week(a: &Account, time: u64) -> Option<Self> {
        let since = time.checked_sub(7 * 86400)?;
        let today = glib::DateTime::from_unix_local(time.try_into().ok()?).ok()?;
        let mut sums = Day::default();
        for n in (0..7).rev() {
            let key = today.add_days(-n).ok()?.format("%F").ok()?;
            if let Some(rows) = a.saved.daily.get(key.as_str()) {
                for d in rows.values() {
                    sums.add(d);
                }
            }
        }
        let mut hours = [0; 3];
        for e in a
            .saved
            .ledger
            .entries
            .iter()
            .filter(|e| (since..=time).contains(&e.time))
        {
            hours[e.package.kind as usize] += u64::from(e.package.hours);
        }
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
