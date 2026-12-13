// Idleterino d98ba6bb platforms/twitch.js:429–499,1280–1305 and
// renderer/app.js:692 in 0.3.90. A manual correction never sends a Twitch request.
use super::{
    options::{Profile, caption, row, section},
    program::{Account, Day, KINDS, Package},
    rewards::{Entry, now},
    *,
};
use gtk::{cairo, gdk, glib};
use std::collections::BTreeSet;

#[derive(Default)]
struct Date {
    key: String,
    sums: Day,
    hours: [u64; 3],
}
impl Day {
    fn add(&mut self, next: &Self) {
        self.earned = self.earned.saturating_add(next.earned);
        self.spent = self.spent.saturating_add(next.spent);
        self.chests = self.chests.saturating_add(next.chests);
    }
}
const PERIODS: [&str; 3] = ["Madrugada", "Dia", "Noite"];
pub(super) struct Report {
    days: Vec<Date>,
    pub(super) sums: Day,
    pub(super) hours: [u64; 3],
    channels: usize,
    minutes: u64,
    periods: [u64; 3],
    timeline: [bool; 48],
}
impl Report {
    pub(super) fn week(a: &Account, time: u64) -> Option<Self> {
        let since = time.checked_sub(7 * 86400)?;
        let today = glib::DateTime::from_unix_local(time.try_into().ok()?).ok()?;
        let mut sums = Day::default();
        let mut days = Vec::with_capacity(7);
        for n in (0..7).rev() {
            let key = today.add_days(-n).ok()?.format("%F").ok()?.to_string();
            let mut day = Date {
                key,
                ..Default::default()
            };
            if let Some(rows) = a.saved.daily.get(&day.key) {
                for d in rows.values() {
                    day.sums.add(d);
                }
            }
            sums.add(&day.sums);
            days.push(day);
        }
        let mut hours = [0; 3];
        let mut channels = BTreeSet::new();
        for e in a
            .saved
            .ledger
            .entries
            .iter()
            .filter(|e| (since..=time).contains(&e.time))
        {
            let kind = e.package.kind as usize;
            let h = u64::from(e.package.hours);
            hours[kind] += h;
            if let Some((name, _)) = &e.source {
                channels.insert(name);
            }
            let key = glib::DateTime::from_unix_local(e.time as i64)
                .ok()?
                .format("%F")
                .ok()?;
            if let Some(day) = days.iter_mut().find(|d| d.key == key.as_str()) {
                day.hours[kind] += h;
            }
        }
        // Count simultaneous bonuses only once. Each sample is the start of a
        // local minute, and each bar represents the midpoint of half an hour.
        let mut ranges: Vec<_> = KINDS
            .into_iter()
            .flat_map(|kind| a.saved.ledger.intervals(kind))
            .filter(|&(start, end)| start <= time && end > since)
            .collect();
        ranges.sort_unstable();
        let mut timeline = [false; 48];
        for (i, v) in timeline.iter_mut().enumerate() {
            let sample = time - 86400 + 900 + i as u64 * 1800;
            *v = ranges
                .iter()
                .any(|&(start, end)| start <= sample && sample < end);
        }
        let mut periods = [0; 3];
        let mut totals = [0; 3];
        let mut t = since.div_ceil(60) * 60;
        let mut on = 0;
        let mut r = 0;
        while t < time && !ranges.is_empty() {
            let local = glib::DateTime::from_unix_local(t as i64).ok()?;
            let slot = match local.hour() {
                0..=5 => 0,
                6..=17 => 1,
                _ => 2,
            };
            let stop = (t + (60 - local.minute() as u64) * 60).min(time);
            while t < stop {
                while r < ranges.len() && ranges[r].1 <= t {
                    r += 1;
                }
                totals[slot] += 1;
                if r < ranges.len() && ranges[r].0 <= t {
                    on += 1;
                    periods[slot] += 1;
                }
                t += 60;
            }
        }
        for (active, all) in periods.iter_mut().zip(totals) {
            *active = (*active * 100 + all / 2) / all.max(1);
        }
        Some(Self {
            days,
            sums,
            hours,
            channels: channels.len(),
            minutes: on,
            periods,
            timeline,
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
    fn image(&self) -> Option<gdk::MemoryTexture> {
        let (w, h) = (1000, 800);
        let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).ok()?;
        let cr = cairo::Context::new(&surface).ok()?;
        let color = |rgb: u32| {
            cr.set_source_rgb(
                (rgb >> 16) as f64 / 255.,
                ((rgb >> 8) & 255) as f64 / 255.,
                (rgb & 255) as f64 / 255.,
            )
        };
        let block = |x: f64, y: f64, width: f64, height: f64, rgb| {
            color(rgb);
            cr.rectangle(x, y, width, height);
            cr.fill().ok()
        };
        let text = |x: f64, y: f64, size: f64, rgb, bold: bool, s: &str| {
            color(rgb);
            let weight = if bold {
                cairo::FontWeight::Bold
            } else {
                cairo::FontWeight::Normal
            };
            cr.select_font_face("Sans", cairo::FontSlant::Normal, weight);
            cr.set_font_size(size);
            cr.move_to(x, y);
            let ext = cr.text_extents(s).ok()?;
            if ext.x_advance() + x > w as f64 - 24. {
                return None;
            }
            cr.show_text(s).ok()
        };
        let (white, green, muted, bg, accent) = (0xf4f6f7, 0xc9ff47, 0xb7c2ce, 0x171a1f, 0xbba3ff);
        block(0., 0., w.into(), h.into(), bg)?;
        block(0., 0., w.into(), 6., green)?;
        text(40., 52., 16., green, true, "POKÉHUB   /   TWITCH")?;
        let date = |day: &Date| format!("{}/{}", &day.key[8..10], &day.key[5..7]);
        let start = date(self.days.first()?);
        let end = date(self.days.last()?);
        text(
            745.,
            52.,
            19.,
            muted,
            true,
            &format!("{}   —   {}", start, end),
        )?;
        text(40., 103., 38., white, true, "Resumo da semana")?;
        let sums = &self.sums;
        let amount = |n| {
            if n > 999_999_999u64 {
                format!("{n:.2e}")
            } else {
                grouped_digits(n)
            }
        };
        for (i, (name, value)) in [
            ("GANHOS", format!("+{}", amount(sums.earned))),
            ("GASTOS", format!("−{}", amount(sums.spent))),
            ("BAÚS", amount(sums.chests)),
            ("BÔNUS ATIVO", self.duration()),
        ]
        .iter()
        .enumerate()
        {
            let x = 40. + 232. * i as f64;
            block(x, 136., 223., 88., 0x252b32)?;
            text(x + 14., 163., 15., muted, true, name)?;
            text(
                x + 14.,
                201.,
                22.,
                if i == 0 { green } else { white },
                true,
                value,
            )?;
        }
        for (x, s) in [
            (46., "DIA"),
            (156., "GANHOS"),
            (344., "GASTOS"),
            (511., "BAÚS"),
            (630., "XP"),
            (729., "CAPTURA"),
            (888., "DROP"),
        ] {
            text(x, 269., 15., muted, true, s)?;
        }
        for (i, day) in self.days.iter().enumerate() {
            let y = 305. + i as f64 * 37.;
            block(40., y + 10., 918., 1., 0x343b44)?;
            for (x, s) in [
                (46., date(day)),
                (156., amount(day.sums.earned)),
                (344., amount(day.sums.spent)),
                (511., amount(day.sums.chests)),
            ] {
                text(x, y, 18., white, false, &s)?;
            }
            for (x, h) in [630., 729., 888.].into_iter().zip(day.hours) {
                text(x, y, 18., accent, false, &format!("{h} h"))?;
            }
        }
        text(
            40.,
            580.,
            18.,
            white,
            true,
            &format!(
                "Com bônus nas últimas 24 h  ·  {} canais com resgate confirmado",
                self.channels
            ),
        )?;
        for (i, on) in self.timeline.iter().enumerate() {
            block(
                40. + i as f64 * 19.2,
                598.,
                16.,
                28.,
                if *on { green } else { 0x3a414b },
            )?;
        }
        text(40., 650., 15., muted, false, "24 h atrás")?;
        text(425., 650., 15., muted, false, "12 h atrás")?;
        text(902., 650., 15., muted, false, "Agora")?;
        for (i, (title, p)) in PERIODS.into_iter().zip(self.periods).enumerate() {
            let x = 40. + i as f64 * 310.;
            text(x, 698., 19., white, true, &format!("{title}   {p}%"))?;
            block(x, 712., 294., 6., 0x3a414b)?;
            block(x, 712., 294. * p as f64 / 100., 6., accent)?;
        }
        text(
            40.,
            768.,
            16.,
            muted,
            false,
            "Variações do saldo e horas registradas. Bônus simultâneos contam uma vez no tempo ativo.",
        )?;
        cr.status().ok()?;
        drop(cr);
        let stride = surface.stride() as usize;
        let bytes = glib::Bytes::from_owned(surface.take_data().ok()?);
        let format = if cfg!(target_endian = "little") {
            gdk::MemoryFormat::B8g8r8a8Premultiplied
        } else {
            gdk::MemoryFormat::A8r8g8b8Premultiplied
        };
        Some(gdk::MemoryTexture::new(w, h, format, &bytes, stride))
    }
}

impl LivesPage {
    pub(super) fn setup_report_button(self: &Rc<Self>, button: &gtk::MenuButton) {
        let pop = gtk::Popover::new();
        pop.add_css_class("tw-panel");
        pop.set_has_arrow(false);
        let page = Rc::downgrade(self);
        let menu = button.downgrade();
        pop.connect_show(move |pop| {
            let (Some(page), Some(menu)) = (page.upgrade(), menu.upgrade()) else {
                return;
            };
            let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
            let scroll = gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vscrollbar_policy(gtk::PolicyType::External)
                .width_request(354)
                .max_content_height((page.root.height() - 160).clamp(200, 390))
                .propagate_natural_height(true)
                .child(&body)
                .build();
            pop.set_child(Some(&scroll));
            let Some(profile) = page.shown_twitch_profile() else {
                caption(&body, "Conecte a Twitch à conta atual para ajustar as horas.");
                return;
            };
            page.fill_report(&body, &menu, &profile);
            let page = Rc::downgrade(&page);
            let menu = menu.downgrade();
            let scroll = scroll.downgrade();
            glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
                let (Some(page), Some(menu)) = (page.upgrade(), menu.upgrade()) else {
                    return glib::ControlFlow::Break;
                };
                if !scroll.upgrade().is_some_and(|s| s.is_mapped()) {
                    return glib::ControlFlow::Break;
                }
                if !menu.is_mapped() || page.shown_twitch_profile().as_ref() != Some(&profile) {
                    menu.popdown();
                    return glib::ControlFlow::Break;
                }
                glib::ControlFlow::Continue
            });
        });
        pop.connect_closed(|pop| {
            if !pop.is_visible() {
                pop.set_child(gtk::Widget::NONE);
            }
        });
        button.set_popover(Some(&pop));
    }

    fn report_button(
        self: &Rc<Self>,
        body: &gtk::Box,
        menu: &gtk::MenuButton,
        profile: &Profile,
        title: &str,
        action: impl Fn(&Rc<Self>, &Profile, &gtk::MenuButton) + 'static,
    ) -> gtk::Button {
        let button = gtk::Button::with_label(title);
        let page = Rc::downgrade(self);
        let menu = menu.downgrade();
        let key = profile.clone();
        button.connect_clicked(move |button| {
            let (Some(page), Some(menu)) = (page.upgrade(), menu.upgrade()) else {
                return;
            };
            if !button.is_mapped() || !button.is_sensitive() || !menu.is_active() {
                return;
            }
            if !menu.is_mapped() || page.shown_twitch_profile().as_ref() != Some(&key) {
                menu.popdown();
                return;
            }
            action(&page, &key, &menu);
        });
        body.append(&button);
        button
    }

    fn can_adjust_hours(&self, a: &Account) -> bool {
        !a.saved.prefs.automatic
            && a.saved.ledger.pending.is_none()
            && !self.rewards.busy.get()
            && self.rewards.waiting.borrow().is_empty()
    }

    fn fill_report(self: &Rc<Self>, body: &gtk::Box, menu: &gtk::MenuButton, profile: &Profile) {
        let accounts = self.program.borrow();
        let a = &accounts[self.account_index()];
        let t = now();
        let Some(week) = Report::week(a, t) else {
            caption(body, "Relatório indisponível.");
            return;
        };
        section(body, &format!("AJUSTES MANUAIS · CONTA {}", profile.account));
        caption(
            body,
            "O ajuste só muda o histórico local do Hub. Não altera o jogo nem gasta pontos.",
        );
        let editable = self.can_adjust_hours(a);
        if editable {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            for kind in KINDS {
                let package = Package { kind, hours: 1 };
                let add = self.report_button(
                    &line,
                    menu,
                    profile,
                    &format!("{} +1 h", kind.label()),
                    move |p, _, menu| {
                        let when = now();
                        p.change_twitch_record(menu, |a| {
                            a.room(package, when)
                                && a.record_bonus(Entry {
                                    time: when,
                                    package,
                                    source: None,
                                })
                        });
                    },
                );
                add.set_hexpand(true);
                if !a.room(package, t) {
                    add.set_sensitive(false);
                    add.set_tooltip_text(Some("A reserva não pode passar de 48 h."));
                }
            }
            body.append(&line);
        } else {
            caption(
                body,
                "Pause a renovação e conclua os pedidos antes de ajustar horas.",
            );
        }
        section(body, "BÔNUS NAS ÚLTIMAS 24 H");
        let bar = gtk::DrawingArea::new();
        bar.set_content_height(18);
        let timeline = week.timeline;
        bar.set_draw_func(move |_, c, w, h| {
            let step = w as f64 / 48.;
            for (i, hit) in timeline.iter().enumerate() {
                if *hit {
                    c.set_source_rgb(0.79, 1., 0.28)
                } else {
                    c.set_source_rgb(0.25, 0.29, 0.34)
                }
                c.rectangle(i as f64 * step, 0., (step - 2.).max(1.), h as f64);
                let _ = c.fill();
            }
        });
        let info = format!(
            "Bônus ativo em {} de 48 intervalos de meia hora",
            timeline.iter().filter(|v| **v).count()
        );
        bar.set_tooltip_text(Some(&info));
        bar.update_property(&[gtk::accessible::Property::Label(&info)]);
        body.append(&bar);
        caption(body, "Cada barra representa meia hora.");
        let path = label("", "tw-caption");
        path.set_wrap(true);
        path.set_wrap_mode(gtk::pango::WrapMode::Char);
        path.set_selectable(true);
        path.set_max_width_chars(36);
        path.set_visible(false);
        let hint = path.clone();
        self.report_button(body, menu, profile, "Salvar resumo em PNG", move |page, key, _| {
            let saved = (|| {
                let dir = key.file.parent()?.join("relatorios");
                crate::private_dir(&dir).ok()?;
                let file = dir.join(format!(
                    "twitch-{}-{}.png",
                    key.account,
                    glib::DateTime::now_local().ok()?.format("%F-%H%M%S").ok()?
                ));
                let png = week.image()?.save_to_png_bytes();
                if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
                    return None;
                }
                glib::file_set_contents_full(
                    &file,
                    &png,
                    glib::FileSetContentsFlags::CONSISTENT,
                    0o600,
                )
                .ok()?;
                Some(file)
            })();
            if let Some(file) = saved {
                hint.set_text(&format!("Salvo em {}", file.display()));
                hint.set_visible(true);
            } else {
                page.error.show(
                    "Não foi possível salvar o relatório.",
                    "Confira o espaço disponível.",
                );
            }
        });
        body.append(&path);
        if a.outside.iter().any(|s| s.current(t)) {
            section(body, "POSSÍVEIS RESGATES FORA DO HUB");
            caption(
                body,
                "Estimativas pelo preço da loja. Confira antes de ajustar as horas.",
            );
            for change in a.outside.iter().filter(|s| s.current(t)) {
                let packages = change
                    .packages
                    .iter()
                    .map(|p| format!("{} {} h", p.kind.label(), p.hours))
                    .collect::<Vec<_>>()
                    .join(" + ");
                caption(
                    body,
                    &format!(
                        "{} · −{} pts · {packages}",
                        change.slug,
                        grouped_digits(change.spent)
                    ),
                );
            }
        }
        if !editable {
            return;
        }
        let mut corrections = a
            .saved
            .ledger
            .entries
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, e)| e.time <= t && t - e.time <= 7 * 86400)
            .take(100)
            .filter(|(_, e)| e.source.is_none())
            .peekable();
        if corrections.peek().is_some() {
            section(body, "AJUSTES DOS ÚLTIMOS 7 DIAS");
        }
        for (i, entry) in corrections {
            let Ok(date) = glib::DateTime::from_unix_local(entry.time as i64) else {
                continue;
            };
            let Ok(stamp) = date.format("%d/%m %H:%M") else {
                continue;
            };
            let line = row(
                body,
                &format!(
                    "{stamp} · {} {} h",
                    entry.package.kind.label(),
                    entry.package.hours
                ),
            );
            let check = entry.clone();
            let undo = self.report_button(&line, menu, profile, "Desfazer", move |p, _, menu| {
                p.change_twitch_record(menu, |a| {
                    let entries = &mut a.saved.ledger.entries;
                    let t = now();
                    if entries.get(i) != Some(&check) || check.time > t || t - check.time > 7 * 86400 {
                        return false;
                    }
                    let e = entries.remove(i);
                    if a.save() {
                        true
                    } else {
                        a.saved.ledger.entries.insert(i, e);
                        false
                    }
                })
            });
            undo.update_property(&[gtk::accessible::Property::Label(&format!(
                "Desfazer ajuste de {} h de {} em {stamp}",
                entry.package.hours,
                entry.package.kind.label()
            ))]);
        }
    }

    fn change_twitch_record(
        self: &Rc<Self>,
        menu: &gtk::MenuButton,
        change: impl FnOnce(&mut Account) -> bool,
    ) {
        let account = self.account.get();
        let saved = {
            let mut states = self.program.borrow_mut();
            let a = &mut states[self.account_index()];
            self.can_adjust_hours(a) && change(a)
        };
        menu.popdown();
        if saved {
            self.refresh_dashboard();
            self.twitch_notice(
                account,
                "Histórico",
                "Tempo de bônus atualizado sem gastar pontos.",
            )
        } else {
            self.error.show(
                "Não foi possível ajustar o tempo.",
                "Confira os pedidos pendentes e o limite de 48 h.",
            );
        }
    }
}

#[cfg(test)]
#[test]
fn weekly_twitch_report_stacks_same_kind_and_counts_overlaps_once() {
    use super::program::Kind;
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
    let w = Report::week(&a, t).unwrap();
    assert_eq!(w.minutes, 120);
    assert_eq!(w.hours, [2, 1, 0]);
    assert_eq!(w.timeline.iter().filter(|v| **v).count(), 4);
    assert_eq!(w.channels, 1);
    assert_eq!((w.sums.earned, w.sums.spent, w.sums.chests), (170, 60, 1));
    assert_eq!(Report::week(&a, t + 8 * 86400).unwrap().minutes, 0);
}
