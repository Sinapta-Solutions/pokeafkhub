// Idleterino renderer/app.js:327–378. Bind the store and history to the displayed account.
use super::{
    options::Profile,
    program::{Account, Kind},
    report::{Record, RecordKind, Report},
    rewards::now,
    *,
};
use gtk::{Orientation::{Horizontal, Vertical}, gio, glib};
use std::{cmp::Reverse, time::Instant};

const ORDER: [Kind; 3] = [Kind::Drop, Kind::Xp, Kind::Capture];
const ROW_HEIGHT: i32 = 33;
const STORE_WIDTH: i32 = 76;

pub(super) struct Dashboard {
    pub(super) root: gtk::Box,
    disconnected: gtk::Label,
    deck: gtk::Box,
    cards: gtk::Box,
    week: gtk::Box,
    tables: gtk::Box,
    timers: [BonusCard; 3],
    header: gtk::Box,
    actions: gtk::Box,
    master: gtk::Button,
    status: gtk::Label,
    bars: [(gtk::Label, Meter); 3],
    totals: [gtk::Label; 4],
    today: gtk::Label,
    channels: gtk::Box,
    rows: RefCell<BTreeMap<String, ChannelRow>>,
    records: gio::ListStore,
    empty_records: gtk::Label,
    empty_channels: gtk::Label,
    pub(super) scrolls: [gtk::ScrolledWindow; 2],
    profile: RefCell<Option<(Profile, Rc<()>)>>,
    updated: Cell<Option<(u64, u64, usize, bool)>>,
    width: Cell<i32>,
}

fn tone(kind: Kind) -> &'static str {
    match kind {
        Kind::Drop => "tw-drop",
        Kind::Xp => "tw-xp",
        Kind::Capture => "tw-capture",
    }
}

fn cell(text: &str, class: &str) -> gtk::Label {
    let l = label(text, class);
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    l.set_hexpand(true);
    l
}

// The same 18 px marks as the approved cards, scaled for the watermark and the ledger.
fn symbol(kind: Kind, size: i32) -> gtk::DrawingArea {
    let icon = gtk::DrawingArea::new();
    icon.set_size_request(size, size);
    icon.set_valign(gtk::Align::Center);
    icon.set_can_target(false);
    icon.add_css_class(tone(kind));
    icon.set_draw_func(move |w, cr, _, _| {
        let c = w.color();
        cr.set_source_rgb(c.red().into(), c.green().into(), c.blue().into());
        cr.scale(size as f64 / 18., size as f64 / 18.);
        cr.set_antialias(gtk::cairo::Antialias::None);
        let blocks: &[(i32, i32, i32, i32)] = match kind {
            Kind::Drop => &[(6,0,6,3),(3,3,3,3),(12,3,3,3),(0,6,18,3),(3,9,12,3),(6,12,6,3),(6,15,3,3)],
            Kind::Xp => &[(8,0,6,4),(8,4,3,1),(2,5,9,2),(2,7,13,2),(5,9,10,2),(5,11,6,4),(5,15,3,3)],
            Kind::Capture => &[(0,0,6,3),(0,3,3,3),(12,0,6,3),(15,3,3,3),(6,6,6,6),(0,12,3,3),(0,15,6,3),(15,12,3,3),(12,15,6,3)],
        };
        for &(x, y, width, height) in blocks {
            cr.rectangle(x.into(), y.into(), width.into(), height.into());
        }
        let _ = cr.fill();
    });
    icon
}

// Pulso de transmissão · 11 × 11 masks from the approved panel.
const CLOCK: [&str; 11] = [
    "...#####...", "..#.....#..", ".#...#...#.", "#....#....#",
    "#....#....#", "#....###..#", "#.........#", "#.........#",
    ".#.......#.", "..#.....#..", "...#####...",
];
const UP: [&str; 11] = [
    ".....#.....", "....###....", "...#####...", "..###.###..",
    ".###...###.", "..#..#..#..", "....###....", "...#####...",
    "..###.###..", ".###...###.", "..#.....#..",
];
const DOWN: [&str; 11] = [
    "..#.....#..", ".###...###.", "..###.###..", "...#####...",
    "....###....", "..#..#..#..", ".###...###.", "..###.###..",
    "...#####...", "....###....", ".....#.....",
];
const CHEST: [&str; 11] = [
    "...........", "..#######..", ".##.....##.", "##..###..##",
    "###########", "....#.#....", "###########", "#..#...#..#",
    "#..#...#..#", "###########", "...........",
];
const RADIO: [&str; 11] = [
    "...........", ".#.......#.", "#..#...#..#", "#.#.....#.#",
    "#.#.###.#.#", "#.#.###.#.#", "#..#.#.#..#", ".#...#...#.",
    "....###....", "...#...#...", "...........",
];
const HISTORY: [&str; 11] = [
    "....####...", "...#....#..", "#.#......#.", "##...#....#",
    "####.#....#", ".....###..#", "..........#", "#.........#",
    ".#.......#.", "..#.....#..", "...#####...",
];

fn decoration(width: i32, height: i32) -> gtk::DrawingArea {
    gtk::DrawingArea::builder()
        .accessible_role(gtk::AccessibleRole::Presentation)
        .can_target(false)
        .valign(gtk::Align::Center)
        .content_width(width)
        .content_height(height)
        .build()
}

fn pixel(mask: [&'static str; 11], size: i32, class: &str) -> gtk::DrawingArea {
    let icon = decoration(size, size);
    icon.add_css_class(class);
    icon.set_draw_func(move |w, cr, _, _| {
        let color = w.color();
        cr.set_source_rgb(color.red().into(), color.green().into(), color.blue().into());
        cr.set_antialias(gtk::cairo::Antialias::None);
        cr.scale(size as f64 / 11., size as f64 / 11.);
        for (y, row) in mask.iter().enumerate() {
            for (x, dot) in row.bytes().enumerate() {
                if dot == b'#' {
                    cr.rectangle(x as f64, y as f64, 1., 1.);
                }
            }
        }
        let _ = cr.fill();
    });
    icon
}

fn history_heading() -> gtk::Box {
    let header = gtk::Box::new(Horizontal, 10);
    // Keep the title box aligned with the timestamps, including its leading icon.
    let heading = gtk::Overlay::new();
    let text = label("Registros de bônus", "tw-heading");
    text.add_css_class("tw-history-title");
    heading.set_child(Some(&text));
    let rewind = pixel(HISTORY, 19, "tw-signal");
    rewind.set_halign(gtk::Align::Start);
    heading.add_overlay(&rewind);
    header.append(&heading);

    let rule = decoration(73, 10);
    rule.set_hexpand(true);
    rule.set_valign(gtk::Align::Fill);
    rule.add_css_class("tw-history-rule");
    rule.set_draw_func(|area, cr, width, height| draw_heading_rule(area, cr, width, height, true));
    header.append(&rule);
    header
}

struct Meter {
    area: gtk::DrawingArea,
    fraction: Rc<Cell<f64>>,
}
impl Meter {
    fn new(kind: Kind, weekly: bool) -> Self {
        let area = gtk::DrawingArea::new();
        area.add_css_class(tone(kind));
        area.set_hexpand(true);
        area.set_valign(gtk::Align::Center);
        area.set_content_height(if weekly { 14 } else { 6 });
        let fraction = Rc::new(Cell::new(0.0_f64));
        let value = fraction.clone();
        area.set_draw_func(move |w, cr, width, height| {
            let color = w.color();
            let count = if weekly { 24 } else { 1 };
            let gap = if weekly { (width as f64 / 48.).min(3.) } else { 0.0 };
            let step = (width as f64 + gap) / count as f64;
            for i in 0..count {
                let x = (i as f64 * step).round();
                let size = ((i + 1) as f64 * step).round() - x - gap;
                let part = (value.get() * count as f64 - i as f64).clamp(0., 1.);
                cr.set_source_rgb(0.27, 0.295, 0.315);
                cr.rectangle(x, 0., size, height as f64);
                let _ = cr.fill();
                cr.set_source_rgb(color.red().into(), color.green().into(), color.blue().into());
                cr.rectangle(x, 0., size * part, height as f64);
                let _ = cr.fill();
            }
        });
        Self { area, fraction }
    }

    fn set(&self, amount: u64, max: u64) {
        let value = amount.min(max) as f64 / max.max(1) as f64;
        if self.fraction.replace(value) != value {
            self.area.queue_draw();
        }
    }
}

const HELP: &str = "Com o Auto de vídeo ligado, o Hub renova o bônus quando ele acaba ou restam até 5 minutos. Reserva pontos para os bônus de maior prioridade. Ao ativar, você autoriza os preços atuais ou a primeira oferta válida da duração escolhida. Mudanças de preço exigem nova seleção.";

struct BonusCard {
    root: gtk::Box,
    toggle: gtk::ToggleButton,
    time: gtk::Label,
    remaining: gtk::Label,
    meter: Meter,
    price: gtk::Label,
    hours: [gtk::ToggleButton; 4],
    arrows: [gtk::Button; 2],
    rank: gtk::Label,
}

fn switch_mark() -> gtk::Box {
    let track = gtk::Box::new(Horizontal, 0);
    track.add_css_class("tw-track");
    track.set_valign(gtk::Align::Center);
    let thumb = gtk::Box::new(Horizontal, 0);
    thumb.add_css_class("tw-thumb");
    track.append(&thumb);
    track
}

fn arrow(kind: Kind, right: bool) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("tw-arrow");
    b.set_cursor_from_name(Some("pointer"));
    let direction = if right { "direita" } else { "esquerda" };
    let tip = format!("Mover {} para a {direction}", kind.label());
    b.set_tooltip_text(Some(&tip));
    b.update_property(&[gtk::accessible::Property::Label(&tip)]);
    let icon = decoration(48, 42);
    icon.set_draw_func(move |w, cr, width, height| {
        let c = w.color();
        let h = height as f64;
        let width = width as f64;
        if right {
            cr.translate(width, 0.);
            cr.scale(-1., 1.);
        }
        cr.set_source_rgb(c.red().into(), c.green().into(), c.blue().into());
        cr.move_to(0., 0.);
        cr.line_to(width, 0.);
        cr.line_to(width - 10., h);
        cr.line_to(0., h);
        let _ = cr.fill();
        cr.translate(width / 2. - 3., h / 2.);
        let ink = if w.is_sensitive() { 0.12 } else { 0.42 };
        cr.set_source_rgb(ink, ink + 0.02, ink + 0.04);
        cr.set_line_width(2.4);
        cr.move_to(-0.5, -8.);
        cr.line_to(-8.5, 0.);
        cr.line_to(-0.5, 8.);
        cr.move_to(-8.5, 0.);
        cr.line_to(9., 0.);
        let _ = cr.stroke();
    });
    b.set_child(Some(&icon));
    b
}

fn timer(cards: &gtk::Box, kind: Kind) -> BonusCard {
    let root = gtk::Box::new(Vertical, 0);
    root.add_css_class("tw-card");
    root.add_css_class(tone(kind));
    let body = gtk::Box::new(Vertical, 7);
    body.add_css_class("tw-card-body");
    let title = gtk::Box::new(Horizontal, 8);
    title.append(&symbol(kind, 20));
    let name = cell("", "tw-kind");
    name.set_markup(&format!("{} <span size='small'>+10%</span>", kind.label()));
    title.append(&name);
    let toggle = gtk::ToggleButton::new();
    toggle.set_child(Some(&switch_mark()));
    toggle.add_css_class("tw-select");
    toggle.set_cursor_from_name(Some("pointer"));
    let name = format!("Incluir {} na renovação", kind.label());
    toggle.update_property(&[gtk::accessible::Property::Label(&name)]);
    toggle.set_tooltip_text(Some(&name));
    title.append(&toggle);
    body.append(&title);

    let clock = gtk::Box::new(Horizontal, 4);
    clock.set_vexpand(true);
    let time = label("—", "tw-time");
    time.set_hexpand(true);
    clock.append(&time);
    let remaining = label("restantes", "tw-time-caption");
    remaining.set_ellipsize(gtk::pango::EllipsizeMode::End);
    clock.append(&remaining);
    body.append(&clock);
    let meter = Meter::new(kind, false);
    meter.area.set_content_height(3);
    clock.set_tooltip_text(Some("Limite da reserva de bônus · 48 h"));
    body.append(&meter.area);
    let duration = gtk::Box::new(Horizontal, 4);
    duration.append(&cell("DURAÇÃO", "tw-duration"));
    let price = label("—", "tw-price");
    price.set_tooltip_text(Some(
        "Menor preço disponível para esta duração nos canais incluídos",
    ));
    duration.append(&price);
    body.append(&duration);
    let choices = gtk::Box::new(Horizontal, 4);
    choices.set_homogeneous(true);
    let hours = program::HOURS.map(|h| {
        let b = gtk::ToggleButton::with_label(&format!("{h} h"));
        b.add_css_class("tw-hour");
        b.set_cursor_from_name(Some("pointer"));
        b.update_property(&[gtk::accessible::Property::Label(&format!(
            "{} por {h} h",
            kind.label()
        ))]);
        choices.append(&b);
        b
    });
    body.append(&choices);
    root.append(&body);
    let priority = gtk::Box::new(Horizontal, 0);
    priority.add_css_class("tw-priority");
    let arrows = [false, true].map(|right| arrow(kind, right));
    priority.append(&arrows[0]);
    let rank = gtk::Label::new(None);
    rank.set_hexpand(true);
    priority.append(&rank);
    priority.append(&arrows[1]);
    root.append(&priority);
    cards.append(&root);
    BonusCard {
        root,
        toggle,
        time,
        remaining,
        meter,
        price,
        hours,
        arrows,
        rank,
    }
}

impl Dashboard {
    fn renewals(&self, account: &Account, at: Instant, offers: &[rewards::Purchase]) {
        let prefs = &account.saved.prefs;
        let on = prefs.automatic;
        let status = if on { "Ligada" } else { "Desligada" };
        self.status.set_text(status);
        if on {
            self.master.add_css_class("on");
        } else {
            self.master.remove_css_class("on");
        }
        self.master
            .update_property(&[gtk::accessible::Property::Label(&format!(
                "Renovação automática · {status}"
            ))]);
        let mut previous = None;
        for (position, kind) in prefs.order.iter().copied().enumerate() {
            let i = kind as usize;
            let card = &self.timers[i];
            if card.root.prev_sibling().as_ref() != previous.map(|w: &gtk::Box| w.upcast_ref()) {
                self.cards.reorder_child_after(&card.root, previous);
            }
            previous = Some(&card.root);
            card.rank.set_markup(&format!(
                "<span foreground='#e5e8eb'>Prioridade</span> <b>{}</b>",
                position + 1
            ));
            let can_move_left = position > 0;
            let can_move_right = position < 2;
            card.arrows[0].set_sensitive(can_move_left);
            card.arrows[0].set_cursor_from_name(can_move_left.then_some("pointer"));
            card.arrows[1].set_sensitive(can_move_right);
            card.arrows[1].set_cursor_from_name(can_move_right.then_some("pointer"));
            card.toggle.set_active(prefs.enabled[i]);
            for (h, b) in program::HOURS.into_iter().zip(&card.hours) {
                b.set_active(h == prefs.hours[i]);
            }
            let mut minimum = None;
            let mut payers = std::collections::BTreeSet::new();
            for p in offers.iter().filter(|p| {
                p.offer.package.kind == kind
                    && p.offer.package.hours == prefs.hours[i]
                    && !prefs.excluded.contains(&p.slug)
            }) {
                minimum = Some(minimum.map_or(p.offer.cost, |cost: u64| cost.min(p.offer.cost)));
                if account.can_pay(p, at) {
                    payers.insert(p.slug.as_str());
                }
            }
            let payer_count = payers.len();
            let payer_text = match payer_count {
                0 => "Nenhum canal com saldo suficiente.".into(),
                1 => "1 canal com saldo suficiente.".into(),
                n => format!("{n} canais com saldo suficiente."),
            };
            let saved = || account.partners.iter().filter(|slug| !prefs.excluded.contains(*slug))
                .filter_map(|slug| account.channels.get(slug))
                .filter(|live| !live.points_disabled)
                .flat_map(|live| &live.offers)
                .filter(|o| o.available && o.package.kind == kind && o.package.hours == prefs.hours[i])
                .map(|o| o.cost).min();
            let (text, tooltip) = match (minimum, saved()) {
                (None, Some(cost)) => (
                    format!("{} pts", grouped_digits(cost)),
                    "Último preço observado. O Hub confere o preço antes de renovar.".into(),
                ),
                (Some(cost), _) => (
                    format!("{} pts", grouped_digits(cost)),
                    format!(
                        "Menor preço de {} por {} h · {} pts\n{payer_text}\nO Auto prioriza o maior saldo e pode pagar mais.",
                        kind.label(), prefs.hours[i], grouped_digits(cost),
                    ),
                ),
                (None, None) => (
                    "Sem cotação".into(),
                    format!(
                        "Sem cotação confirmada para {} por {} h.",
                        kind.label(), prefs.hours[i],
                    ),
                ),
            };
            card.price.set_text(&text);
            card.price.set_tooltip_text(Some(&tooltip));
        }
    }
}

impl LivesPage {
    fn renewal_profile(&self) -> Option<Profile> {
        let profile = self.shown_twitch_profile()?;
        let binding = self.dashboard.profile.borrow();
        let (key, owner) = binding.as_ref()?;
        (key == &profile && Rc::ptr_eq(owner, &self.program.borrow()[self.account_index()].owner))
            .then_some(profile)
    }

    pub(super) fn setup_renewal_controls(self: &Rc<Self>) {
        let d = &self.dashboard;
        let weak = Rc::downgrade(self);
        d.master.connect_clicked(move |b| {
            let Some(page) = weak.upgrade().filter(|_| b.is_mapped()) else {
                return;
            };
            let Some(key) = page.renewal_profile() else {
                return;
            };
            let enabling = !page.program.borrow()[page.account_index()]
                .saved
                .prefs
                .automatic;
            if page.set_twitch_option(&key, |p| p.automatic = !p.automatic) {
                page.refresh_dashboard();
                if enabling {
                    page.twitch_notice(
                        key.account,
                        "Bônus",
                        "Renovação automática permitida com Auto de vídeo",
                    );
                    page.rewards.checked.set(None);
                }
            }
        });
        for kind in program::KINDS {
            let i = kind as usize;
            let card = &d.timers[i];
            self.renewal_click(&card.toggle, move |p| p.enabled[i] = !p.enabled[i]);
            for (hours, b) in program::HOURS.into_iter().zip(&card.hours) {
                self.renewal_click(b, move |p| p.hours[i] = hours);
            }
            for (step, b) in [-1, 1].into_iter().zip(&card.arrows) {
                self.renewal_click(b, move |p| {
                    if let Some(pos) = p.order.iter().position(|&k| k == kind)
                        && let Some(other) =
                            pos.checked_add_signed(step).filter(|&n| n < p.order.len())
                    {
                        p.order.swap(pos, other);
                    }
                });
            }
        }
    }

    fn renewal_click(
        self: &Rc<Self>,
        button: &(impl IsA<gtk::Button> + IsA<gtk::Widget>),
        change: impl Fn(&mut program::Preferences) + 'static,
    ) {
        let weak = Rc::downgrade(self);
        button.connect_clicked(move |b| {
            if let Some(page) = weak.upgrade().filter(|_| b.is_mapped() && b.is_sensitive()) {
                if let Some(key) = page.renewal_profile() {
                    page.set_twitch_option(&key, &change);
                }
                page.refresh_dashboard();
            }
        });
    }
}

fn table(parent: &gtk::Box, header: &gtk::Box, list: &impl IsA<gtk::Widget>, empty: &gtk::Label, name: &str) -> gtk::ScrolledWindow {
    let panel = gtk::Box::new(Vertical, 2);
    panel.add_css_class("tw-table");
    header.add_css_class("tw-table-heading");
    header.set_height_request(42);
    panel.append(header);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::External)
        .min_content_height(5 * ROW_HEIGHT)
        .max_content_height(5 * ROW_HEIGHT)
        .valign(gtk::Align::Start)
        .focusable(true)
        .child(list)
        .build();
    scroll.update_property(&[gtk::accessible::Property::Label(name)]);
    let view = gtk::Overlay::new();
    view.set_child(Some(&scroll));
    empty.set_can_target(false);
    empty.set_valign(gtk::Align::Start);
    empty.set_height_request(ROW_HEIGHT);
    view.add_overlay(empty);
    panel.append(&view);
    parent.append(&panel);
    scroll
}

fn channel_line(name: &impl IsA<gtk::Widget>, gains: &impl IsA<gtk::Widget>, next: &gtk::Label) -> gtk::Box {
    let line = gtk::Box::new(Horizontal, 0);
    let grid = gtk::Grid::new();
    grid.set_column_homogeneous(true);
    grid.set_hexpand(true);
    grid.set_valign(gtk::Align::Center);
    name.set_margin_end(8);
    gains.set_margin_end(8);
    grid.attach(name, 0, 0, 10, 1);
    grid.attach(gains, 10, 0, 14, 1);
    grid.attach(next, 24, 0, 9, 1);
    line.append(&grid);
    line
}

fn history_list(records: &gio::ListStore) -> gtk::ListView {
    let factory = gtk::SignalListItemFactory::new();
    let stamps = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
    let origins = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
    let rewards = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
    let amounts = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
    factory.connect_bind(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let record = item.item().and_downcast::<glib::BoxedAnyObject>().unwrap();
        let e = record.borrow::<Record>();
        let date = glib::DateTime::from_unix_local(e.time as i64).ok();
        let daily = e.kind == RecordKind::Daily;
        let clock = date.as_ref().and_then(|d| d.format(if daily { "%d/%m" } else { "%d/%m %H:%M" }).ok());
        let line = gtk::Box::new(Horizontal, 7);
        line.set_height_request(ROW_HEIGHT);
        line.add_css_class("tw-data-row");
        let time = label(clock.as_deref().unwrap_or("—"), "tw-stamp");
        time.set_hexpand(true);
        stamps.add_widget(&time);
        line.append(&time);
        let origin = cell(&e.slug, "tw-origin");
        origins.add_widget(&origin);
        line.append(&origin);
        let (package, detail) = match &e.kind {
            RecordKind::Bonus(p) => (Some(p), ""),
            RecordKind::Observed(Some(p)) => (Some(p), " · Bônus estimado pelo preço do canal."),
            RecordKind::Observed(None) => (None, " · Gasto observado na Twitch. Bônus não identificado."),
            RecordKind::Daily => (None, " · Gastos do dia sem detalhes individuais."),
        };
        if let RecordKind::Bonus(p) = &e.kind {
            line.append(&symbol(p.kind, 15));
        } else {
            let marker = label(if package.is_some() { "≈" } else { "" }, "tw-marker");
            marker.set_width_request(15);
            marker.set_xalign(0.5);
            line.append(&marker);
        }
        let bonus = label("Sem detalhes", "tw-record");
        if let Some(p) = package {
            bonus.set_text(&format!("{} +{} h", p.kind.label(), p.hours));
            bonus.add_css_class(tone(p.kind));
        }
        bonus.set_hexpand(true);
        rewards.add_widget(&bonus);
        line.append(&bonus);
        let cost = if e.amount > 0 { format!("−{} pts", grouped_digits(e.amount)) } else { "—".into() };
        let amount = label(&cost, "tw-debit");
        amount.set_xalign(1.);
        amounts.add_widget(&amount);
        line.append(&amount);
        if let Some(stamp) = date.and_then(|d| d.format(if daily { "%d/%m/%Y" } else { "%d/%m/%Y %H:%M" }).ok()) {
            line.set_tooltip_text(Some(&format!("{stamp} · {} · {} · {cost}{detail}", e.slug, bonus.text())));
        }
        item.set_child(Some(&line));
    });
    let list = gtk::ListView::new(Some(gtk::NoSelection::new(Some(records.clone()))), Some(factory));
    list.add_css_class("tw-history");
    list
}

impl Dashboard {
    pub(super) fn new() -> Self {
        let root = gtk::Box::new(Vertical, 0);
        root.add_css_class("tw-dashboard");
        let header = gtk::Box::new(Horizontal, 8);
        header.set_height_request(55);
        header.append(&cell("Bônus de live", "lives-section-title"));
        let actions = gtk::Box::new(Horizontal, 16);
        actions.set_halign(gtk::Align::End);
        actions.set_valign(gtk::Align::Center);
        actions.set_margin_end(12);
        actions.set_visible(false);
        let master = gtk::Button::new();
        master.add_css_class("tw-master");
        master.set_cursor_from_name(Some("pointer"));
        let controls = gtk::Box::new(Horizontal, 9);
        let icon = Platform::Twitch.icon();
        icon.set_pixel_size(18);
        controls.append(&icon);
        controls.append(&label("Renovação automática", "tw-renew-title"));
        let track = switch_mark();
        track.set_margin_start(12);
        controls.append(&track);
        let status = label("Desligada", "tw-status");
        controls.append(&status);
        master.set_child(Some(&controls));
        let info = gtk::Box::new(Horizontal, 0);
        info.add_css_class("tw-info");
        info.append(&gtk::Label::new(Some("ⓘ")));
        info.set_focusable(true);
        info.set_cursor_from_name(Some("help"));
        info.update_property(&[
            gtk::accessible::Property::Label("Ajuda sobre a renovação automática"),
            gtk::accessible::Property::Description(HELP),
        ]);
        let help = gtk::Popover::new();
        help.add_css_class("tw-panel");
        help.add_css_class("tw-renewal-help");
        help.set_has_arrow(false);
        help.set_position(gtk::PositionType::Top);
        help.set_autohide(false);
        let explanation = label(HELP, "tw-caption");
        explanation.set_wrap(true);
        explanation.set_max_width_chars(52);
        help.set_child(Some(&explanation));
        info.append(&help);
        let motion = gtk::EventControllerMotion::new();
        let popover = help.downgrade();
        motion.connect_enter(move |_, _, _| {
            if let Some(popover) = popover.upgrade() {
                popover.popup();
            }
        });
        let popover = help.downgrade();
        motion.connect_leave(move |_| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
        });
        info.add_controller(motion);
        actions.append(&info);
        actions.append(&master);
        header.append(&actions);
        root.append(&header);
        let disconnected = label("Conecte a Twitch à conta atual para ver os bônus.", "tw-time-caption");
        disconnected.set_wrap(true);
        root.append(&disconnected);

        let deck = gtk::Box::new(Horizontal, 9);
        let cards = gtk::Box::new(Horizontal, 9);
        cards.set_homogeneous(true);
        cards.set_hexpand(true);
        let timers = program::KINDS.map(|kind| timer(&cards, kind));
        deck.append(&cards);
        let (week, strip, _) = panel("// ÚLTIMOS 7 DIAS", false, true);
        week.add_css_class("tw-week");
        week.set_hexpand(false);
        if let Some(plate) = strip.child().and_downcast::<gtk::DrawingArea>() {
            plate.set_content_height(35);
        }
        let chart = gtk::Box::new(Vertical, 0);
        chart.add_css_class("tw-chart");
        chart.set_vexpand(true);
        let bars = ORDER.map(|kind| {
            let row = gtk::Box::new(Horizontal, 0);
            row.set_height_request(25);
            row.set_vexpand(true);
            let name = label(kind.label(), tone(kind));
            name.set_width_request(66);
            row.append(&name);
            let bar = Meter::new(kind, true);
            row.append(&bar.area);
            let hours = label("—", "tw-hours");
            hours.set_width_request(55);
            hours.set_xalign(1.);
            row.append(&hours);
            chart.append(&row);
            (hours, bar)
        });
        week.append(&chart);
        let metrics = gtk::Grid::new();
        metrics.set_column_homogeneous(true);
        metrics.set_height_request(58);
        metrics.add_css_class("tw-metrics");
        let totals = [
            ("Tempo com bônus", CLOCK, "tw-xp", 0, 12),
            ("Pontos ganhos", UP, "tw-signal", 12, 11),
            ("Pontos gastos", DOWN, "tw-capture", 23, 11),
            ("Baús", CHEST, "tw-drop", 34, 6),
        ].map(|(title, mask, color, x, width)| {
            let block = gtk::Box::new(Vertical, 4);
            block.set_vexpand(true);
            block.set_valign(gtk::Align::Center);
            block.add_css_class("tw-metric");
            block.set_height_request(40);
            let caption = gtk::Box::new(Horizontal, 6);
            caption.append(&pixel(mask, 14, color));
            caption.append(&cell(title, "tw-metric-title"));
            block.append(&caption);
            let value = cell("—", "tw-value");
            block.append(&value);
            metrics.attach(&block, x, 0, width, 1);
            value
        });
        week.append(&metrics);
        deck.append(&week);
        root.append(&deck);

        let tables = gtk::Box::new(Horizontal, 9);
        tables.set_margin_top(11);
        tables.set_homogeneous(true);
        let channel = gtk::Box::new(Horizontal, 10);
        let name = cell("Canal", "tw-heading");
        name.set_hexpand(false);
        channel.append(&name);
        channel.append(&pixel(RADIO, 16, "tw-signal"));
        let gains = gtk::Box::new(Horizontal, 8);
        let title = cell("Ganhos de hoje", "tw-heading");
        title.add_css_class("tw-gains-title");
        title.set_hexpand(false);
        gains.append(&title);
        let today = cell("—", "tw-today");
        today.set_halign(gtk::Align::Start);
        today.set_valign(gtk::Align::Center);
        gains.append(&today);
        let headings = channel_line(&channel, &gains, &cell("Próximo bônus", "tw-heading"));
        let store = label("Loja", "tw-heading");
        store.set_xalign(0.5);
        store.set_width_request(STORE_WIDTH);
        headings.append(&store);
        let channels = gtk::Box::new(Vertical, 0);
        channels.set_valign(gtk::Align::Start);
        let empty_channels = label("Sem ganhos ou próximos bônus.", "tw-time-caption");
        let left = table(&tables, &headings, &channels, &empty_channels, "Ganhos de hoje e próximos bônus");
        let records = gio::ListStore::new::<glib::BoxedAnyObject>();
        let history = history_list(&records);
        let title = history_heading();
        let empty_records = label("Nenhum bônus registrado nos últimos 7 dias.", "tw-time-caption");
        let right = table(&tables, &title, &history, &empty_records, "Registros de bônus");
        root.append(&tables);
        deck.set_visible(false);
        tables.set_visible(false);
        Self {
            root, header, actions, master, status, disconnected, deck, cards, week, tables, timers, bars, totals, today,
            channels, rows: RefCell::default(), records, empty_records, empty_channels,
            scrolls: [left, right], profile: RefCell::default(), updated: Cell::new(None), width: Cell::new(0),
        }
    }

    pub(super) fn layout(&self, width: i32) {
        if width <= 0 || self.width.replace(width) == width {
            return;
        }
        let wide = width >= 1110;
        self.header.set_orientation(if width < 670 { Vertical } else { Horizontal });
        if (wide && width < 1280) || (600..745).contains(&width) {
            self.cards.add_css_class("tw-slim");
        } else {
            self.cards.remove_css_class("tw-slim");
        }
        self.week.set_width_request(if wide { 526 } else { -1 });
        self.deck.set_orientation(if wide { Horizontal } else { Vertical });
        self.cards.set_orientation(if width >= 600 { Horizontal } else { Vertical });
        self.tables.set_orientation(if wide { Horizontal } else { Vertical });
        // Spend the odd pixel in the gap so that both scrollports stay identical.
        self.tables.set_spacing(if wide && width % 2 == 0 { 10 } else { 9 });
        // Fit the title and daily total without borrowing space from the bonus column.
        let table_width = if wide { (width - 9) / 2 } else { width };
        if table_width < 620 {
            self.tables.add_css_class("tw-compact-heading");
        } else {
            self.tables.remove_css_class("tw-compact-heading");
        }
    }

    fn refresh_week(&self, a: &Account, t: u64) {
        let week = if a.saved.daily.is_empty() && a.saved.ledger.entries.is_empty() {
            None
        } else {
            Report::week(a, t)
        };
        let peak = week.as_ref().and_then(|w| w.hours.iter().max()).copied().unwrap_or(0);
        for (kind, (label, bar)) in ORDER.into_iter().zip(&self.bars) {
            let hours = week.as_ref().map(|w| w.hours[kind as usize]);
            label.set_text(&hours.map_or_else(|| "—".into(), |h| format!("{h} h")));
            bar.set(hours.unwrap_or(0), peak);
        }
        let values = week.as_ref().map(|w| {
            let duration = w.duration();
            [
                duration.split(" · ").next().unwrap_or(&duration).to_owned(),
                format!("+{} pts", grouped_digits(w.sums.earned)),
                format!("−{} pts", grouped_digits(w.sums.spent)),
                grouped_digits(w.sums.chests),
            ]
        }).unwrap_or_else(|| std::array::from_fn(|_| "—".into()));
        for (label, value) in self.totals.iter().zip(values) {
            label.set_text(&value);
            let attrs = gtk::pango::AttrList::new();
            for unit in ["h", "min", "pts"] {
                if let Some(start) = value.find(unit) {
                    let mut scale = gtk::pango::AttrFloat::new_scale(0.8);
                    scale.set_start_index(start as u32);
                    scale.set_end_index((start + unit.len()) as u32);
                    attrs.insert(scale);
                }
            }
            label.set_attributes(Some(&attrs));
            label.set_tooltip_text(Some(&value));
        }

        let visible = week.as_ref().map(|w| w.records.as_slice()).unwrap_or_default();
        self.empty_records.set_visible(visible.is_empty());
        // Keep unchanged list items (including the focused row) when a record arrives or expires.
        let old = self.records.n_items() as usize;
        let same = |i: usize, entry: &Record| {
            self.records.item(i as u32).and_downcast::<glib::BoxedAnyObject>()
                .is_some_and(|v| *v.borrow::<Record>() == *entry)
        };
        let head = visible.iter().rev().take(old).enumerate().take_while(|(i, e)| same(*i, e)).count();
        if head == old && head == visible.len() {
            return;
        }
        let tail = visible.iter().take(old.min(visible.len()) - head).enumerate()
            .take_while(|(i, e)| same(old - 1 - i, e)).count();
        let items: Vec<_> = visible[tail..visible.len() - head].iter().rev().cloned()
            .map(glib::BoxedAnyObject::new).collect();
        // GTK anchors the old first row on prepend. Follow new receipts only at the top.
        let history = &self.scrolls[1];
        let follow = old > 0 && tail == old && history.vadjustment().value() == 0.;
        self.records.splice(head as u32, (old - head - tail) as u32, &items);
        if follow {
            history.child().unwrap()
                .activate_action("list.scroll-to-item", Some(&0u32.to_variant()))
                .expect("history is a GtkListView");
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Next {
    Ready(Reverse<u64>),
    Soon(u64),
    Unknown,
}

struct ChannelRow {
    line: gtk::Box,
    gains: gtk::Label,
    next: gtk::Label,
    shop: gtk::Button,
}

impl ChannelRow {
    fn new(page: &Rc<LivesPage>, profile: &Profile, owner: &Rc<()>, slug: &str) -> Self {
        let name = cell(slug, "tw-origin");
        name.set_tooltip_text(Some(slug));
        let gains = cell("—", "tw-gains");
        let next = cell("—", "tw-next");
        let line = channel_line(&name, &gains, &next);
        line.add_css_class("tw-data-row");
        line.set_height_request(ROW_HEIGHT);
        let slot = gtk::Box::new(Horizontal, 0);
        slot.set_width_request(STORE_WIDTH);
        // Keep this column fixed even when the expanding button appears.
        slot.set_hexpand(false);
        let shop = gtk::Button::with_label("Loja  ↗");
        shop.add_css_class("tw-shop");
        shop.set_valign(gtk::Align::Center);
        shop.set_halign(gtk::Align::Center);
        shop.set_hexpand(true);
        shop.set_cursor_from_name(Some("pointer"));
        shop.update_property(&[gtk::accessible::Property::Label(&format!("Loja de {slug}"))]);
        let page = Rc::downgrade(page);
        let profile = profile.clone();
        let owner = owner.clone();
        let channel = slug.to_owned();
        shop.connect_clicked(move |button| {
            let Some(page) = page.upgrade() else { return };
            if !button.is_mapped() || !button.is_sensitive()
                || page.shown_twitch_profile().as_ref() != Some(&profile)
                || !page.twitch_menu.is_mapped() || !page.twitch_menu.is_sensitive()
                || page.rewards.busy.get() || !page.rewards.waiting.borrow().is_empty()
            {
                return;
            }
            {
                let accounts = page.program.borrow();
                let a = &accounts[page.account_index()];
                if a.write_failed || a.saved.ledger.pending.is_some() {
                    return;
                }
            }
            let Some(target) = page.store_target(profile.account, &channel)
                .filter(|t| Rc::ptr_eq(&t.owner, &owner) && t.checked(&page, || ()).is_some())
            else { return };
            // Same validated destination as the channel-store link in Twitch alerts.
            page.twitch_alert_store.set(Some(target));
            page.twitch_menu.popup();
            page.twitch_alert_store.take();
        });
        slot.append(&shop);
        line.append(&slot);
        Self { line, gains, next, shop }
    }

    fn update(&self, earned: u64, next: Next, enabled: bool) {
        let gains = format!("+{} pts", grouped_digits(earned));
        if self.gains.text().as_str() != gains {
            self.gains.set_text(&gains);
            self.gains.set_tooltip_text(Some(&gains));
        }
        let ready = matches!(next, Next::Ready(_));
        let text = match next {
            Next::Ready(_) => "Disponível".to_owned(),
            Next::Soon(minutes) => format!("◷ ≈ {minutes} min"),
            Next::Unknown => "—".to_owned(),
        };
        if self.next.text().as_str() != text {
            self.next.set_text(&text);
            self.next.set_tooltip_text(Some(&text));
            if ready {
                self.next.add_css_class("tw-ready");
            } else {
                self.next.remove_css_class("tw-ready");
            }
        }
        self.shop.set_visible(ready);
        self.shop.set_sensitive(enabled);
    }
}

impl LivesPage {
    pub(crate) fn refresh_dashboard(self: &Rc<Self>) {
        let d = &self.dashboard;
        d.root.set_visible(self.filter.get() != Some(Platform::Kick));
        let profile = self.shown_twitch_profile();
        let states = self.program.try_borrow().ok();
        let active = profile.and_then(|key| {
            let a = states.as_ref()?.get(self.account_index())?;
            Some((key, a))
        });
        let (changed, new_offers) = match (&*d.profile.borrow(), &active) {
            (Some((old, owner)), Some((key, a))) => (old != key, !Rc::ptr_eq(owner, &a.owner)),
            (None, None) => (false, false),
            _ => (true, true),
        };
        if changed || new_offers {
            if let Some(pop) = d.master.last_child().and_downcast::<gtk::Popover>() {
                pop.popdown();
            }
            // Store buttons capture the current offers. Only a profile change resets history.
            for row in d.rows.take().into_values() {
                d.channels.remove(&row.line);
            }
            d.profile.replace(active.as_ref().map(|(key, a)| (key.clone(), a.owner.clone())));
        }
        if changed {
            d.updated.set(None);
            d.records.remove_all();
            for scroll in &d.scrolls {
                scroll.vadjustment().set_value(0.);
            }
            d.disconnected.set_visible(active.is_none());
            d.deck.set_visible(active.is_some());
            d.actions.set_visible(active.is_some());
            d.tables.set_visible(active.is_some());
            if active.is_some() { skeleton::first_layout(&d.root); }
        }
        let Some((profile, a)) = active else { return };
        self.prepare_width(self.root.width());
        let t = now();
        let stamp = (t / 60, a.saved.serial, a.saved.ledger.entries.len(), a.write_failed);
        if d.updated.replace(Some(stamp)) != Some(stamp) {
            d.refresh_week(a, t);
        }
        for (kind, card) in program::KINDS.into_iter().zip(&d.timers) {
            let label = &card.time;
            let seconds = a.display_end(kind, t).unwrap_or(t).saturating_sub(t);
            let minutes = seconds.div_ceil(60);
            let text = if minutes == 0 {
                if a.game_sample[kind as usize].is_some_and(|s| s <= t && t - s < 600) ||
                    a.saved.ledger.entries.iter().any(|e| e.time <= t && e.package.kind == kind)
                {
                    "Inativo".into()
                } else {
                    "Sem registro".into()
                }
            } else if minutes < 60 {
                format!("{minutes} min")
            } else {
                format!("{} h {:02} min", minutes / 60, minutes % 60)
            };
            if label.text().as_str() != text {
                label.set_text(&text);
                if minutes == 0 {
                    label.add_css_class("tw-inactive");
                } else {
                    label.remove_css_class("tw-inactive");
                }
            }
            card.remaining.set_visible(minutes > 0);
            card.remaining.set_text(if minutes == 1 { "restante" } else { "restantes" });
            card.meter.set(seconds, 48 * 3600);
        }
        self.refresh_bonus_channels(a, &profile, t);
    }

    fn refresh_bonus_channels(self: &Rc<Self>, a: &Account, profile: &Profile, t: u64) {
        let d = &self.dashboard;
        let day = glib::DateTime::from_unix_local(t as i64).ok().and_then(|d| d.format("%F").ok());
        let daily = day.as_ref().and_then(|key| a.saved.daily.get(key.as_str()));
        let total = a.earned_today()
            .map_or_else(|| "—".into(), |n| format!("+{} pts", grouped_digits(n)));
        if d.today.text().as_str() != total {
            d.today.set_text(&total);
            d.today.set_tooltip_text(Some(&total));
        }
        let mut data = BTreeMap::new();
        for (slug, day) in daily.into_iter().flatten() {
            data.insert(slug.as_str(), (day.earned, Next::Unknown));
        }
        for slug in &a.partners {
            if a.channels.get(slug).is_some_and(|live| live.balance.is_some()) {
                data.entry(slug.as_str()).or_insert((0, Next::Unknown));
            }
        }
        let at = Instant::now();
        let offers = a.all_offers(at);
        d.renewals(a, at, &offers);
        for (p, balance) in a.next_bonuses(&offers, at) {
            let next = if balance >= p.offer.cost {
                Next::Ready(Reverse(balance))
            } else if self.advancing_twitch(profile.account, &p.slug, at) {
                Next::Soon(a.channels[&p.slug].minutes_left(p.offer.cost - balance))
            } else {
                continue;
            };
            data.entry(p.slug.as_str()).or_insert((0, Next::Unknown)).1 = next;
        }
        d.empty_channels.set_visible(data.is_empty());
        let mut rows = d.rows.borrow_mut();
        rows.retain(|slug, row| {
            let keep = data.contains_key(slug.as_str());
            if !keep { d.channels.remove(&row.line); }
            keep
        });
        let enabled = !self.rewards.busy.get() && self.rewards.waiting.borrow().is_empty()
            && a.saved.ledger.pending.is_none() && !a.write_failed;
        let mut ordered: Vec<_> = data.into_iter().collect();
        ordered.sort_by_key(|(_, (earned, next))| (*next, Reverse(*earned)));
        let mut previous: Option<gtk::Widget> = None;
        for (slug, (earned, next)) in ordered {
            let row = rows.entry(slug.to_owned()).or_insert_with(|| {
                let row = ChannelRow::new(self, profile, &a.owner, slug);
                d.channels.append(&row.line);
                row
            });
            row.update(earned, next, enabled);
            if row.line.prev_sibling() != previous {
                d.channels.reorder_child_after(&row.line, previous.as_ref());
            }
            previous = Some(row.line.clone().upcast());
        }
    }
}

#[cfg(test)]
impl Dashboard {
    pub(super) fn fixture_timer_fractions(&self) -> [f64; 3] {
        ORDER.map(|kind| {
            let meter = &self.timers[kind as usize].meter;
            assert!(meter.area.is_mapped());
            meter.fraction.get()
        })
    }
}
