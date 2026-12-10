use crate::chrome_pages::{ErrorToast, heading, note};
use gtk::prelude::*;
use gtk4 as gtk;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
};
#[cfg(feature = "lives-media")]
use crate::chrome_lives_media::{Media, TwitchMonitor};
#[cfg(feature = "lives-media")]
use webkit6::prelude::WebViewExt;

pub(crate) const STYLE: &str = include_str!("chrome_lives.css");

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Platform {
    Twitch,
    Kick,
}

impl Platform {
    const ALL: [Self; 2] = [Self::Twitch, Self::Kick];

    fn class(self) -> &'static str {
        match self {
            Self::Twitch => "twitch",
            Self::Kick => "kick",
        }
    }

    fn icon(self) -> gtk::Image {
        let data = match self {
            Self::Twitch => include_bytes!("../runtime/lives/twitch.svg").as_slice(),
            Self::Kick => include_bytes!("../runtime/lives/kick.svg").as_slice(),
        };
        let icon = gtk::Image::new();
        if let Ok(texture) = gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from_static(data)) {
            icon.set_paintable(Some(&texture));
        }
        icon.set_pixel_size(13);
        icon
    }

    fn title(self) -> &'static str {
        match self {
            Self::Twitch => "Twitch",
            Self::Kick => "Kick",
        }
    }

    fn login_url(self) -> &'static str {
        match self {
            Self::Twitch => "https://www.twitch.tv/login",
            Self::Kick => "https://kick.com/",
        }
    }

    fn index(self) -> usize {
        usize::from(self == Self::Kick)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Channel {
    platform: Platform,
    name: String,
}

impl Channel {
    fn named(platform: Platform, name: &str) -> Option<Self> {
        let name = name.strip_prefix('@').unwrap_or(name);
        if name.is_empty()
            || name.len() > 25
            || !name.bytes().all(|b| {
                b.is_ascii_alphanumeric() || b == b'_' || (platform == Platform::Kick && b == b'-')
            })
        {
            return None;
        }
        Some(Self {
            platform,
            name: name.to_ascii_lowercase(),
        })
    }

    fn link(value: &str) -> Option<Self> {
        let value = value
            .strip_prefix("https://")
            .or_else(|| value.strip_prefix("http://"))
            .unwrap_or(value);
        let (host, name) = value.split_once('/')?;
        let platform = match host.to_ascii_lowercase().as_str() {
            "www.twitch.tv" | "twitch.tv" => Platform::Twitch,
            "www.kick.com" | "kick.com" => Platform::Kick,
            _ => return None,
        };
        if name.starts_with('@') {
            return None;
        }
        Self::named(platform, name.strip_suffix('/').unwrap_or(name))
    }

    fn url(&self) -> String {
        let prefix = match self.platform {
            Platform::Twitch => "https://www.twitch.tv/",
            Platform::Kick => "https://kick.com/",
        };
        format!("{prefix}{}", self.name)
    }
}

fn manual_batch(
    text: &str,
    filter: Option<Platform>,
    catalog: &[Channel],
    stored: &[Channel],
) -> Result<Vec<Channel>, &'static str> {
    if text.len() > 220 {
        return Err("A lista é longa demais.");
    }
    let mut batch = Vec::new();
    let mut counts = [0; 2];
    for entry in text.split(',').map(str::trim) {
        let channel = Channel::link(entry)
            .or_else(|| filter.and_then(|p| Channel::named(p, entry)))
            .ok_or("Cole links oficiais ou digite nomes na aba da plataforma.")?;
        let count = &mut counts[channel.platform.index()];
        *count += 1;
        if *count > 2 {
            return Err("Adicione até dois canais por plataforma de cada vez.");
        }
        if catalog.contains(&channel) || stored.contains(&channel) || batch.contains(&channel) {
            return Err("Um dos canais já está na lista ou foi repetido.");
        }
        batch.push(channel);
    }
    if stored.len() + batch.len() > 64 {
        return Err("A lista manual está cheia.");
    }
    Ok(batch)
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label.set_xalign(0.0);
    label
}

fn show_login_identity(button: &gtk::Button, platform: Platform, username: Option<&str>) {
    let content = button.child().unwrap().downcast::<gtk::Box>().unwrap();
    let name = content.first_child().unwrap().next_sibling().unwrap().downcast::<gtk::Label>().unwrap();
    let check = name.next_sibling().unwrap();
    let description = if let Some(username) = username {
        name.set_text(username);
        check.set_visible(true);
        button.add_css_class("connected");
        format!("{} conectada como {}", platform.title(), username)
    } else {
        let text = format!("Logar na {}", platform.title());
        name.set_text(&text);
        check.set_visible(false);
        button.remove_css_class("connected");
        format!("Entrar na {} e abrir o menu da conta.", platform.title())
    };
    button.set_tooltip_text(Some(&description));
    button.update_property(&[gtk::accessible::Property::Label(&description)]);
}

fn panel(title: &str, cut_left: bool, cut_right: bool) -> (gtk::Box, gtk::Overlay) {
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let header = gtk::Overlay::new();
    let plate = gtk::DrawingArea::new();
    plate.set_content_height(44);
    plate.set_draw_func(move |_, cr, width, height| {
        let (w, h) = (f64::from(width), f64::from(height));
        let l = if cut_left { 12.0 } else { 0.0 };
        let r = if cut_right { 12.0 } else { 0.0 };
        cr.set_source_rgb(216.0 / 255.0, 215.0 / 255.0, 206.0 / 255.0);
        cr.move_to(l, 0.0);
        for (x, y) in [(w - r, 0.0), (w, r), (w, h), (0.0, h), (0.0, l)] {
            cr.line_to(x, y);
        }
        cr.close_path();
        let _ = cr.fill();
        cr.set_line_width(1.0);
        for i in 0..11 {
            let x = w - 49.0 - 10.0 * f64::from(i);
            if x < if cut_left { 95.0 } else { 126.0 } {
                break;
            }
            let n = if i % 3 == 0 { 2.0 } else { 1.4 };
            cr.set_source_rgba(0.2, 0.25, 0.26, 0.20 + f64::from(i % 3) * 0.16);
            cr.move_to(x - n, 22.0 - n);
            cr.line_to(x + n, 22.0 + n);
            cr.move_to(x + n, 22.0 - n);
            cr.line_to(x - n, 22.0 + n);
            let _ = cr.stroke();
        }
    });
    header.set_child(Some(&plate));
    let title = label(title, "lives-panel-title");
    title.set_valign(gtk::Align::Center);
    header.add_overlay(&title);
    panel.append(&header);
    (panel, header)
}

fn grouped_digits(value: u64) -> String {
    let digits = value.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    grouped
}

#[cfg(feature = "lives-media")]
fn parse_chat_balance(value: &str) -> Option<u64> {
    let value = value.trim();
    if value.is_empty() || value.len() > 26 { return None; }
    if value.bytes().all(|b| b.is_ascii_digit()) { return value.parse().ok(); }
    let separator = if value.contains('.') && !value.contains(',') { '.' }
        else if value.contains(',') && !value.contains('.') { ',' } else { return None };
    let groups: Vec<_> = value.split(separator).collect();
    if groups.len() < 2 || groups[0].is_empty() || groups[0].len() > 3
        || groups.iter().any(|g| !g.bytes().all(|b| b.is_ascii_digit()))
        || groups[1..].iter().any(|g| g.len() != 3) { return None; }
    groups.concat().parse().ok()
}

#[cfg(feature = "lives-media")]
const TWITCH_CHAT_BALANCE: &str = r#"(()=>{
    const visible = e => !!e && e.getClientRects().length > 0 && getComputedStyle(e).visibility === 'visible';
    const summaries = [...document.querySelectorAll('.community-points-summary, [data-test-selector="community-points-summary"]')].filter(visible);
    if (summaries.length !== 1) return '#summary';
    const balances = [...summaries[0].querySelectorAll('[data-test-selector="copo-balance-string"]')].filter(visible);
    if (balances.length !== 1) return '#value';
    return (balances[0].innerText ?? '').trim().slice(0, 27);
})()"#;

#[cfg(feature = "lives-media")]
const KICK_CHAT_BALANCE: &str = r#"(()=>{
    const visible = e => !!e && e.getClientRects().length > 0 && getComputedStyle(e).visibility === 'visible';
    const buttons = [...document.querySelectorAll('button[data-testid="channel-points-button"]')].filter(visible);
    if (buttons.length !== 1) return '';
    const values = [...buttons[0].querySelectorAll('[data-testid="channel-points-value"]')].filter(visible);
    if (values.length !== 1 || values[0].children.length !== 0) return '';
    return values[0].textContent.trim().slice(0, 27);
})()"#;

#[cfg(feature = "lives-media")]
fn is_selected_chat_uri(uri: &str, channel: &Channel) -> bool {
    let host = match channel.platform { Platform::Twitch => "www.twitch.tv", Platform::Kick => "kick.com" };
    gtk::glib::Uri::parse(uri, gtk::glib::UriFlags::NONE).ok().is_some_and(|uri|
        uri.scheme() == "https" && uri.host().as_deref() == Some(host) && uri.userinfo().is_none()
            && matches!(uri.port(), -1 | 443) && uri.path() == format!("/popout/{}/chat", channel.name))
}

#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
fn record_site_check(
    dir: Option<&std::path::Path>,
    seen: &RefCell<std::collections::BTreeSet<&'static str>>,
    event: &'static str,
    raw: &str,
) {
    // Accept fixed diagnostics only. The caller must scope the result to the current document.
    let message = match raw {
        "#profile_toggle" => "Controle da conta ausente ou múltiplo.",
        "#profile_region" => "Controle fora do cabeçalho esperado.",
        "#profile_collapsed" => "Controle sem indicação de menu aberto.",
        "#menu_count" => "Menu visível ausente ou múltiplo.",
        "#menu_reference" => "Menu sem vínculo com o controle.",
        "#menu_exit" => "Ação de sair ausente ou múltipla no menu.",
        "#profile_link" => "Link da própria conta ausente ou múltiplo.",
        "#profile_path" => "Link da própria conta fora do formato esperado.",
        "#summary" => "Resumo de pontos ausente ou múltiplo.",
        "#value" => "Indicador de saldo ausente ou múltiplo.",
        "#scope" => "Página do chat fora da origem ou rota esperada.",
        "#read_failed" => "A leitura do documento não retornou texto.",
        "#invalid_number" => "O indicador não retornou saldo numérico exato.",
        "#detected" => "Indicador de saldo válido no documento atual.",
        _ => return,
    };
    if let Some(dir) = dir && seen.borrow_mut().insert(message) {
        crate::chrome_activity::emit(dir, None, "info", event, message);
    }
}

#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
fn record_login_diagnostic(
    dir: Option<&Path>,
    seen: &RefCell<std::collections::BTreeSet<&'static str>>,
    event: &'static str,
    message: &'static str,
) {
    if let Some(dir) = dir && seen.borrow_mut().insert(event) {
        crate::chrome_activity::emit(dir, None, "erro", event, message);
    }
}

fn balance_coin() -> gtk::DrawingArea {
    let coin = gtk::DrawingArea::new();
    coin.set_content_width(10);
    coin.set_content_height(10);
    coin.set_valign(gtk::Align::Center);
    coin.add_css_class("lives-balance-value");
    coin.set_draw_func(|widget, cr, _, _| {
        let color = widget.color();
        cr.set_source_rgb(color.red().into(), color.green().into(), color.blue().into());
        for (x, y, w, h) in [(2., 0., 6., 2.), (0., 2., 10., 1.), (0., 3., 4., 4.),
            (6., 3., 4., 4.), (0., 7., 10., 1.), (2., 8., 6., 2.)] {
            cr.rectangle(x, y, w, h);
        }
        let _ = cr.fill();
    });
    coin
}

fn balance_strip(points: Option<u64>) -> gtk::Overlay {
    let strip = gtk::Overlay::new();
    let plate = gtk::DrawingArea::new();
    plate.set_content_height(17);
    plate.set_draw_func(|_, cr, w, h| {
        let (w, h) = (f64::from(w), f64::from(h));
        cr.set_source_rgb(0.212, 0.247, 0.239);
        cr.move_to(0.0, 3.0);
        for (x, y) in [
            (6.0, 0.0), (w - 6.0, 0.0), (w, 3.0), (w, h - 3.0),
            (w - 6.0, h), (6.0, h), (0.0, h - 3.0),
        ] {
            cr.line_to(x, y);
        }
        cr.close_path();
        let _ = cr.fill();
    });
    strip.set_child(Some(&plate));
    let caption = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    caption.set_halign(gtk::Align::Center);
    caption.set_valign(gtk::Align::Center);
    caption.append(&label("Saldo", "lives-balance-caption"));
    let reading = gtk::Box::new(gtk::Orientation::Horizontal, 3);
    if let Some(points) = points {
        let coin = balance_coin();
        reading.append(&coin);
        reading.append(&label(&format!("{} pts", grouped_digits(points)), "lives-balance-value"));
    } else {
        reading.append(&label("Indisponível", "lives-balance-caption"));
    }
    caption.append(&reading);
    strip.add_overlay(&caption);
    strip
}

fn video_action_glyph(chest: bool, button: &gtk::Button) -> gtk::DrawingArea {
    let icon = gtk::DrawingArea::new();
    icon.set_content_width(17);
    icon.set_content_height(17);
    icon.set_halign(gtk::Align::Center);
    icon.set_valign(gtk::Align::Center);
    let button = button.downgrade();
    icon.set_draw_func(move |widget, cr, _, _| {
        let color = widget.color();
        cr.set_source_rgb(color.red().into(), color.green().into(), color.blue().into());
        cr.scale(17.0 / 20.0, 17.0 / 20.0);
        cr.set_line_width(1.6);
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        if chest {
            cr.move_to(3.0, 8.0);
            for (x, y) in [(3., 5.), (6., 3.), (14., 3.), (17., 5.), (17., 8.)] {
                cr.line_to(x, y);
            }
            cr.rectangle(3.0, 8.0, 14.0, 8.0);
            cr.move_to(3.0, 11.0);
            cr.line_to(17.0, 11.0);
            cr.rectangle(9.0, 10.0, 2.0, 3.0);
        } else if button.upgrade().is_some_and(|b| b.has_css_class("video-hidden")) {
            cr.move_to(7.0, 4.0);
            cr.line_to(16.0, 10.0);
            cr.line_to(7.0, 16.0);
            cr.close_path();
        } else {
            cr.move_to(8.5, 5.5);
            for (x, y) in [(12.5, 5.5), (12.5, 8.5), (17., 6.), (17., 14.), (13.5, 12.)] {
                cr.line_to(x, y);
            }
            cr.move_to(12.5, 13.5);
            for (x, y) in [(3.5, 13.5), (3.5, 5.5), (4.5, 5.5)] {
                cr.line_to(x, y);
            }
            cr.move_to(2.0, 2.5);
            cr.line_to(18.0, 17.5);
        }
        let _ = cr.stroke();
    });
    icon
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EmptyPanel {
    Channels,
    Video,
    Chat,
}

struct EmptySlot {
    root: gtk::Overlay,
    title: gtk::Label,
    hint: gtk::Label,
}

impl EmptySlot {
    fn new(panel: EmptyPanel, title: &str, hint: &str) -> Self {
        let root = gtk::Overlay::new();
        root.add_css_class("lives-empty");
        root.set_vexpand(true);
        let corners = gtk::DrawingArea::new();
        corners.set_can_target(false);
        corners.set_draw_func(move |_, cr, width, height| {
            let (w, h) = (f64::from(width), f64::from(height));
            let (x, y) = if panel == EmptyPanel::Video {
                (w * 0.14, h * 0.14)
            } else {
                (8.0, 8.0)
            };
            if w < 2.0 * x + 24.0 || h < 2.0 * y + 24.0 {
                return;
            }
            cr.set_source_rgb(0.349, 0.388, 0.420);
            cr.set_line_width(1.0);
            for (cx, cy, dx, dy) in [
                (x, y, 1.0, 1.0),
                (w - x, y, -1.0, 1.0),
                (x, h - y, 1.0, -1.0),
                (w - x, h - y, -1.0, -1.0),
            ] {
                let (cx, cy) = (cx.floor() + 0.5, cy.floor() + 0.5);
                cr.move_to(cx + dx * 11.0, cy);
                cr.line_to(cx, cy);
                cr.line_to(cx, cy + dy * 11.0);
            }
            let _ = cr.stroke();
        });
        root.set_child(Some(&corners));
        let block = gtk::Box::new(gtk::Orientation::Vertical, 5);
        block.set_valign(gtk::Align::Center);
        block.set_halign(gtk::Align::Fill);
        block.set_margin_start(14);
        block.set_margin_end(14);
        let (pixel, mask) = match panel {
            EmptyPanel::Channels => (
                3,
                [
                    "#.....#", ".#...#.", "#.#.#.#", ".##.##.", "...#...", "...#...", "..###..",
                ],
            ),
            EmptyPanel::Video => (
                8,
                [
                    "#######", "#.#...#", "#.##..#", "#.###.#", "#.##..#", "#.#...#", "#######",
                ],
            ),
            EmptyPanel::Chat => (
                3,
                [
                    "#######", "#.....#", "#.#.#.#", "#.....#", "######.", ".#.#...", ".##....",
                ],
            ),
        };
        let icon = gtk::DrawingArea::new();
        icon.set_content_width(pixel * 7);
        icon.set_content_height(pixel * 7);
        icon.set_halign(gtk::Align::Center);
        icon.set_draw_func(move |_, cr, _, _| {
            if panel == EmptyPanel::Chat {
                cr.set_source_rgb(0.788, 0.706, 0.878);
            } else {
                cr.set_source_rgb(0.827, 0.898, 0.671);
            }
            for (y, line) in mask.iter().enumerate() {
                for (x, ch) in line.bytes().enumerate() {
                    if ch == b'#' {
                        cr.rectangle(
                            f64::from(pixel) * x as f64,
                            f64::from(pixel) * y as f64,
                            f64::from(pixel),
                            f64::from(pixel),
                        );
                    }
                }
            }
            let _ = cr.fill();
        });
        block.append(&icon);
        let title = label(title, "lives-empty-title");
        let hint = label(hint, "lives-empty-hint");
        if panel == EmptyPanel::Video {
            title.add_css_class("video");
        }
        for text in [&title, &hint] {
            text.set_wrap(true);
            text.set_justify(gtk::Justification::Center);
            text.set_xalign(0.5);
            block.append(text);
        }
        root.add_overlay(&block);
        Self { root, title, hint }
    }

    fn set(&self, title: &str, hint: &str) {
        self.title.set_text(title);
        self.hint.set_text(hint);
    }
}

fn bonuses() -> (gtk::Box, gtk::Box) {
    let section = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let context = gtk::Box::new(gtk::Orientation::Vertical, 0);
    context.set_hexpand(true);
    context.append(&label("Bônus de live", "lives-section-title"));
    context.append(&label("Pontos do canal", "lives-caption"));
    header.append(&context);
    let reserve = gtk::Overlay::new();
    reserve.set_valign(gtk::Align::Center);
    let plate = gtk::DrawingArea::new();
    plate.set_draw_func(|_, cr, width, height| {
        let (w, h) = (f64::from(width), f64::from(height));
        cr.set_source_rgb(48.0 / 255.0, 55.0 / 255.0, 59.0 / 255.0);
        cr.move_to(0.0, 0.0);
        for (x, y) in [(w - 7.0, 0.0), (w, 7.0), (w, h), (7.0, h), (0.0, h - 7.0)] {
            cr.line_to(x, y);
        }
        cr.close_path();
        let _ = cr.fill();
    });
    reserve.set_child(Some(&plate));
    let limit = gtk::Box::new(gtk::Orientation::Vertical, 1);
    limit.add_css_class("lives-limit");
    limit.set_width_request(115);
    limit.append(&label("Reserva por bônus", "lives-limit-title"));
    let duration = label("", "lives-caption");
    duration.set_markup("Até <span size='13500' weight='bold' foreground='#eff0f2'>48 h</span> guardadas");
    limit.append(&duration);
    reserve.add_overlay(&limit);
    reserve.set_measure_overlay(&limit, true);
    header.append(&reserve);
    section.append(&header);

    let modules = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    modules.set_homogeneous(true);
    for (title, class, icon, prices) in [
        (
            "Drop +10%",
            "drop",
            ["..##..", ".#..#.", "######", ".####.", "..##..", "..##.."],
            [["200", "550", "900", "1.700"], ["110", "300", "500", "950"]],
        ),
        (
            "XP +10%",
            "xp",
            ["...##.", "..##..", ".####.", "..###.", "..##..", ".#...."],
            [
                ["300", "800", "1.300", "2.500"],
                ["170", "450", "700", "1.400"],
            ],
        ),
        (
            "Captura +10%",
            "capture",
            ["##..##", "#....#", "..##..", "..##..", "#....#", "##..##"],
            [
                ["450", "1.250", "2.000", "3.800"],
                ["250", "700", "1.100", "2.100"],
            ],
        ),
    ] {
        let module = gtk::Box::new(gtk::Orientation::Vertical, 0);
        module.add_css_class("lives-module");
        module.add_css_class(class);
        let band = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        band.add_css_class("lives-module-title");
        let pixel = gtk::DrawingArea::new();
        pixel.set_content_width(18);
        pixel.set_content_height(18);
        pixel.set_valign(gtk::Align::Center);
        pixel.set_draw_func(move |widget, cr, _, _| {
            let color = widget.color();
            cr.set_source_rgb(
                color.red().into(),
                color.green().into(),
                color.blue().into(),
            );
            for (y, line) in icon.iter().enumerate() {
                for (x, ch) in line.bytes().enumerate() {
                    if ch == b'#' {
                        cr.rectangle((x * 3) as f64, (y * 3) as f64, 3.0, 3.0);
                    }
                }
            }
            let _ = cr.fill();
        });
        band.append(&pixel);
        band.append(&label(title, "lives-module-name"));
        let band_overlay = gtk::Overlay::new();
        band_overlay.set_child(Some(&band));
        let stripe = gtk::DrawingArea::new();
        stripe.set_can_target(false);
        stripe.set_draw_func(|_, cr, width, height| {
            let (x, h) = (f64::from(width) * 0.81, f64::from(height - 2));
            cr.set_source_rgb(0.212, 0.239, 0.255);
            cr.move_to(x, 0.0);
            cr.line_to(x + 9.0, 0.0);
            cr.line_to(x + 9.0 - h * 0.57, h);
            cr.line_to(x - h * 0.57, h);
            cr.close_path();
            let _ = cr.fill();
        });
        band_overlay.add_overlay(&stripe);
        module.append(&band_overlay);
        let grid = gtk::Grid::new();
        for (column, value) in ["Plataforma", "1h", "3h", "5h", "10h"]
            .into_iter()
            .enumerate()
        {
            let cell = label(value, "lives-cost-heading");
            cell.set_xalign(if column == 0 { 0.0 } else { 1.0 });
            grid.attach(&cell, column as i32, 0, 1, 1);
        }
        for (row, (p, prices)) in Platform::ALL.into_iter().zip(prices).enumerate() {
            let brand = gtk::Box::new(gtk::Orientation::Horizontal, 5);
            brand.add_css_class("lives-cost-platform");
            brand.add_css_class(p.class());
            brand.append(&p.icon());
            brand.append(&label(p.title(), "lives-brand-name"));
            grid.attach(&brand, 0, row as i32 + 1, 1, 1);
            for (column, price) in prices.into_iter().enumerate() {
                let value = label(price, "lives-cost");
                value.set_xalign(1.0);
                value.set_hexpand(true);
                if column % 2 == 0 {
                    value.add_css_class("stripe");
                }
                grid.attach(&value, column as i32 + 1, row as i32 + 1, 1, 1);
            }
        }
        module.append(&grid);
        modules.append(&module);
    }
    section.append(&modules);
    (section, modules)
}

fn checklist() -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    row.set_homogeneous(true);
    row.add_css_class("lives-checklist");
    for (index, (title, text, number)) in [
        ("Checklist de bônus", "Da live ao bônus.", ""),
        ("Conecte", "Entre na Twitch ou na Kick.", "01"),
        ("Assista", "Abra a live no canal oficial.", "02"),
        ("Resgate", "Use os pontos no canal.", "03"),
    ]
    .into_iter()
    .enumerate()
    {
        let card = gtk::Overlay::new();
        card.add_css_class("lives-check-card");
        let plate = gtk::DrawingArea::new();
        plate.set_content_height(74);
        plate.add_css_class("lives-check-plate");
        plate.set_draw_func(|widget, cr, width, height| {
            let (w, h) = (f64::from(width), f64::from(height));
            let color = widget.color();
            cr.set_source_rgb(
                color.red().into(),
                color.green().into(),
                color.blue().into(),
            );
            cr.move_to(0.0, 0.0);
            for (x, y) in [
                (w, 0.0),
                (w, h - 14.0),
                (w - 14.0, h),
                (14.0, h),
                (0.0, h - 14.0),
            ] {
                cr.line_to(x, y);
            }
            cr.close_path();
            let _ = cr.fill();
        });
        card.set_child(Some(&plate));
        let stamp = gtk::Overlay::new();
        stamp.set_can_target(false);
        stamp.set_overflow(gtk::Overflow::Hidden);
        let stamp_data = [
            include_bytes!("../runtime/lives/check-0.svg").as_slice(),
            include_bytes!("../runtime/lives/check-1.svg").as_slice(),
            include_bytes!("../runtime/lives/check-2.svg").as_slice(),
            include_bytes!("../runtime/lives/check-3.svg").as_slice(),
        ][index];
        {
            let watermark = gtk::DrawingArea::new();
            let surface = gtk::gdk_pixbuf::Pixbuf::from_read(std::io::Cursor::new(stamp_data)).ok();
            if let Some(surface) = surface {
                use gtk::gdk::prelude::GdkCairoContextExt;
                watermark.set_draw_func(move |_, cr, width, height| {
                    let size = (f64::from(width) * 0.40).clamp(74.0, 110.0);
                    cr.rectangle(0.0, 0.0, f64::from(width), f64::from(height));
                    cr.clip();
                    cr.translate(f64::from(width) - size * 0.74, -size * 0.30);
                    cr.scale(
                        size / f64::from(surface.width()),
                        size / f64::from(surface.height()),
                    );
                    cr.set_source_pixbuf(&surface, 0.0, 0.0);
                    cr.source().set_filter(gtk::cairo::Filter::Nearest);
                    let _ = cr.paint_with_alpha(0.17);
                });
                stamp.set_child(Some(&watermark));
                card.add_overlay(&stamp);
            }
        }
        let heading = label(title, "lives-check-title");
        heading.set_halign(gtk::Align::Start);
        heading.set_valign(gtk::Align::Start);
        heading.set_ellipsize(gtk::pango::EllipsizeMode::End);
        heading.set_margin_start(13);
        heading.set_margin_end(13);
        heading.set_margin_top(8);
        card.add_overlay(&heading);
        let description = label(text, "lives-caption");
        description.set_wrap(true);
        description.set_lines(2);
        description.set_ellipsize(gtk::pango::EllipsizeMode::End);
        description.set_margin_start(13);
        description.set_margin_end(if index == 0 { 12 } else { 84 });
        description.set_valign(gtk::Align::Start);
        description.set_margin_top(38);
        card.add_overlay(&description);
        if !number.is_empty() {
            let number = label(number, "lives-step");
            number.set_halign(gtk::Align::End);
            number.set_valign(gtk::Align::End);
            number.set_margin_end(12);
            number.set_margin_bottom(5);
            card.add_overlay(&number);
        }
        row.append(&card);
    }
    row
}

type OpenOfficial = dyn Fn(u8, String, &ErrorToast);

#[cfg(feature = "lives-media")]
#[derive(Clone)]
struct PendingAutomaticPause {
    account: u8,
    channel: Channel,
    view: webkit6::WebView,
    monitor: Rc<RefCell<TwitchMonitor>>,
    navigation: u64,
    id: u64,
    deadline: std::time::Instant,
    checking: bool,
}

pub(crate) struct LivesPage {
    pub(crate) root: gtk::Overlay,
    pub(crate) error: ErrorToast,
    list: gtk::Box,
    tabs: [gtk::Button; 3],
    counts: [gtk::Label; 3],
    empty: EmptySlot,
    list_scroll: gtk::ScrolledWindow,
    player: EmptySlot,
    chat: EmptySlot,
    video_toggle: gtk::Button,
    #[cfg(feature = "lives-media")]
    video_resume: gtk::Button,
    login_controls: [gtk::Button; 2],
    balance_rows: RefCell<Vec<(gtk::Label, gtk::Overlay)>>,
    #[cfg(feature = "lives-media")]
    chat_balance: RefCell<Option<(u8, Channel, u64)>>,
    #[cfg(feature = "lives-media")]
    chat_balance_revision: Cell<u64>,
    #[cfg(all(test, feature = "lives-media"))]
    chat_balance_test_hold: Cell<bool>,
    #[cfg(all(test, feature = "lives-media"))]
    chat_balance_test_value: Cell<Option<u64>>,
    #[cfg(all(test, feature = "lives-media"))]
    chat_balance_test_delivery: RefCell<Option<Box<dyn FnOnce()>>>,
    balance_inline: Cell<bool>,
    channel_actions_width: gtk::SizeGroup,
    video_cover: gtk::Box,
    chest: gtk::Button,
    auto: gtk::ToggleButton,
    auto_state: gtk::Label,
    auto_dir: Option<PathBuf>,
    auto_scope: RefCell<Option<(String, String)>>,
    updating_auto: Cell<bool>,
    #[cfg(feature = "lives-media")]
    media: RefCell<Option<(u8, Media)>>,
    #[cfg(feature = "lives-media")]
    // This owns storage only; game scope and platform login validity are checked separately.
    media_sessions: RefCell<[Option<webkit6::NetworkSession>; 4]>,
    #[cfg(feature = "lives-media")]
    login_window: RefCell<Option<gtk::Window>>,
    #[cfg(feature = "lives-media")]
    login_surface: RefCell<Option<gtk::Window>>,
    #[cfg(feature = "lives-media")]
    login_owner: Cell<Option<(u8, Platform)>>,
    #[cfg(feature = "lives-media")]
    login_generation: Cell<u64>,
    #[cfg(feature = "lives-media")]
    loaded_channel: RefCell<Option<Channel>>,
    #[cfg(all(test, feature = "lives-media"))]
    fixture_media_loads: Cell<(u32, u32)>,
    #[cfg(feature = "lives-media")]
    video_crash_retried: Cell<bool>,
    #[cfg(feature = "lives-media")]
    video_recovery_revision: Cell<u64>,
    #[cfg(feature = "lives-media")]
    manual_video_revision: Cell<Option<u64>>,
    #[cfg(feature = "lives-media")]
    pending_automatic_pause: RefCell<Option<PendingAutomaticPause>>,
    #[cfg(feature = "lives-media")]
    automatic_pause_serial: Cell<u64>,
    #[cfg(feature = "lives-media")]
    twitch_monitor: RefCell<Option<(webkit6::WebView, Rc<RefCell<TwitchMonitor>>)>>,
    #[cfg(feature = "lives-media")]
    media_dir: RefCell<Option<std::path::PathBuf>>,
    #[cfg(feature = "lives-media")]
    composer: gtk::Box,
    input: gtk::Entry,
    account: Rc<Cell<u8>>,
    open_official: Rc<OpenOfficial>,
    shown_account: Cell<u8>,
    catalog: RefCell<Vec<Channel>>,
    display_catalog: RefCell<Vec<Channel>>,
    stale_catalog: RefCell<[Option<Vec<Channel>>; 2]>,
    viewers: RefCell<BTreeMap<String, u32>>,
    manual: RefCell<[Vec<Channel>; 4]>,
    selected: RefCell<Option<Channel>>,
    saved_selection: RefCell<[Option<Channel>; 4]>,
    filter: Cell<Option<Platform>>,
    expanded: [Cell<bool>; 2],
    complete: Cell<bool>,
    selection_buttons: RefCell<Vec<(Channel, gtk::Button)>>,
    #[cfg(test)]
    fixture_list_builds: Cell<u32>,
    audience_rows: RefCell<Vec<(Channel, gtk::Box, gtk::Label, gtk::Button)>>,
}

impl LivesPage {
    pub(crate) fn catalog_waiting(&self) {
        self.empty.root.set_visible(false);
        self.list_scroll.set_visible(true);
    }

    pub(crate) fn select_account(self: &Rc<Self>, account: u8) -> bool {
        self.account.set(account);
        if self.shown_account.get() == account {
            return false;
        }
        let old = self.account_index();
        if let Some(channel) = self.selected.borrow().clone() {
            self.saved_selection.borrow_mut()[old] = self.auto_scope.borrow().as_ref().map(|_| channel);
        }
        self.clear_view(account);
        true
    }

    pub(crate) fn forget_saved_selection(&self, account: u8) {
        if let Some(index) = account.checked_sub(1).map(usize::from).filter(|index| *index < 4) {
            self.saved_selection.borrow_mut()[index] = None;
        }
    }

    pub(crate) fn reset(self: &Rc<Self>, account: u8) {
        self.forget_saved_selection(account);
        self.clear_view(account);
    }

    fn clear_view(self: &Rc<Self>, account: u8) {
        #[cfg(feature = "lives-media")]
        {
            self.close_login();
            self.invalidate_chat_balance();
            self.invalidate_video_recovery();
            self.video_crash_retried.set(false);
            self.loaded_channel.borrow_mut().take();
            let previous = self.media.borrow_mut().take();
            if let Some((_, media)) = previous {
                self.player.root.remove_overlay(&media.player);
                self.chat.root.remove_overlay(&media.chat);
                media.clear();
            }
        }
        self.error.hide();
        for (platform, button) in Platform::ALL.into_iter().zip(&self.login_controls) {
            show_login_identity(button, platform, None);
        }
        self.auto_scope.borrow_mut().take();
        self.show_auto_preference(false);
        self.auto.set_sensitive(false);
        if self.shown_account.replace(account) != account {
            self.input.set_text("");
        }
        self.catalog.borrow_mut().clear();
        self.display_catalog.borrow_mut().clear();
        self.stale_catalog.replace([None, None]);
        self.viewers.borrow_mut().clear();
        self.selected.borrow_mut().take();
        self.set_video_hidden(false);
        self.complete.set(false);
        self.refresh();
    }

    #[cfg(test)]
    fn set_catalog(self: &Rc<Self>, twitch: &[String], kick: &[String], complete: bool) {
        self.update_catalog(twitch, kick, &BTreeMap::new(), complete);
    }

    #[cfg(test)]
    fn update_catalog(
        self: &Rc<Self>,
        twitch: &[String],
        kick: &[String],
        viewers: &BTreeMap<String, u32>,
        complete: bool,
    ) {
        self.update_catalog_inner(twitch, kick, viewers, complete);
    }

    fn update_catalog_inner(
        self: &Rc<Self>, twitch: &[String], kick: &[String], viewers: &BTreeMap<String, u32>,
        complete: bool,
    ) {
        let catalog: Vec<_> = twitch
            .iter()
            .chain(kick)
            .filter_map(|url| Channel::link(url))
            .collect();
        let restored = if self.auto_scope.borrow().is_some()
            && self.shown_account.get() == self.account.get() && self.selected.borrow().is_none()
        {
            let mut selections = self.saved_selection.borrow_mut();
            let saved = &mut selections[self.account_index()];
            if saved.as_ref().is_some_and(|channel| catalog.contains(channel)) {
                self.selected.replace(saved.take());
                true
            } else {
                if complete {
                    saved.take();
                }
                false
            }
        } else { false };
        let stale = self.stale_catalog.borrow();
        let display: Vec<_> = Platform::ALL.into_iter().flat_map(|platform| {
            let list = stale[platform.index()].as_deref().unwrap_or(&catalog);
            list.iter().filter(move |channel| channel.platform == platform).cloned()
        }).collect();
        drop(stale);
        let same_catalog = *self.display_catalog.borrow() == display;
        let filter = self.filter.get();
        let same_visible = self.display_catalog.borrow().iter().filter(|channel| filter.is_none_or(|p| channel.platform == p))
            .eq(display.iter().filter(|channel| filter.is_none_or(|p| channel.platform == p)));
        self.catalog.replace(catalog);
        self.display_catalog.replace(display);
        if same_catalog && !restored && *self.viewers.borrow() == *viewers && self.complete.get() == complete {
            self.refresh_empty();
            return;
        }
        self.complete.set(complete);
        self.viewers.replace(viewers.clone());
        if same_visible {
            self.update_tabs();
            self.refresh_empty();
            for (channel, metric, value, open) in self.audience_rows.borrow().iter() {
                let count = viewers.get(&channel.url());
                if let Some(count) = count { value.set_label(&grouped_digits(u64::from(*count))); }
                metric.set_visible(count.is_some());
                open.set_hexpand(count.is_none());
            }
            if restored { self.show_selection(false); }
            return;
        }
        let current = self.root.root().and_then(|root| root.downcast::<gtk::Window>().ok())
            .and_then(|window| gtk::prelude::GtkWindowExt::focus(&window));
        let focused = self.selection_buttons.borrow().iter().find(|(_, button)|
            current.as_ref().is_some_and(|widget| widget == button.upcast_ref::<gtk::Widget>()))
            .map(|(channel, _)| channel.clone());
        let official = |button: &gtk::Button| button.parent()?.last_child()?.last_child();
        let focused_official = self.selection_buttons.borrow().iter().find(|(_, button)|
            current.as_ref().is_some_and(|widget| official(button).as_ref() == Some(widget)))
            .map(|(channel, _)| channel.clone());
        let header = |platform: Platform| {
            let mut child = self.list.first_child();
            while let Some(widget) = child {
                child = widget.next_sibling();
                if widget.has_css_class("lives-platform") && widget.has_css_class(platform.class()) { return Some(widget); }
            }
            None
        };
        let focused_header = Platform::ALL.into_iter().find(|platform| current.as_ref().is_some_and(|focus| header(*platform).as_ref() == Some(focus)));
        let adjustment = self.list_scroll.vadjustment();
        let scroll = adjustment.value();
        self.refresh();
        let fallback = |platform: Platform| header(platform)
            .filter(|widget| self.list_scroll.is_visible() && widget.is_visible())
            .unwrap_or_else(|| self.tabs[self.filter.get().map_or(0, |p| p.index() + 1)].clone().upcast());
        let target = if let Some(channel) = focused {
            Some(self.selection_buttons.borrow().iter().find(|(item, _)| *item == channel)
                .map(|(_, button)| button.clone().upcast()).unwrap_or_else(|| fallback(channel.platform)))
        } else if let Some(channel) = focused_official {
            Some(self.selection_buttons.borrow().iter().find(|(item, _)| *item == channel)
                .and_then(|(_, button)| official(button)).unwrap_or_else(|| fallback(channel.platform)))
        } else {
            focused_header.map(fallback)
        };
        if let Some(widget) = target { widget.grab_focus(); }
        adjustment.set_value(scroll);
    }

    pub(crate) fn update_catalog_with_history(
        self: &Rc<Self>, twitch: &[String], kick: &[String], viewers: &BTreeMap<String, u32>,
        complete: bool, stale_twitch: Option<&[String]>, stale_kick: Option<&[String]>,
    ) {
        let parse = |urls: Option<&[String]>| urls.map(|list| list.iter().filter_map(|url| Channel::link(url)).collect::<Vec<_>>());
        let stale = [parse(stale_twitch), parse(stale_kick)];
        self.stale_catalog.replace(stale);
        self.update_catalog_inner(twitch, kick, viewers, complete);
    }

    fn account_index(&self) -> usize {
        usize::from(self.shown_account.get() - 1)
    }

    pub(crate) fn set_auto_scope(&self, account: u8, scope: Option<(&str, &str)>) {
        if self.shown_account.get() != account || self.account.get() != account {
            return;
        }
        let scope = scope.filter(|(character, session)| !character.is_empty() && !session.is_empty());
        if self.auto_scope.borrow().as_ref().map(|(c, s)| (c.as_str(), s.as_str())) != scope {
            self.auto_scope.replace(scope.map(|(c, s)| (c.to_owned(), s.to_owned())));
            let enabled = scope.zip(self.auto_dir.as_deref()).is_some_and(|((character, _), dir)| {
                crate::chrome_restock::live_playback_preference(dir, account, character)
            });
            self.show_auto_preference(enabled);
        }
        self.auto.set_sensitive(self.auto_dir.is_some() && scope.is_some());
    }

    fn show_auto_preference(&self, enabled: bool) {
        self.updating_auto.set(true);
        self.auto.set_active(enabled);
        self.updating_auto.set(false);
        self.auto_state.set_text(if enabled { "Ligado" } else { "Desligado" });
        let label = if enabled {
            "Auto configurado. Reprodução automática indisponível."
        } else {
            "Configurar reprodução automática"
        };
        self.auto.set_tooltip_text(Some(label));
        self.auto.update_property(&[gtk::accessible::Property::Label(label)]);
    }

    fn show_selection(self: &Rc<Self>, _recover: bool) {
        let selection = self.selected.borrow();
        self.video_toggle.set_visible(selection.is_some());
        #[cfg(feature = "lives-media")]
        self.video_resume.set_visible(selection.as_ref().is_some_and(|c| c.platform == Platform::Twitch));
        self.chest.set_visible(selection.as_ref().is_some_and(|c| c.platform == Platform::Twitch));
        if selection.is_none() {
            self.set_video_hidden(false);
        }
        for (channel, button) in self.selection_buttons.borrow().iter() {
            let selected = selection.as_ref() == Some(channel);
            if selected {
                button.add_css_class("selected");
            } else {
                button.remove_css_class("selected");
            }
            #[cfg(feature = "lives-media")]
            button.set_tooltip_text(selected.then_some(if channel.platform == Platform::Twitch {
                "Tentar retomar vídeo do canal"
            } else {
                "Recarregar vídeo do canal"
            }));
            button.update_state(&[gtk::accessible::State::Pressed(if selected {
                gtk::AccessibleTristate::True
            } else {
                gtk::AccessibleTristate::False
            })]);
        }
        #[cfg(feature = "lives-media")]
        {
            let ready = self.update_media(selection.as_ref(), _recover);
            self.sync_video_resume();
            if ready { return; }
        }
        if let Some(channel) = selection.as_ref() {
            self.player.set(
                &format!("{} · {}", channel.name, channel.platform.title()),
                "O vídeo não pôde ser carregado.",
            );
            self.chat.set(
                "Chat indisponível",
                "O chat não pôde ser carregado.",
            );
        } else {
            self.player.set(
                "Nenhuma live selecionada",
                "O vídeo aparece ao selecionar um canal.",
            );
            self.chat
                .set("Chat em espera", "O chat aparece ao selecionar um canal.");
        }
    }

    fn set_video_hidden(self: &Rc<Self>, hidden: bool) {
        #[cfg(feature = "lives-media")]
        let changed = self.video_cover.is_visible() != hidden;
        #[cfg(feature = "lives-media")]
        if hidden && changed {
            self.invalidate_video_visibility();
            self.error.clear_action();
        }
        self.video_cover.set_visible(hidden);
        #[cfg(feature = "lives-media")]
        self.sync_video_resume();
        #[cfg(feature = "lives-media")]
        if changed { self.reset_twitch_observation(); if !hidden { self.resume_automatic_pause(); } }
        if hidden {
            self.video_toggle.add_css_class("video-hidden");
        } else {
            self.video_toggle.remove_css_class("video-hidden");
        }
        if let Some(icon) = self.video_toggle.child() {
            icon.queue_draw();
        }
        #[cfg(feature = "lives-media")]
        if let Some((_, media)) = self.media.borrow().as_ref() {
            media.player.set_can_focus(!hidden);
            media.player.set_can_target(!hidden);
        }
        let title = if hidden { "Mostrar vídeo" } else { "Ocultar vídeo" };
        self.video_toggle.set_tooltip_text(Some(title));
        self.video_toggle.update_property(&[gtk::accessible::Property::Label(title)]);
    }

    #[cfg(feature = "lives-media")]
    fn sync_video_resume(&self) {
        let account = self.account.get();
        let current = self.selected.borrow();
        self.video_resume.set_sensitive(!self.video_cover.is_visible()
            && self.root.is_mapped() && account == self.shown_account.get()
            && current.as_ref().is_some_and(|channel| channel.platform == Platform::Twitch
                && self.loaded_channel.borrow().as_ref() == Some(channel))
            && self.media.borrow().as_ref().is_some_and(|(owner, media)| *owner == account && media.player.parent().is_some()));
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn enable_media(&self, dir: &std::path::Path) {
        self.media_dir.replace(Some(dir.to_path_buf()));
    }

    #[cfg(feature = "lives-media")]
    fn media_session(&self, account: u8) -> Option<webkit6::NetworkSession> {
        let index = usize::from(account.checked_sub(1)?);
        let mut sessions = self.media_sessions.borrow_mut();
        let owner = sessions.get_mut(index)?;
        if let Some(session) = owner {
            return Some(session.clone());
        }
        let dir = self.media_dir.borrow();
        let session = Media::new_session(dir.as_deref()?, account)?;
        *owner = Some(session.clone());
        Some(session)
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn set_login_surface(&self, window: &gtk::Window) {
        self.login_surface.replace(Some(window.clone()));
    }

    #[cfg(feature = "lives-media")]
    fn close_login(&self) {
        let window = self.login_window.borrow_mut().take();
        self.login_owner.set(None);
        if let Some(window) = window {
            self.login_generation.set(self.login_generation.get().wrapping_add(1));
            if self.login_surface.borrow().as_ref() == Some(&window) {
                window.set_visible(false);
                window.set_child(gtk::Widget::NONE);
            } else {
                window.close();
            }
        }
    }

    #[cfg(feature = "lives-media")]
    fn open_login(self: &Rc<Self>, platform: Platform) {
        use webkit6::prelude::*;
        let account = self.account.get();
        let session = self.media.borrow().as_ref().filter(|(owner, _)| *owner == account)
            .and_then(|(_, media)| media.player.network_session())
            .or_else(|| self.media_session(account));
        let Some(session) = session else {
            self.error.show("Não foi possível abrir o login.", "Tente novamente.");
            return;
        };
        self.close_login();
        let view = Media::new_view(&session);
        let title = format!("Entrar na {}", platform.title());
        let surface = self.login_surface.borrow().clone();
        let toast = if surface.is_some() { ErrorToast::new() } else { self.error.clone() };
        #[cfg(feature = "dev-logs")]
        let diagnostic_seen = Rc::new(RefCell::new(std::collections::BTreeSet::new()));
        let window = if let Some(window) = surface.as_ref() {
            let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let header = gtk::HeaderBar::new();
            header.set_show_title_buttons(false);
            header.set_title_widget(Some(&gtk::Label::new(Some(&title))));
            let close = gtk::Button::from_icon_name("window-close-symbolic");
            close.update_property(&[gtk::accessible::Property::Label("Fechar login")]);
            let page = Rc::downgrade(self);
            close.connect_clicked(move |_| {
                if let Some(page) = page.upgrade() {
                    page.close_login();
                }
            });
            header.pack_end(&close);
            panel.append(&header);
            panel.append(&view);
            let content = gtk::Overlay::new();
            content.set_child(Some(&panel));
            content.add_overlay(&toast.root);
            window.set_title(Some(&title));
            window.set_child(Some(&content));
            window.clone()
        } else {
            let window = gtk::Window::builder().title(title)
                .default_width(540).default_height(760).child(&view).build();
            if let Some(parent) = self.root.root().and_then(|root| root.downcast::<gtk::Window>().ok()) {
                window.set_transient_for(Some(&parent));
            }
            window
        };
        view.connect_create({
            let page = Rc::downgrade(self);
            let owned = window.downgrade();
            let toast = toast.clone();
            #[cfg(feature = "dev-logs")]
            let seen = diagnostic_seen.clone();
            move |view, _| {
                if let (Some(page), Some(window)) = (page.upgrade(), owned.upgrade()) {
                    if page.account.get() == account && page.is_current_login_view(&window, view)
                        && (platform != Platform::Kick || page.login_owner.get() == Some((account, platform))) {
                        if platform == Platform::Kick {
                            toast.show("Janela bloqueada.", "Sem nova tentativa.");
                            #[cfg(feature = "dev-logs")]
                            record_login_diagnostic(page.media_dir.borrow().as_deref(), &seen,
                                "lives.login.popup_bloqueado", "WebKit bloqueou uma janela adicional do login.");
                        } else {
                            toast.show("Não foi possível abrir o login.", "Esta janela de autenticação não é compatível.");
                        }
                    }
                }
                None
            }
        });
        view.connect_load_failed({
            let page = Rc::downgrade(self);
            let owned = window.downgrade();
            let toast = toast.clone();
            #[cfg(feature = "dev-logs")]
            let seen = diagnostic_seen.clone();
            move |view, _, _, cause| {
                if !cause.matches(webkit6::NetworkError::Cancelled) {
                    if let (Some(page), Some(window)) = (page.upgrade(), owned.upgrade()) {
                        if page.account.get() == account && page.is_current_login_view(&window, view)
                            && (platform != Platform::Kick || page.login_owner.get() == Some((account, platform))) {
                            if platform == Platform::Kick {
                                toast.show("Página de login", "não carregou.");
                                #[cfg(feature = "dev-logs")]
                                record_login_diagnostic(page.media_dir.borrow().as_deref(), &seen,
                                    "lives.login.carga_nativa_falhou", "WebKit falhou ao carregar o documento principal do login.");
                            } else {
                                toast.show("Não foi possível carregar o login.", "Feche a janela e tente novamente.");
                            }
                        }
                    }
                }
                true
            }
        });
        view.connect_decide_policy({
            let page = Rc::downgrade(self);
            let owned = window.downgrade();
            let toast = toast.clone();
            #[cfg(feature = "dev-logs")]
            let seen = diagnostic_seen.clone();
            move |view, decision, kind| {
                if kind != webkit6::PolicyDecisionType::NavigationAction { return false; }
                if let (Some(page), Some(window)) = (page.upgrade(), owned.upgrade()) {
                    if page.is_current_login_view(&window, view) {
                        page.login_generation.set(page.login_generation.get().wrapping_add(1));
                    }
                }
                let action = decision.downcast_ref::<webkit6::NavigationPolicyDecision>()
                    .and_then(|d| d.navigation_action());
                let uri = action.and_then(|a| a.request()).and_then(|r| r.uri());
                let allowed = uri.as_deref().and_then(|uri| gtk::glib::Uri::parse(uri, gtk::glib::UriFlags::NONE).ok())
                    .is_some_and(|uri| {
                        let host = uri.host().map(|h| h.to_ascii_lowercase());
                        let domain = match platform { Platform::Twitch => "twitch.tv", Platform::Kick => "kick.com" };
                        uri.scheme() == "https" && host.as_deref().is_some_and(|h| h == domain || h.ends_with(&format!(".{domain}")))
                    });
                if !allowed {
                    if let (Some(page), Some(window)) = (page.upgrade(), owned.upgrade()) {
                        if page.account.get() == account && page.is_current_login_view(&window, view)
                            && (platform != Platform::Kick || page.login_owner.get() == Some((account, platform))) {
                            if platform == Platform::Kick {
                                #[cfg(feature = "dev-logs")]
                                record_login_diagnostic(page.media_dir.borrow().as_deref(), &seen,
                                    "lives.login.politica_bloqueada", "O Hub bloqueou uma navegação na janela de login.");
                            } else {
                                toast.show("Não foi possível continuar o login.", "A autenticação solicitou uma página não suportada.");
                            }
                        }
                    }
                    decision.ignore();
                    return true;
                }
                false
            }
        });
        if surface.is_none() { window.connect_close_request({
            let page = Rc::downgrade(self);
            move |window| {
                if let Some(page) = page.upgrade() {
                    if page.login_window.borrow().as_ref() == Some(window) {
                        page.login_window.borrow_mut().take();
                        page.login_owner.set(None);
                    }
                }
                gtk::glib::Propagation::Proceed
            }
        }); }
        self.login_window.replace(Some(window.clone()));
        {
            self.login_owner.set(Some((account, platform)));
            self.login_generation.set(self.login_generation.get().wrapping_add(1));
            let page = Rc::downgrade(self);
            let owner = window.downgrade();
            view.connect_load_changed(move |view, event| {
                if event == webkit6::LoadEvent::Started {
                    if let (Some(page), Some(window)) = (page.upgrade(), owner.upgrade()) {
                        if page.is_current_login_view(&window, view) {
                            page.login_generation.set(page.login_generation.get().wrapping_add(1));
                        }
                    }
                }
            });
        }
        view.load_uri(platform.login_url());
        window.present();
        let page = Rc::downgrade(self);
        let owned = window.downgrade();
        let login_view = view.downgrade();
        let pending = Rc::new(Cell::new(false));
        #[cfg(feature = "dev-logs")]
        let seen = Rc::new(RefCell::new(std::collections::BTreeSet::new()));
        let script = crate::chrome_lives_media::login_identity_script(platform == Platform::Twitch);
        gtk::glib::timeout_add_local(std::time::Duration::from_secs(1), move || {
            let (Some(page), Some(window), Some(view)) = (page.upgrade(), owned.upgrade(), login_view.upgrade()) else {
                return gtk::glib::ControlFlow::Break;
            };
            if !page.is_current_login_view(&window, &view) || page.login_owner.get() != Some((account, platform)) {
                return gtk::glib::ControlFlow::Break;
            }
            if pending.get() || page.account.get() != account || page.shown_account.get() != account
                || !page.root.is_mapped() || !window.is_visible() || !view.is_mapped() || view.is_loading() {
                return gtk::glib::ControlFlow::Continue;
            }
            let Some(uri) = view.uri() else { return gtk::glib::ControlFlow::Continue };
            let expected = match platform { Platform::Twitch => "www.twitch.tv", Platform::Kick => "kick.com" };
            if !gtk::glib::Uri::parse(&uri, gtk::glib::UriFlags::NONE).ok().is_some_and(|u|
                u.scheme() == "https" && u.host().as_deref() == Some(expected) && u.userinfo().is_none() && matches!(u.port(), -1 | 443)) {
                return gtk::glib::ControlFlow::Continue;
            }
            pending.set(true);
            let generation = page.login_generation.get();
            let pending_done = pending.clone();
            let weak_page = Rc::downgrade(&page);
            let weak_window = window.downgrade();
            let weak_view = view.downgrade();
            #[cfg(feature = "dev-logs")]
            let seen = seen.clone();
            view.evaluate_javascript(&script, Some("pokehub-login-identity"), None, gtk::gio::Cancellable::NONE, move |result| {
                pending_done.set(false);
                let (Some(page), Some(window), Some(view), Ok(value)) = (weak_page.upgrade(), weak_window.upgrade(), weak_view.upgrade(), result) else { return };
                if !value.is_string() || view.uri().as_deref() != Some(uri.as_str()) { return }
                let raw = value.to_str();
                #[cfg(feature = "dev-logs")]
                if page.is_current_login_view(&window, &view)
                    && page.login_owner.get() == Some((account, platform))
                    && page.account.get() == account && page.shown_account.get() == account
                    && page.login_generation.get() == generation && !view.is_loading() {
                    record_site_check(page.media_dir.borrow().as_deref(), &seen, "lives.login.sinal", &raw);
                }
                page.confirm_login_identity(account, platform, &window, &view, generation, &raw);
            });
            gtk::glib::ControlFlow::Continue
        });
    }

    #[cfg(feature = "lives-media")]
    fn is_current_login_view(&self, window: &gtk::Window, view: &webkit6::WebView) -> bool {
        self.login_window.borrow().as_ref() == Some(window)
            && view.root().as_ref() == Some(window.upcast_ref())
    }

    #[cfg(feature = "lives-media")]
    fn confirm_login_identity(&self, account: u8, platform: Platform, window: &gtk::Window, view: &webkit6::WebView, generation: u64, name: &str) -> bool {
        let expected = match platform { Platform::Twitch => "www.twitch.tv", Platform::Kick => "kick.com" };
        let valid_uri = view.uri().as_deref().and_then(|u| gtk::glib::Uri::parse(u, gtk::glib::UriFlags::NONE).ok())
            .is_some_and(|uri| uri.scheme() == "https" && uri.host().as_deref() == Some(expected) && uri.userinfo().is_none() && matches!(uri.port(), -1 | 443));
        let valid_name = !name.is_empty() && name.len() <= 25 && name.bytes().all(|b|
            b.is_ascii_alphanumeric() || b == b'_' || (platform == Platform::Kick && b == b'-'));
        if !valid_uri || !valid_name || view.is_loading() || !self.root.is_mapped() || !view.is_mapped() || !window.is_visible()
            || self.account.get() != account || self.shown_account.get() != account
            || self.login_owner.get() != Some((account, platform)) || self.login_generation.get() != generation
            || !self.is_current_login_view(window, view) {
            return false;
        }
        show_login_identity(&self.login_controls[platform.index()], platform, Some(name));
        let selected = self.selected.borrow().clone();
        if let Some(channel) = selected.filter(|channel| channel.platform == platform && self.loaded_channel.borrow().as_ref() == Some(channel)) {
            if let Some((_, media)) = self.media.borrow().as_ref().filter(|(owner, _)| *owner == account) {
                if media.player.is_visible() { media.load_video(platform == Platform::Twitch, &channel.name); }
                if media.chat.is_visible() { media.load_chat(platform == Platform::Twitch, &channel.name); }
            }
        }
        self.close_login();
        true
    }

    #[cfg(feature = "lives-media")]
    fn paint_chat_balance(&self, channel: &Channel, points: Option<u64>) {
        let index = self.selection_buttons.borrow().iter().position(|(row, _)| row == channel);
        let Some(index) = index else { return };
        let mut rows = self.balance_rows.borrow_mut();
        let Some((inline, compact)) = rows.get_mut(index) else { return };
        let text = points.map(grouped_digits).unwrap_or_else(|| "—".to_owned());
        let description = points.map(|p| format!("Saldo: {} pontos", grouped_digits(p)))
            .unwrap_or_else(|| "Saldo indisponível".to_owned());
        inline.set_text(&text);
        if let Some(coin) = inline.prev_sibling() { coin.set_visible(inline.is_visible() && points.is_some()); }
        inline.set_tooltip_text(Some(&description));
        inline.update_property(&[gtk::accessible::Property::Label(&description)]);
        let Some(parent) = compact.parent().and_then(|p| p.downcast::<gtk::Box>().ok()) else { return };
        let replacement = balance_strip(points);
        replacement.set_visible(compact.is_visible());
        parent.insert_child_after(&replacement, compact.prev_sibling().as_ref());
        parent.remove(compact);
        *compact = replacement;
    }

    #[cfg(feature = "lives-media")]
    fn clear_chat_balance(&self) {
        let previous = self.chat_balance.borrow_mut().take();
        if let Some((_, channel, _)) = previous { self.paint_chat_balance(&channel, None); }
    }

    #[cfg(feature = "lives-media")]
    fn invalidate_chat_balance(&self) {
        self.chat_balance_revision.set(self.chat_balance_revision.get().wrapping_add(1));
        self.clear_chat_balance();
    }

    #[cfg(feature = "lives-media")]
    fn apply_chat_balance(&self, account: u8, channel: &Channel, view: &webkit6::WebView, revision: u64, uri: &str, points: Option<u64>) {
        if !is_selected_chat_uri(uri, channel) || self.chat_balance_revision.get() != revision
            || self.account.get() != account || self.shown_account.get() != account
            || self.selected.borrow().as_ref() != Some(channel) || self.loaded_channel.borrow().as_ref() != Some(channel)
            || !self.root.is_mapped() || !view.is_mapped() || view.is_loading() || view.uri().as_deref() != Some(uri)
            || !self.media.borrow().as_ref().is_some_and(|(owner, media)| *owner == account && media.chat == *view) { return }
        let next = points.map(|points| (account, channel.clone(), points));
        if *self.chat_balance.borrow() == next { return }
        self.clear_chat_balance();
        if let Some((_, _, points)) = next.as_ref() { self.paint_chat_balance(channel, Some(*points)); }
        self.chat_balance.replace(next);
    }

    #[cfg(feature = "lives-media")]
    fn observe_chat_balance(self: &Rc<Self>, chat: &webkit6::WebView, account: u8) {
        use webkit6::prelude::*;
        let check_owner = move |page: &LivesPage, view: &webkit6::WebView| {
            page.account.get() == account && page.shown_account.get() == account
                && view.parent().is_some()
        };
        chat.connect_load_changed({
            let page = Rc::downgrade(self);
            move |view, event| {
                if event == webkit6::LoadEvent::Started {
                    if let Some(page) = page.upgrade().filter(|page| check_owner(page, view)) {
                        page.invalidate_chat_balance();
                    }
                }
            }
        });
        chat.connect_decide_policy({
            let page = Rc::downgrade(self);
            move |view, _, kind| {
                if kind == webkit6::PolicyDecisionType::NavigationAction {
                    if let Some(page) = page.upgrade().filter(|page| check_owner(page, view)) {
                        page.invalidate_chat_balance();
                    }
                }
                false
            }
        });
        let page = Rc::downgrade(self);
        let view = chat.downgrade();
        let pending = Rc::new(Cell::new(false));
        #[cfg(feature = "dev-logs")]
        let seen = Rc::new(RefCell::new(std::collections::BTreeSet::new()));
        gtk::glib::timeout_add_local(std::time::Duration::from_secs(1), move || {
            let (Some(page), Some(view)) = (page.upgrade(), view.upgrade()) else { return gtk::glib::ControlFlow::Break };
            if view.parent().is_none() { return gtk::glib::ControlFlow::Break }
            let Some(channel) = page.selected.borrow().clone() else { return gtk::glib::ControlFlow::Continue };
            let current = check_owner(&page, &view)
                && page.loaded_channel.borrow().as_ref() == Some(&channel) && page.root.is_mapped() && view.is_mapped() && !view.is_loading()
                && page.media.borrow().as_ref().is_some_and(|(owner, media)| *owner == account && media.chat == view);
            if !current || pending.get() { return gtk::glib::ControlFlow::Continue }
            let Some(uri) = view.uri() else { page.clear_chat_balance(); return gtk::glib::ControlFlow::Continue };
            if !is_selected_chat_uri(&uri, &channel) {
                #[cfg(feature = "dev-logs")]
                record_site_check(page.media_dir.borrow().as_deref(), &seen, "lives.saldo.sinal", "#scope");
                page.clear_chat_balance();
                return gtk::glib::ControlFlow::Continue;
            }
            pending.set(true);
            let revision = page.chat_balance_revision.get();
            let weak_page = Rc::downgrade(&page);
            let weak_view = view.downgrade();
            let channel = channel.clone();
            let pending_done = pending.clone();
            #[cfg(feature = "dev-logs")]
            let seen = seen.clone();
            let script = match channel.platform { Platform::Twitch => TWITCH_CHAT_BALANCE, Platform::Kick => KICK_CHAT_BALANCE };
            view.evaluate_javascript(script, Some("pokehub-chat-balance"), None, gtk::gio::Cancellable::NONE, move |result| {
                pending_done.set(false);
                let (Some(page), Some(view)) = (weak_page.upgrade(), weak_view.upgrade()) else { return };
                let raw = result.ok().filter(|value| value.is_string()).map(|value| value.to_str());
                let points = raw.as_deref().and_then(parse_chat_balance);
                #[cfg(feature = "dev-logs")]
                if page.chat_balance_revision.get() == revision && !view.is_loading()
                    && page.account.get() == account && page.shown_account.get() == account
                    && page.selected.borrow().as_ref() == Some(&channel) && view.uri().as_deref() == Some(uri.as_str()) {
                    let code = match raw.as_deref() {
                        Some(raw) if raw.starts_with('#') => raw,
                        Some(_) if points.is_some() => "#detected",
                        Some(_) => "#invalid_number",
                        None => "#read_failed",
                    };
                    record_site_check(page.media_dir.borrow().as_deref(), &seen, "lives.saldo.sinal", code);
                }
                #[cfg(test)]
                if page.chat_balance_test_hold.replace(false) {
                    page.chat_balance_test_value.set(points);
                    let page_weak = Rc::downgrade(&page);
                    page.chat_balance_test_delivery.replace(Some(Box::new(move || {
                        if let Some(page) = page_weak.upgrade() { page.apply_chat_balance(account, &channel, &view, revision, &uri, points); }
                    })));
                    return;
                }
                page.apply_chat_balance(account, &channel, &view, revision, &uri, points);
            });
            gtk::glib::ControlFlow::Continue
        });
    }

    #[cfg(feature = "lives-media")]
    fn observe_media_errors(
        self: &Rc<Self>,
        view: &webkit6::WebView,
        account: u8,
        code: &'static str,
        message: &'static str,
    ) {
        let diagnostic_dir = self.media_dir.borrow().clone();
        let clear_balance_on_error = {
            let page = Rc::downgrade(self);
            move |view: &webkit6::WebView| {
                if code == "chat" && let Some(page) = page.upgrade()
                    && page.account.get() == account && page.shown_account.get() == account
                    && page.media.try_borrow().is_ok_and(|slot| {
                        slot.as_ref().is_some_and(|(owner, media)| *owner == account && media.chat == *view)
                    })
                {
                    page.invalidate_chat_balance();
                }
            }
        };
        let pending_uri = Rc::new(RefCell::new(None::<String>));
        view.connect_load_changed({
            let pending_uri = pending_uri.clone();
            move |view, event| match event {
                webkit6::LoadEvent::Started | webkit6::LoadEvent::Redirected => {
                    pending_uri.replace(view.uri().map(|uri| uri.to_string()));
                }
                webkit6::LoadEvent::Finished => { pending_uri.borrow_mut().take(); }
                _ => {}
            }
        });
        view.connect_load_failed({
            let toast = self.error.clone();
            let pending_uri = pending_uri.clone();
            let page = Rc::downgrade(self);
            let clear_balance_on_error = clear_balance_on_error.clone();
            move |view, _, uri, error| {
                if error.matches(webkit6::NetworkError::Cancelled) {
                    return true;
                }
                let pending = pending_uri.borrow();
                let current = pending.as_deref().map_or_else(|| view.uri().as_deref() == Some(uri), |pending| pending == uri);
                if view.parent().is_some() && current && uri != "about:blank" {
                    let was_mapped = view.is_mapped();
                    view.set_visible(false);
                    if was_mapped {
                        let offered = code == "video" && page.upgrade().is_some_and(|page| {
                            page.offer_video_retry(view, account, message)
                        });
                        if !offered {
                            toast.show(message, "Selecione o canal para tentar de novo.");
                        }
                    }
                    clear_balance_on_error(view);
                }
                true
            }
        });
        view.connect_web_process_terminated({
            let toast = self.error.clone();
            let dir = diagnostic_dir.clone();
            let page = Rc::downgrade(self);
            move |view, reason| {
                if view.parent().is_none() || view.uri().is_none_or(|uri| uri == "about:blank") {
                    return;
                }
                if let Some(dir) = dir.as_deref() {
                    let detail = match reason {
                        webkit6::WebProcessTerminationReason::Crashed => "Processo WebKit encerrou inesperadamente.",
                        webkit6::WebProcessTerminationReason::ExceededMemoryLimit => "Processo WebKit excedeu o limite de memória.",
                        webkit6::WebProcessTerminationReason::TerminatedByApi => "Processo WebKit encerrado pela API.",
                        _ => "Processo WebKit encerrado por motivo desconhecido.",
                    };
                    crate::chrome_activity::emit(dir, Some(account), "erro",
                        &format!("lives.{code}.processo_encerrado"), detail);
                }
                let was_mapped = view.is_mapped();
                view.set_visible(false);
                clear_balance_on_error(view);
                if !was_mapped {
                    return;
                }
                if code == "video" && reason == webkit6::WebProcessTerminationReason::Crashed
                    && page.upgrade().is_some_and(|page| !page.video_crash_retried.get())
                {
                    let Some(revision) = page.upgrade().map(|page| page.video_recovery_revision.get()) else { return };
                    let page = page.clone();
                    let failed = view.downgrade();
                    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(350), move || {
                        let (Some(page), Some(failed)) = (page.upgrade(), failed.upgrade()) else {
                            return;
                        };
                        if !page.root.is_mapped() || page.video_crash_retried.get()
                            || page.video_recovery_revision.get() != revision
                            || !page.media.borrow().as_ref().is_some_and(|(owner, media)| {
                                *owner == account && media.player == failed && !failed.is_visible()
                            })
                        {
                            return;
                        }
                        let selected = page.selected.borrow().clone();
                        if let Some(channel) = selected {
                            page.video_crash_retried.set(true);
                            page.retry_video(&channel);
                        }
                    });
                    return;
                }
                let offered = code == "video"
                    && matches!(reason, webkit6::WebProcessTerminationReason::Crashed | webkit6::WebProcessTerminationReason::ExceededMemoryLimit)
                    && page.upgrade().is_some_and(|page| page.offer_video_retry(view, account, message));
                if !offered {
                    toast.show(message, "Selecione o canal para tentar de novo.");
                }
            }
        });
    }

    #[cfg(feature = "lives-media")]
    fn offer_video_retry(self: &Rc<Self>, view: &webkit6::WebView, account: u8, message: &str) -> bool {
        let Some(uri) = view.uri().map(|uri| uri.to_string()).filter(|uri| uri != "about:blank") else {
            return false;
        };
        let Some(channel) = self.selected.borrow().clone()
            .filter(|channel| self.loaded_channel.borrow().as_ref() == Some(channel)) else {
            return false;
        };
        let current_view = self.media.try_borrow().is_ok_and(|slot| slot.as_ref().is_some_and(|(owner, media)| {
            *owner == account && media.player == *view
        }));
        if self.account.get() != account || self.shown_account.get() != account
            || !self.root.is_mapped() || self.video_cover.is_visible()
            || view.parent().is_none() || view.is_visible() || !current_view
        {
            return false;
        }
        let revision = self.video_recovery_revision.get();
        self.error.show_action(message, "Tentar novamente o vídeo", {
            let page = Rc::downgrade(self);
            let failed = view.downgrade();
            move || {
                let (Some(page), Some(view)) = (page.upgrade(), failed.upgrade()) else { return };
                let current_view = page.media.try_borrow().is_ok_and(|slot| slot.as_ref().is_some_and(|(owner, media)| {
                    *owner == account && media.player == view
                }));
                let valid = page.account.get() == account && page.shown_account.get() == account
                    && page.root.is_mapped() && !page.video_cover.is_visible()
                    && page.video_recovery_revision.get() == revision
                    && page.selected.borrow().as_ref() == Some(&channel)
                    && page.loaded_channel.borrow().as_ref() == Some(&channel)
                    && view.parent().is_some() && !view.is_visible() && !view.is_loading()
                    && view.uri().as_deref() == Some(uri.as_str()) && current_view;
                if valid {
                    page.retry_video(&channel);
                }
            }
        });
        true
    }

    #[cfg(feature = "lives-media")]
    fn attach_video(self: &Rc<Self>, player: &webkit6::WebView, account: u8) {
        self.player.root.add_overlay(player);
        if self.video_cover.parent().is_some() {
            self.player.root.remove_overlay(&self.video_cover);
        }
        self.player.root.add_overlay(&self.video_cover);
        player.set_can_focus(!self.video_cover.is_visible());
        player.set_can_target(!self.video_cover.is_visible());
        player.connect_map({
            let page = Rc::downgrade(self);
            move |_| if let Some(page) = page.upgrade() { page.resume_automatic_pause(); }
        });
        player.connect_load_changed({
            let page = Rc::downgrade(self);
            move |view, event| {
                if event == webkit6::LoadEvent::Started && view.parent().is_some() {
                    if let Some(page) = page.upgrade() {
                        page.invalidate_video_recovery();
                        page.error.clear_action();
                    }
                }
            }
        });
        let manager = player.user_content_manager();
        let monitor = TwitchMonitor::new();
        #[cfg(feature = "dev-logs")]
        if let Some(dir) = self.media_dir.borrow().as_deref() {
            if manager.is_none() { crate::chrome_activity::emit(dir, None, "info", "lives.video.monitor", "manager_unavailable"); }
            if monitor.is_none() { crate::chrome_activity::emit(dir, None, "info", "lives.video.monitor", "seed_unavailable"); }
        }
        if let (Some(manager), Some(monitor)) = (manager, monitor) {
            let page = Rc::downgrade(self);
            let view = player.downgrade();
            let state = monitor.clone();
            if manager.register_script_message_handler("pokehubStall", Some("pokehub-lives-v1")) {
                manager.connect_script_message_received(Some("pokehubStall"), move |_, value| {
                    let (Some(page), Some(view)) = (page.upgrade(), view.upgrade()) else { return };
                    let channel = page.selected.borrow().clone();
                    let valid = page.account.get() == account && page.shown_account.get() == account
                        && page.root.is_mapped() && view.is_mapped() && view.is_visible() && !view.is_loading()
                        && !page.video_cover.is_visible()
                        && view.uri().as_deref() == Some(crate::chrome_lives_media::EMBED_ORIGIN)
                        && channel.as_ref().is_some_and(|c| c.platform == Platform::Twitch)
                        && page.loaded_channel.borrow().as_ref() == channel.as_ref()
                        && page.media.borrow().as_ref().is_some_and(|(owner, m)| *owner == account && m.player == view);
                    let message = value.to_str().to_string();
                    #[cfg(feature = "dev-logs")]
                    {
                        let owned = page.account.get() == account && page.shown_account.get() == account
                            && page.media.borrow().as_ref().is_some_and(|(owner, m)| *owner == account && m.player == view);
                        if owned {
                            if message.split(':').nth(1) == Some("summary") && !valid { return; }
                            if let Some(code) = state.borrow_mut().diagnostic(&message) {
                                if let Some(dir) = page.media_dir.borrow().as_deref() {
                                    crate::chrome_activity::emit(dir, None, "info", "lives.video.monitor", &code.to_string());
                                }
                                return;
                            }
                            if !valid { page.trace_twitch(&state, "scope_inactive"); }
                        }
                    }
                    if !valid || !state.borrow_mut().begin_stall(&message) { return }
                    let Some(channel) = channel else { return };
                    let revision = page.video_recovery_revision.get();
                    let weak_page = Rc::downgrade(&page);
                    let weak_view = view.downgrade();
                    let check_state = state.clone();
                    view.call_async_javascript_function(
                        "return window.twitchRecoveryEligible?.() === true;",
                        None, None, None, gtk::gio::Cancellable::NONE,
                        move |result| {
                            let (Some(page), Some(view)) = (weak_page.upgrade(), weak_view.upgrade()) else { return };
                            let current = page.account.get() == account && page.shown_account.get() == account
                                && page.video_recovery_revision.get() == revision
                                && page.selected.borrow().as_ref() == Some(&channel)
                                && page.loaded_channel.borrow().as_ref() == Some(&channel)
                                && page.root.is_mapped() && view.is_mapped() && view.is_visible() && !view.is_loading()
                                && !page.video_cover.is_visible()
                                && view.uri().as_deref() == Some(crate::chrome_lives_media::EMBED_ORIGIN)
                                && page.media.borrow().as_ref().is_some_and(|(owner, m)| *owner == account && m.player == view);
                            let technically_eligible = current && result.is_ok_and(|v| v.is_boolean() && v.to_boolean());
                            #[cfg(feature = "dev-logs")]
                            if current {
                                let code = if technically_eligible { "program_phase_unknown" } else { "ineligible" };
                                page.trace_twitch(&check_state, code);
                            }
                            // The SDK cannot verify the ad phase of this player.
                            if !check_state.borrow_mut().finish_stall(&message, false) { return }
                            if current && !technically_eligible { page.reset_twitch_observation(); }
                        },
                    );
                });
                let state = monitor.clone();
                #[cfg(feature = "dev-logs")]
                let page = Rc::downgrade(self);
                player.connect_decide_policy(move |view, _, kind| {
                    if kind == webkit6::PolicyDecisionType::NavigationAction {
                        #[cfg(feature = "dev-logs")]
                        state.borrow_mut().set_install_reason(crate::chrome_lives_media::InstallReason::Navigation);
                        let installed = state.borrow_mut().install(view, true);
                        #[cfg(feature = "dev-logs")]
                        if !installed { if let Some(page) = page.upgrade() { page.trace_twitch(&state, "install_failed"); } }
                        #[cfg(not(feature = "dev-logs"))]
                        let _ = installed;
                    }
                    false
                });
                #[cfg(feature = "dev-logs")]
                monitor.borrow_mut().set_install_reason(crate::chrome_lives_media::InstallReason::Initial);
                let installed = monitor.borrow_mut().install(player, false);
                #[cfg(feature = "dev-logs")]
                self.trace_twitch(&monitor, if installed { "installed" } else { "install_failed" });
                #[cfg(not(feature = "dev-logs"))]
                let _ = installed;
                let state = monitor.clone();
                player.connect_visible_notify(move |view| {
                    #[cfg(feature = "dev-logs")]
                    state.borrow_mut().set_install_reason(crate::chrome_lives_media::InstallReason::Visibility);
                    state.borrow_mut().install(view, false);
                });
                self.twitch_monitor.replace(Some((player.clone(), monitor)));
            } else {
                #[cfg(feature = "dev-logs")]
                if let Some(dir) = self.media_dir.borrow().as_deref() {
                    crate::chrome_activity::emit(dir, None, "info", "lives.video.monitor", "handler_unavailable");
                }
            }
        }
        self.observe_media_errors(player, account, "video", "Não foi possível carregar o vídeo.");
    }

    #[cfg(feature = "lives-media")]
    fn retry_video(self: &Rc<Self>, channel: &Channel) {
        if !self.root.is_mapped() || self.loaded_channel.borrow().as_ref() != Some(channel) {
            return;
        }
        let mut slot = self.media.borrow_mut();
        let Some((account, media)) = slot.as_mut().filter(|(owner, _)| {
            *owner == self.shown_account.get() && *owner == self.account.get()
        }) else {
            return;
        };
        let Some(session) = media.player.network_session() else {
            return;
        };
        self.player.root.remove_overlay(&media.player);
        media.player.stop_loading();
        media.player.load_uri("about:blank");
        media.player = Media::new_view(&session);
        self.attach_video(&media.player, *account);
        media.load_video(channel.platform == Platform::Twitch, &channel.name);
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    fn trace_twitch(&self, state: &Rc<RefCell<TwitchMonitor>>, code: &str) {
        if let Some(dir) = self.media_dir.borrow().as_deref() {
            if let Some(code) = state.borrow_mut().report(code) {
                crate::chrome_activity::emit(dir, None, "info", "lives.video.monitor", code);
            }
        }
    }

    #[cfg(feature = "lives-media")]
    fn reset_twitch_observation(&self) {
        if let Some((view, monitor)) = self.twitch_monitor.borrow().as_ref() {
            #[cfg(feature = "dev-logs")]
            monitor.borrow_mut().set_install_reason(crate::chrome_lives_media::InstallReason::Reset);
            monitor.borrow_mut().install(view, false);
        }
    }

    #[cfg(feature = "lives-media")]
    fn invalidate_video_visibility(&self) {
        self.video_recovery_revision.set(self.video_recovery_revision.get().wrapping_add(1));
        self.manual_video_revision.set(None);
        if let Some(pending) = self.pending_automatic_pause.borrow_mut().as_mut() { pending.checking = false; }
    }

    #[cfg(feature = "lives-media")]
    fn invalidate_video_recovery(&self) {
        self.invalidate_video_visibility();
        self.pending_automatic_pause.borrow_mut().take();
    }

    #[cfg(feature = "lives-media")]
    fn resume_automatic_pause(self: &Rc<Self>) {
        use webkit6::prelude::*;
        let Some(pending) = self.pending_automatic_pause.borrow().clone() else { return };
        if pending.checking || !self.root.is_mapped() || self.video_cover.is_visible() || !pending.view.is_mapped() || !pending.view.is_visible() { return; }
        let valid = self.account.get() == pending.account && self.shown_account.get() == pending.account
            && self.selected.borrow().as_ref() == Some(&pending.channel)
            && self.loaded_channel.borrow().as_ref() == Some(&pending.channel)
            && self.media.borrow().as_ref().is_some_and(|(owner, m)| *owner == pending.account && m.player == pending.view)
            && !pending.view.is_loading() && pending.view.uri().as_deref() == Some(crate::chrome_lives_media::EMBED_ORIGIN)
            && pending.monitor.borrow().navigation_generation() == pending.navigation
            && std::time::Instant::now() < pending.deadline;
        if !valid { self.pending_automatic_pause.borrow_mut().take(); return; }
        if let Some(p) = self.pending_automatic_pause.borrow_mut().as_mut() { p.checking = true; }
        let revision = self.video_recovery_revision.get();
        let weak = Rc::downgrade(self);
        pending.view.clone().call_async_javascript_function(
            "return await (window.pendingTwitchAutomaticPause?.() ?? null);", None, None, None,
            gtk::gio::Cancellable::NONE, move |result| {
                let Some(page) = weak.upgrade() else { return };
                if page.video_recovery_revision.get() != revision { return; }
                let same = page.pending_automatic_pause.borrow().as_ref().is_some_and(|p| p.id == pending.id)
                    && page.account.get() == pending.account && page.shown_account.get() == pending.account
                    && page.selected.borrow().as_ref() == Some(&pending.channel)
                    && page.loaded_channel.borrow().as_ref() == Some(&pending.channel)
                    && page.root.is_mapped() && pending.view.is_mapped() && pending.view.is_visible() && !page.video_cover.is_visible()
                    && !pending.view.is_loading() && pending.view.uri().as_deref() == Some(crate::chrome_lives_media::EMBED_ORIGIN)
                    && pending.monitor.borrow().navigation_generation() == pending.navigation
                    && page.media.borrow().as_ref().is_some_and(|(owner, m)| *owner == pending.account && m.player == pending.view)
                    && std::time::Instant::now() < pending.deadline;
                if !same { page.pending_automatic_pause.borrow_mut().take(); return; }
                page.pending_automatic_pause.borrow_mut().take();
                let Some(id) = result.ok().map(|v| v.to_str()).filter(|id| gtk::glib::uuid_string_is_valid(id)) else { return };
                let args = gtk::glib::VariantDict::new(None);
                args.insert("request", id.as_str());
                let weak = Rc::downgrade(&page);
                pending.view.clone().call_async_javascript_function(
                    "return await (window.playTwitchAfterRecoveryPause?.(request, true) ?? 'interrupted');",
                    Some(&args.end()), None, None, gtk::gio::Cancellable::NONE, move |result| {
                        let Some(page) = weak.upgrade() else { return };
                        if page.video_recovery_revision.get() != revision || page.account.get() != pending.account
                            || page.selected.borrow().as_ref() != Some(&pending.channel) { return; }
                        if !result.is_ok_and(|value| matches!(value.to_str().as_str(), "requested" | "interrupted")) {
                            if let Some(dir) = page.media_dir.borrow().as_deref() {
                                crate::chrome_activity::emit(dir, Some(pending.account), "erro", "lives.video.retomada", "Reprodução sem confirmação.");
                            }
                            page.error.show("Não foi possível retomar o vídeo.", "Use o controle de reprodução da Twitch.");
                        }
                    });
            },
        );
    }

    #[cfg(feature = "lives-media")]
    fn resume_video(self: &Rc<Self>, channel: &Channel, auto_attempt: Option<(Rc<RefCell<TwitchMonitor>>, String)>) {
        use webkit6::prelude::*;

        let automatic = auto_attempt.is_some();
        if !automatic && self.manual_video_revision.get() == Some(self.video_recovery_revision.get()) { return; }
        if channel.platform != Platform::Twitch {
            if !automatic { self.invalidate_video_recovery(); self.reset_twitch_observation(); }
            self.retry_video(channel);
            return;
        }
        let account = self.account.get();
        let player = self.media.borrow().as_ref()
            .filter(|(owner, _)| *owner == account && self.shown_account.get() == account)
            .map(|(_, media)| media.player.clone());
        let Some(player) = player else { return };
        if !player.is_visible() {
            if !automatic { self.retry_video(channel); }
            return;
        }
        let origin = crate::chrome_lives_media::EMBED_ORIGIN;
        if !player.is_mapped() || player.is_loading() || self.video_cover.is_visible()
            || player.uri().as_deref() != Some(origin)
        {
            return;
        }
        let page = Rc::downgrade(self);
        let view = player.downgrade();
        let channel = channel.clone();
        let revision = self.video_recovery_revision.get();
        if !automatic { self.manual_video_revision.set(Some(revision)); }
        let active_revision = Rc::new(Cell::new(revision));
        if let Some((monitor, _)) = auto_attempt.as_ref() {
            let id = self.automatic_pause_serial.get().wrapping_add(1);
            self.automatic_pause_serial.set(id);
            self.pending_automatic_pause.replace(Some(PendingAutomaticPause {
                account, channel: channel.clone(), view: player.clone(), monitor: monitor.clone(),
                navigation: monitor.borrow().navigation_generation(), id,
                deadline: std::time::Instant::now() + std::time::Duration::from_secs(34), checking: false,
            }));
            let weak = Rc::downgrade(self);
            gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(34), move || {
                if let Some(page) = weak.upgrade() {
                    if page.pending_automatic_pause.borrow().as_ref().is_some_and(|p| p.id == id) {
                        page.pending_automatic_pause.borrow_mut().take();
                    }
                }
            });
        }
        let callback_channel = channel.clone();
        let auto_scope = auto_attempt.clone();
        let scope_revision = active_revision.clone();
        let current = move || {
            let (page, view) = (page.upgrade()?, view.upgrade()?);
            (page.account.get() == account && page.shown_account.get() == account
                && page.selected.borrow().as_ref() == Some(&callback_channel)
                && page.video_recovery_revision.get() == scope_revision.get()
                && auto_scope.as_ref().is_none_or(|(state, message)| state.borrow().is_current_attempt(message))
                && view.is_mapped() && !page.video_cover.is_visible() && !view.is_loading()
                && view.uri().as_deref() == Some(origin)
                && page.media.borrow().as_ref().is_some_and(|(_, media)| media.player == view))
                .then_some((page, view))
        };
        #[cfg(feature = "dev-logs")]
        if let Some((state, _)) = auto_attempt.as_ref() { self.trace_twitch(state, "pause_sent"); }
        let manual_page = Rc::downgrade(self);
        player.call_async_javascript_function(
            if automatic { "return await (window.pauseTwitchForRecovery?.(true) ?? 'unavailable');" }
            else { "return await (window.pauseTwitchForRecovery?.() ?? 'unavailable');" },
            None, None, None, gtk::gio::Cancellable::NONE,
            move |result| {
                let finish_revision = active_revision.clone();
                let finish_manual = move || {
                    if !automatic {
                        if let Some(page) = manual_page.upgrade() {
                            if page.manual_video_revision.get() == Some(finish_revision.get()) { page.manual_video_revision.set(None); }
                        }
                    }
                };
                let Some((page, view)) = current() else { finish_manual(); return };
                if automatic { page.pending_automatic_pause.borrow_mut().take(); }
                let status = result.ok().map(|value| value.to_str());
                #[cfg(feature = "dev-logs")]
                if let Some((state, _)) = auto_attempt.as_ref() {
                    let code = match status.as_deref() {
                        Some(id) if gtk::glib::uuid_string_is_valid(id) => "pause_confirmed",
                        Some("unavailable") => "pause_unavailable",
                        _ => "pause_rejected",
                    };
                    page.trace_twitch(state, code);
                }
                let report = |detail: &'static str| {
                    if let Some(dir) = page.media_dir.borrow().as_deref() {
                        crate::chrome_activity::emit(dir, Some(account), "erro",
                            "lives.video.retomada", detail);
                    }
                    page.error.show("Não foi possível retomar o vídeo.",
                        "Use o controle de reprodução da Twitch.");
                };
                match status.as_deref() {
                    Some("busy" | "waiting") => {
                        if let Some((state, message)) = auto_attempt.as_ref() {
                            state.borrow_mut().release_attempt(message);
                            page.reset_twitch_observation();
                        }
                        finish_manual();
                    },
                    Some("interrupted") => { if let Some((state, message)) = auto_attempt.as_ref() { state.borrow_mut().mark_attempt(message); } finish_manual(); },
                    Some("unavailable") => {
                        if let Some((state, message)) = auto_attempt.as_ref() { state.borrow_mut().release_attempt(message); }
                        else { report("Player indisponível para retomada."); }
                        finish_manual();
                    },
                    Some(id) if gtk::glib::uuid_string_is_valid(id) => {
                        if let Some((state, message)) = auto_attempt.as_ref() { state.borrow_mut().mark_attempt(message); }
                        else {
                            page.invalidate_video_recovery();
                            page.reset_twitch_observation();
                            active_revision.set(page.video_recovery_revision.get());
                            page.manual_video_revision.set(Some(active_revision.get()));
                        }
                        let args = gtk::glib::VariantDict::new(None);
                        args.insert("request", id);
                        #[cfg(feature = "dev-logs")]
                        if let Some((state, _)) = auto_attempt.as_ref() { page.trace_twitch(state, "play_sent"); }
                        view.call_async_javascript_function(
                            if automatic { "return await (window.playTwitchAfterRecoveryPause?.(request, true) ?? 'interrupted');" }
                            else { "return await (window.playTwitchAfterRecoveryPause?.(request) ?? 'interrupted');" },
                            Some(&args.end()), None, None, gtk::gio::Cancellable::NONE,
                            move |result| {
                                finish_manual();
                                if let Some((page, _)) = current() {
                                    #[cfg(feature = "dev-logs")]
                                    if let Some((state, _)) = auto_attempt.as_ref() {
                                        let ok = result.as_ref().is_ok_and(|value| value.to_str().as_str() == "requested");
                                        page.trace_twitch(state, if ok { "play_event" } else { "play_rejected" });
                                    }
                                    if !result.is_ok_and(|value| matches!(
                                        value.to_str().as_str(), "requested" | "interrupted"
                                    )) {
                                        if let Some(dir) = page.media_dir.borrow().as_deref() {
                                            crate::chrome_activity::emit(dir, Some(account), "erro",
                                                "lives.video.retomada", "Reprodução sem confirmação.");
                                        }
                                        page.error.show("Não foi possível retomar o vídeo.",
                                            "Use o controle de reprodução da Twitch.");
                                    }
                                }
                            },
                        );
                    }
                    _ => {
                        if let Some((state, message)) = auto_attempt.as_ref() { state.borrow_mut().mark_attempt(message); }
                        report("Pausa sem confirmação.");
                        finish_manual();
                    },
                }
            },
        );
    }

    #[cfg(feature = "lives-media")]
    fn update_media(self: &Rc<Self>, selected: Option<&Channel>, recover: bool) -> bool {
        let mut surface = self.media.borrow_mut();
        let account = self.shown_account.get();
        if surface.as_ref().is_some_and(|(owner, _)| *owner != account) {
            if let Some((_, media)) = surface.take() {
                self.player.root.remove_overlay(&media.player);
                self.chat.root.remove_overlay(&media.chat);
                media.clear();
            }
            self.loaded_channel.borrow_mut().take();
        }
        let same_account = self.shown_account.get() == self.account.get();
        if !same_account || selected.is_none() { self.invalidate_chat_balance(); }
        let Some(channel) = selected.filter(|_| same_account) else {
            if let Some((_, media)) = surface.as_ref() {
                media.player.set_visible(false);
                media.chat.set_visible(false);
                if self.loaded_channel.borrow_mut().take().is_some() {
                    media.clear_main();
                }
            }
            self.composer.set_visible(true);
            return false;
        };
        if !self.root.is_mapped() {
            return self.loaded_channel.borrow().as_ref() == Some(channel);
        }
        let changed = self.loaded_channel.borrow().as_ref() != Some(channel);
        let replacing = changed && self.loaded_channel.borrow().is_some();
        if surface.is_none() || replacing {
            let session = surface.as_ref().and_then(|(_, media)| media.player.network_session())
                .or_else(|| self.media_session(account));
            let Some(session) = session else { return false };
            let media = Media::with_session(&session);
            if let Some((_, previous)) = surface.take() {
                self.player.root.remove_overlay(&previous.player);
                self.chat.root.remove_overlay(&previous.chat);
                previous.clear();
            }
            self.attach_video(&media.player, account);
            self.chat.root.add_overlay(&media.chat);
            self.observe_media_errors(&media.chat, account, "chat", "Não foi possível carregar o chat.");
            self.observe_chat_balance(&media.chat, account);
            *surface = Some((account, media));
        }
        let Some((_, media)) = surface.as_ref() else { return false };
        let twitch = channel.platform == Platform::Twitch;
        if changed || (recover && !media.player.is_visible()) {
            media.player.set_visible(true);
            media.load_video(twitch, &channel.name);
            #[cfg(test)]
            self.fixture_media_loads.set((self.fixture_media_loads.get().0 + 1, self.fixture_media_loads.get().1));
        }
        if changed || (recover && !media.chat.is_visible()) {
            media.chat.set_visible(true);
            media.load_chat(twitch, &channel.name);
            #[cfg(test)]
            self.fixture_media_loads.set((self.fixture_media_loads.get().0, self.fixture_media_loads.get().1 + 1));
        }
        if changed {
            self.video_crash_retried.set(false);
            self.loaded_channel.replace(Some(channel.clone()));
        }
        self.composer.set_visible(false);
        true
    }

    fn refresh_empty(&self) -> bool {
        let filter = self.filter.get();
        let catalog = self.display_catalog.borrow();
        let manuals = self.manual.borrow();
        let has_channels = catalog
            .iter()
            .chain(&manuals[self.account_index()])
            .any(|c| filter.is_none_or(|platform| c.platform == platform));
        let empty = self.complete.get() && !has_channels;
        self.empty.root.set_visible(empty);
        self.list_scroll.set_visible(!empty);
        empty
    }

    fn update_tabs(&self) {
        let catalog = self.display_catalog.borrow();
        let filter = self.filter.get();
        for ((tab, badge), scope) in
            self.tabs
                .iter()
                .zip(&self.counts)
                .zip([None, Some(Platform::Twitch), Some(Platform::Kick)])
        {
            let count = catalog.iter().filter(|c| scope.is_none_or(|p| c.platform == p)).count();
            badge.set_label(&count.to_string());
            badge.set_visible(self.complete.get() || count > 0);
            let name = scope.map_or("Todas", Platform::title);
            let description = if badge.is_visible() {
                format!("{name} · {count} canais ao vivo")
            } else {
                name.to_owned()
            };
            tab.update_property(&[gtk::accessible::Property::Label(&description)]);
            if scope == filter {
                tab.add_css_class("selected");
            } else {
                tab.remove_css_class("selected");
            }
            tab.update_state(&[gtk::accessible::State::Pressed(if scope == filter {
                gtk::AccessibleTristate::True
            } else {
                gtk::AccessibleTristate::False
            })]);
        }

    }

    fn refresh(self: &Rc<Self>) {
        #[cfg(test)]
        self.fixture_list_builds.set(self.fixture_list_builds.get() + 1);
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        self.selection_buttons.borrow_mut().clear();
        self.balance_rows.borrow_mut().clear();
        self.audience_rows.borrow_mut().clear();
        let catalog = self.display_catalog.borrow();
        let all_manual = self.manual.borrow();
        let manual = &all_manual[self.account_index()];
        let filter = self.filter.get();
        self.update_tabs();

        if self.refresh_empty() {
            self.show_selection(false);
            return;
        }

        for p in Platform::ALL {
            if filter.is_some_and(|scope| scope != p) {
                continue;
            }
            if filter.is_none() {
                let open = self.expanded[p.index()].get();
                let header = gtk::Button::new();
                let caption = gtk::Box::new(gtk::Orientation::Horizontal, 4);
                caption.append(&p.icon());
                let brand = label(p.title(), "lives-platform-name");
                brand.set_hexpand(true);
                caption.append(&brand);
                caption.append(&gtk::Image::from_icon_name(if open {
                    "pan-up-symbolic"
                } else {
                    "pan-down-symbolic"
                }));
                header.set_child(Some(&caption));
                header.update_property(&[gtk::accessible::Property::Label(p.title())]);
                header.update_state(&[gtk::accessible::State::Expanded(Some(open))]);
                header.add_css_class("lives-platform");
                header.add_css_class(p.class());
                header.set_cursor_from_name(Some("pointer"));
                let weak = Rc::downgrade(self);
                header.connect_clicked(move |button| {
                    if let Some(page) = weak.upgrade().filter(|page| button.is_ancestor(&page.list)) {
                        page.expanded[p.index()].set(!page.expanded[p.index()].get());
                        page.refresh();
                    }
                });
                self.list.append(&header);
                if !open {
                    continue;
                }
            }
            for (channel, live) in catalog
                .iter()
                .map(|c| (c, true))
                .chain(
                    manual
                        .iter()
                        .filter(|c| !catalog.contains(c))
                        .map(|c| (c, false)),
                )
                .filter(|(c, _)| c.platform == p)
            {
                self.append_channel(channel, live);
            }
        }
        self.show_selection(false);
    }

    fn append_channel(self: &Rc<Self>, channel: &Channel, live: bool) {
        let item_root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        item_root.add_css_class("lives-channel-item");
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        row.add_css_class("lives-channel-row");
        let select = gtk::Button::new();
        select.set_hexpand(true);
        select.add_css_class("lives-channel");
        select.set_cursor_from_name(Some("pointer"));
        let title = gtk::Box::new(gtk::Orientation::Horizontal, if live { 2 } else { 6 });
        let indicator = gtk::CenterBox::new();
        indicator.set_valign(gtk::Align::Center);
        indicator.add_css_class(if live { "lives-signal" } else { "lives-signal-manual" });
        let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        dot.set_halign(gtk::Align::Center);
        dot.set_valign(gtk::Align::Center);
        dot.add_css_class("lives-signal-dot");
        indicator.set_center_widget(Some(&dot));
        title.append(&indicator);
        let name = label(&channel.name, "lives-name");
        name.set_hexpand(true);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.append(&name);
        if !live {
            title.append(&label("Manual", "lives-caption"));
        }
        select.set_child(Some(&title));
        let item = channel.clone();
        let weak = Rc::downgrade(self);
        select.connect_clicked(move |button| {
            if let Some(page) = weak.upgrade().filter(|page| {
                page.shown_account.get() == page.account.get() && button.is_ancestor(&page.list)
            }) {
                page.forget_saved_selection(page.shown_account.get());
                if page.selected.borrow().as_ref() == Some(&item) {
                    #[cfg(feature = "lives-media")]
                    {
                        page.video_crash_retried.set(false);
                        page.resume_video(&item, None);
                    }
                } else {
                    #[cfg(feature = "lives-media")]
                    page.invalidate_chat_balance();
                    page.set_video_hidden(false);
                    page.selected.replace(Some(item.clone()));
                }
                page.show_selection(true);
            }
        });
        self.selection_buttons
            .borrow_mut()
            .push((channel.clone(), select.clone()));
        row.append(&select);
        #[cfg(feature = "lives-media")]
        let points = self.chat_balance.borrow().as_ref().filter(|(account, selected, _)|
            *account == self.account.get() && *account == self.shown_account.get()
                && selected == channel && self.selected.borrow().as_ref() == Some(selected)).map(|(_, _, points)| *points);
        #[cfg(not(feature = "lives-media"))]
        let points: Option<u64> = None;
        let inline_balance = label(&points.map(grouped_digits).unwrap_or_else(|| "—".to_owned()), "lives-balance-inline");
        let inline_group = gtk::CenterBox::new();
        inline_group.set_width_request(74);
        inline_group.set_valign(gtk::Align::Center);
        let reading = gtk::Box::new(gtk::Orientation::Horizontal, 3);
        let coin = balance_coin();
        coin.set_visible(self.balance_inline.get() && points.is_some());
        reading.append(&coin);
        reading.append(&inline_balance);
        inline_group.set_center_widget(Some(&reading));
        let description = points.map(|p| format!("Saldo: {} pontos", grouped_digits(p)))
            .unwrap_or_else(|| "Saldo indisponível".to_owned());
        inline_balance.set_tooltip_text(Some(&description));
        inline_balance.update_property(&[gtk::accessible::Property::Label(&description)]);
        row.append(&inline_group);

        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        actions.set_hexpand(false);
        actions.set_halign(gtk::Align::Fill);
        let open = gtk::Button::new();
        open.set_valign(gtk::Align::Center);
        let arrow = gtk::DrawingArea::new();
        arrow.set_content_width(13);
        arrow.set_content_height(13);
        arrow.set_halign(gtk::Align::Center);
        arrow.set_valign(gtk::Align::Center);
        arrow.set_draw_func(|widget, cr, _, _| {
            let color = widget.color();
            cr.set_source_rgb(
                color.red().into(),
                color.green().into(),
                color.blue().into(),
            );
            cr.set_line_width(1.3);
            cr.move_to(6.0, 3.0);
            cr.line_to(2.0, 3.0);
            cr.line_to(2.0, 11.0);
            cr.line_to(10.0, 11.0);
            cr.line_to(10.0, 7.0);
            cr.move_to(6.5, 1.5);
            cr.line_to(11.5, 1.5);
            cr.line_to(11.5, 6.5);
            cr.move_to(11.5, 1.5);
            cr.line_to(6.0, 7.0);
            let _ = cr.stroke();
        });
        open.set_child(Some(&arrow));
        open.add_css_class("lives-official");
        open.set_cursor_from_name(Some("pointer"));
        open.set_tooltip_text(Some("Abrir no canal oficial"));
        let accessible = format!("Abrir {} no canal oficial", channel.name);
        open.update_property(&[gtk::accessible::Property::Label(&accessible)]);
        let weak = Rc::downgrade(self);
        let url = channel.url();
        open.connect_clicked(move |button| {
            if let Some(page) = weak.upgrade().filter(|page| {
                page.shown_account.get() == page.account.get() && button.is_ancestor(&page.list)
            }) {
                (page.open_official)(page.account.get(), url.clone(), &page.error);
            }
        });
        let viewers = live.then(|| self.viewers.borrow().get(&channel.url()).copied()).flatten();
        if live {
            let metric = gtk::Box::new(gtk::Orientation::Horizontal, 3);
            metric.add_css_class("lives-audience");
            metric.set_hexpand(true);
            metric.set_halign(gtk::Align::End);
            let eye = gtk::DrawingArea::new();
            eye.set_content_width(14);
            eye.set_content_height(14);
            eye.set_valign(gtk::Align::Center);
            eye.set_draw_func(|widget, cr, _, _| {
                let color = widget.color();
                cr.set_source_rgb(color.red().into(), color.green().into(), color.blue().into());
                cr.set_line_width(1.2);
                cr.move_to(1.0, 7.0);
                cr.curve_to(4.0, 2.0, 10.0, 2.0, 13.0, 7.0);
                cr.curve_to(10.0, 12.0, 4.0, 12.0, 1.0, 7.0);
                cr.close_path();
                cr.new_sub_path();
                cr.arc(7.0, 7.0, 1.9, 0.0, std::f64::consts::TAU);
                let _ = cr.stroke();
            });
            metric.append(&eye);
            let value = label(&viewers.map(|v| grouped_digits(u64::from(v))).unwrap_or_default(), "lives-viewers");
            metric.append(&value);
            metric.set_tooltip_text(Some("Espectadores"));
            metric.set_visible(viewers.is_some());
            actions.append(&metric);
            self.audience_rows.borrow_mut().push((channel.clone(), metric, value, open.clone()));
        }
        open.set_halign(gtk::Align::End);
        open.set_hexpand(viewers.is_none());
        actions.append(&open);
        self.channel_actions_width.add_widget(&actions);
        row.append(&actions);
        item_root.append(&row);
        let compact_balance = balance_strip(points);
        item_root.append(&compact_balance);
        let wide = self.balance_inline.get();
        inline_balance.set_visible(wide);
        inline_group.set_visible(wide);
        compact_balance.set_visible(!wide);
        self.balance_rows.borrow_mut().push((inline_balance, compact_balance));
        self.list.append(&item_root);
    }

    fn add(self: &Rc<Self>) {
        if self.shown_account.get() != self.account.get() {
            return;
        }
        let account = self.account_index();
        let result = manual_batch(
            &self.input.text(),
            self.filter.get(),
            &self.display_catalog.borrow(),
            &self.manual.borrow()[account],
        );
        match result {
            Ok(batch) => {
                for channel in &batch {
                    self.expanded[channel.platform.index()].set(true);
                }
                if self
                    .filter
                    .get()
                    .is_some_and(|p| batch.iter().any(|c| c.platform != p))
                {
                    self.filter.set(None);
                }
                self.manual.borrow_mut()[account].extend(batch);
                self.input.set_text("");
                self.error.inform("Canais adicionados.");
                self.refresh();
            }
            Err(error) => {
                self.error.show("Não foi possível adicionar os canais.", error);
            }
        }
    }
}

pub(crate) fn build(
    account: Rc<Cell<u8>>,
    open_official: Rc<OpenOfficial>,
    automation_dir: Option<&Path>,
) -> Rc<LivesPage> {
    let root = gtk::Overlay::new();
    root.add_css_class("lives-page");
    crate::chrome_summary::fonts::install(&root);
    let scroll = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::External)
        .build();
    root.set_child(Some(&scroll));
    let error = ErrorToast::new();
    root.add_overlay(&error.root);
    let hide_error = error.clone();
    root.connect_unmap(move |_| hide_error.hide());
    let content = gtk::Box::new(gtk::Orientation::Vertical, 11);
    content.add_css_class("lives-content");
    content.set_valign(gtk::Align::Start);
    scroll.set_child(Some(&content));

    let header = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let intro = gtk::Box::new(gtk::Orientation::Vertical, 1);
    let title = heading("Lives e bônus");
    title.add_css_class("lives-title");
    intro.append(&title);
    let subtitle = note("");
    subtitle.set_markup(
        "Vincule a conta e confira os canais parceiros em <b>Jogo → BÔNUS DE LIVE</b>.",
    );
    intro.append(&subtitle);
    intro.set_hexpand(true);
    intro.set_valign(gtk::Align::Center);
    header.append(&intro);
    let auto = gtk::ToggleButton::new();
    let auto_labels = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    auto_labels.set_halign(gtk::Align::Center);
    let rail = gtk::DrawingArea::new();
    rail.set_content_width(22);
    rail.set_content_height(12);
    rail.set_valign(gtk::Align::Center);
    let auto_weak = auto.downgrade();
    rail.set_draw_func(move |_, cr, _, _| {
        let active = auto_weak.upgrade().is_some_and(|toggle| toggle.is_active());
        cr.set_source_rgb(0.10, 0.12, 0.13);
        cr.rectangle(0.0, 0.0, 22.0, 12.0);
        let _ = cr.fill();
        cr.set_source_rgb(0.44, 0.47, 0.49);
        cr.rectangle(0.5, 0.5, 21.0, 11.0);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
        if active {
            cr.set_source_rgb(0.79, 1.0, 0.28);
        } else {
            cr.set_source_rgb(0.74, 0.76, 0.78);
        }
        cr.rectangle(if active { 12.0 } else { 3.0 }, 3.0, 7.0, 6.0);
        let _ = cr.fill();
    });
    auto_labels.append(&rail);
    auto_labels.append(&label("Auto", "lives-auto-label"));
    let auto_state = label("Desligado", "lives-auto-state");
    auto_labels.append(&auto_state);
    auto.set_child(Some(&auto_labels));
    auto.update_property(&[gtk::accessible::Property::Label("Auto de reprodução")]);
    auto.add_css_class("lives-auto");
    auto.set_width_request(132);
    auto.set_valign(gtk::Align::Center);
    auto.set_halign(gtk::Align::End);
    auto.set_sensitive(false);
    let actions_frame = gtk::Overlay::new();
    actions_frame.set_valign(gtk::Align::Center);
    actions_frame.set_halign(gtk::Align::End);
    let corners = gtk::DrawingArea::new();
    corners.set_draw_func(|_, cr, width, height| {
        let (w, h) = (f64::from(width) - 0.5, f64::from(height) - 0.5);
        cr.set_source_rgb(0.706, 0.769, 0.671);
        cr.set_line_width(1.0);
        for (x, y, dx, dy) in [(0.5, 0.5, 1.0, 1.0), (w, 0.5, -1.0, 1.0),
            (0.5, h, 1.0, -1.0), (w, h, -1.0, -1.0)] {
            cr.move_to(x, y + 11.0 * dy); cr.line_to(x, y); cr.line_to(x + 11.0 * dx, y);
        }
        let _ = cr.stroke();
    });
    corners.set_can_target(false);
    let title_actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    title_actions.add_css_class("lives-title-actions");
    let login_group = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    login_group.set_halign(gtk::Align::End);
    title_actions.append(&login_group);
    let login_controls = Platform::ALL.map(|platform| {
        let button = gtk::Button::new();
        button.add_css_class("lives-login");
        button.set_cursor_from_name(Some("pointer"));
        let contents = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        let icon = platform.icon();
        icon.set_pixel_size(14);
        contents.append(&icon);
        let text = label(&format!("Logar na {}", platform.title()), "lives-login-name");
        text.set_ellipsize(gtk::pango::EllipsizeMode::End);
        text.set_max_width_chars(18);
        contents.append(&text);
        let check = label("✓", "lives-login-check");
        check.set_margin_start(3);
        check.set_visible(false);
        contents.append(&check);
        button.set_child(Some(&contents));
        show_login_identity(&button, platform, None);
        login_group.append(&button);
        button
    });
    title_actions.append(&auto);
    actions_frame.set_child(Some(&title_actions));
    actions_frame.add_overlay(&corners);
    header.append(&actions_frame);
    content.append(&header);

    let panels = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    panels.add_css_class("lives-panels");
    panels.set_vexpand_set(true);
    let (directory, _) = panel("// CANAIS AO VIVO", false, true);
    directory.set_hexpand_set(true);
    let directory_body = gtk::Box::new(gtk::Orientation::Vertical, 5);
    directory_body.add_css_class("lives-directory");
    directory_body.set_vexpand(true);
    let filters = gtk::Box::new(gtk::Orientation::Horizontal, 3);
    filters.set_homogeneous(true);
    let counts = std::array::from_fn(|_| label("", "lives-count"));
    let tabs = std::array::from_fn(|i| {
        let tab = gtk::Button::new();
        let items = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        items.set_halign(gtk::Align::Center);
        let title = ["Todas", "Twitch", "Kick"][i];
        items.append(&label(title, "lives-filter-name"));
        counts[i].set_halign(gtk::Align::Center);
        counts[i].set_valign(gtk::Align::Center);
        counts[i].set_xalign(0.5);
        items.append(&counts[i]);
        tab.set_child(Some(&items));
        tab.add_css_class("lives-filter");
        tab.set_cursor_from_name(Some("pointer"));
        filters.append(&tab);
        tab
    });
    directory_body.append(&filters);
    let list_scroll = gtk::ScrolledWindow::builder()
        .propagate_natural_width(false)
        .vexpand(true)
        .min_content_height(75)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::External)
        .build();
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    list_scroll.set_child(Some(&list));
    directory_body.append(&list_scroll);
    let empty = EmptySlot::new(
        EmptyPanel::Channels,
        "Nenhum canal ao vivo",
        "Adicione um canal ou aguarde a atualização.",
    );
    directory_body.append(&empty.root);

    let form = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let input = gtk::Entry::new();
    input.add_css_class("lives-entry");
    input.set_hexpand(true);
    input.set_width_chars(5);
    input.set_max_length(220);
    input.set_placeholder_text(Some("Adicionar canal"));
    input.update_property(&[gtk::accessible::Property::Label("Adicionar canal")]);
    form.append(&input);
    let add = gtk::Button::with_label("+");
    add.add_css_class("lives-add");
    add.set_tooltip_text(Some("Adicionar canal"));
    add.update_property(&[gtk::accessible::Property::Label("Adicionar canal à lista")]);
    form.append(&add);
    directory_body.append(&form);
    let hint = note("Até 2 por plataforma, separados por vírgula.");
    hint.set_max_width_chars(34);
    hint.add_css_class("lives-caption");
    directory_body.append(&hint);
    directory.append(&directory_body);

    let (player_panel, player_header) = panel("// AO VIVO", true, true);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    actions.set_halign(gtk::Align::End);
    actions.set_valign(gtk::Align::Center);
    actions.set_margin_end(12);
    #[cfg(feature = "lives-media")]
    let video_resume = {
        let button = gtk::Button::from_icon_name("view-refresh-symbolic");
        button.add_css_class("lives-video-action");
        button.set_cursor_from_name(Some("pointer"));
        button.set_tooltip_text(Some("Tentar retomar vídeo"));
        button.update_property(&[gtk::accessible::Property::Label("Tentar retomar vídeo")]);
        button.set_visible(false);
        actions.append(&button);
        button
    };
    let video_toggle = gtk::Button::new();
    let chest = gtk::Button::new();
    chest.add_css_class("lives-chest");
    chest.set_tooltip_text(Some("Conferir baú na Twitch"));
    chest.update_property(&[gtk::accessible::Property::Label("Conferir baú na Twitch")]);
    for (control, is_chest) in [(&video_toggle, false), (&chest, true)] {
        control.add_css_class("lives-video-action");
        control.set_cursor_from_name(Some("pointer"));
        control.set_child(Some(&video_action_glyph(is_chest, control)));
        control.set_visible(false);
        actions.append(control);
    }
    player_header.add_overlay(&actions);
    let player = EmptySlot::new(
        EmptyPanel::Video,
        "Nenhuma live selecionada",
        "O vídeo aparece ao selecionar um canal.",
    );
    let video_cover = gtk::Box::new(gtk::Orientation::Vertical, 0);
    video_cover.add_css_class("lives-video-cover");
    let status = label("Vídeo oculto", "lives-empty-title");
    status.set_halign(gtk::Align::Center);
    status.set_valign(gtk::Align::Center);
    status.set_vexpand(true);
    video_cover.append(&status);
    video_cover.set_visible(false);
    player.root.add_overlay(&video_cover);
    let media = gtk::AspectFrame::builder()
        .ratio(16.0 / 9.0)
        .obey_child(false)
        .child(&player.root)
        .vexpand(true)
        .build();
    media.add_css_class("lives-media");
    player_panel.append(&media);
    player_panel.set_hexpand(true);
    let (chat_panel, _) = panel("// CHAT", true, false);
    chat_panel.set_hexpand_set(true);
    let chat_body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    chat_body.add_css_class("lives-chat");
    chat_body.set_vexpand(true);
    let chat = EmptySlot::new(
        EmptyPanel::Chat,
        "Chat em espera",
        "O chat aparece ao selecionar um canal.",
    );
    chat_body.append(&chat.root);
    let composer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    composer.add_css_class("lives-composer");
    let message = gtk::Entry::new();
    message.add_css_class("lives-entry");
    message.set_placeholder_text(Some("Mensagem"));
    message.set_width_chars(5);
    message.set_hexpand(true);
    message.set_sensitive(false);
    composer.append(&message);
    let send = gtk::Button::new();
    let arrow = gtk::DrawingArea::new();
    arrow.set_content_width(16);
    arrow.set_content_height(16);
    arrow.set_valign(gtk::Align::Center);
    arrow.set_halign(gtk::Align::Center);
    arrow.set_draw_func(|_, cr, _, _| {
        cr.set_source_rgb(0.79, 1.0, 0.28);
        cr.set_line_width(1.1);
        cr.move_to(1.0, 6.0);
        cr.line_to(14.0, 1.0);
        cr.line_to(10.0, 14.0);
        cr.line_to(8.0, 8.0);
        cr.close_path();
        cr.move_to(8.0, 8.0);
        cr.line_to(14.0, 1.0);
        let _ = cr.stroke();
    });
    send.set_child(Some(&arrow));
    send.add_css_class("lives-add");
    send.update_property(&[gtk::accessible::Property::Label("Enviar mensagem")]);
    send.set_sensitive(false);
    composer.append(&send);
    chat_body.append(&composer);
    chat_panel.append(&chat_body);
    panels.append(&directory);
    panels.append(&player_panel);
    panels.append(&chat_panel);
    content.append(&panels);
    let (bonuses, modules) = bonuses();
    let checklist = checklist();
    content.append(&bonuses);
    content.append(&checklist);

    let last_width = Cell::new(0);
    let directory_layout = directory.downgrade();
    let content = content.downgrade();
    scroll.add_tick_callback(move |scroll, _| {
        let width = scroll.width();
        if width <= 0 || last_width.replace(width) == width {
            return gtk::glib::ControlFlow::Continue;
        }
        let narrow = width < 760;
        let direction = if narrow {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        };
        header.set_orientation(if width <= 910 {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        });
        title_actions.set_orientation(if width <= 400 {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        });
        panels.set_orientation(direction);
        panels.set_spacing(if narrow { 10 } else { 0 });
        let padding = crate::chrome_pages::content_inset(width)
            .max(if narrow { 0 } else { width / 20 });
        if let Some(content) = content.upgrade() {
            content.set_margin_start(padding);
            content.set_margin_end(padding);
        }
        let inside = width - 2 * padding;
        let side = if narrow {
            0
        } else {
            (inside * 24 / 100).max(164)
        };
        let gap = if narrow {
            0
        } else {
            (f64::from(width) * 0.0145).round().clamp(10.0, 22.0) as i32
        };
        let player_width = inside - 2 * (side + gap);
        let player_height = player_width * 9 / 16 + 46;
        directory.set_width_request(side);
        chat_panel.set_width_request(side);
        directory.set_margin_end(gap);
        chat_panel.set_margin_start(gap);
        player_panel.set_height_request(player_height);
        directory.set_height_request(if narrow { 278 } else { player_height });
        chat_panel.set_height_request(if narrow { 278 } else { player_height });
        modules.set_orientation(direction);
        checklist.set_orientation(direction);
        for widget in [checklist.upcast_ref::<gtk::Widget>(), panels.upcast_ref()] {
            if width < 1181 {
                widget.remove_css_class("wide");
            } else {
                widget.add_css_class("wide");
            }
        }
        gtk::glib::ControlFlow::Continue
    });

    let page = Rc::new(LivesPage {
        root,
        error,
        list,
        tabs,
        counts,
        empty,
        list_scroll,
        player,
        chat,
        video_toggle,
        #[cfg(feature = "lives-media")]
        video_resume,
        login_controls,
        balance_rows: RefCell::new(Vec::new()),
        #[cfg(feature = "lives-media")]
        chat_balance: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        chat_balance_revision: Cell::new(0),
        #[cfg(all(test, feature = "lives-media"))]
        chat_balance_test_hold: Cell::new(false),
        #[cfg(all(test, feature = "lives-media"))]
        chat_balance_test_value: Cell::new(None),
        #[cfg(all(test, feature = "lives-media"))]
        chat_balance_test_delivery: RefCell::new(None),
        balance_inline: Cell::new(false),
        channel_actions_width: gtk::SizeGroup::new(gtk::SizeGroupMode::None),
        video_cover,
        chest,
        auto,
        auto_state,
        auto_dir: automation_dir.map(Path::to_path_buf),
        auto_scope: RefCell::new(None),
        updating_auto: Cell::new(false),
        #[cfg(feature = "lives-media")]
        media: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        media_sessions: RefCell::new(Default::default()),
        #[cfg(feature = "lives-media")]
        login_window: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        login_surface: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        login_owner: Cell::new(None),
        #[cfg(feature = "lives-media")]
        login_generation: Cell::new(0),
        #[cfg(feature = "lives-media")]
        loaded_channel: RefCell::new(None),
        #[cfg(all(test, feature = "lives-media"))]
        fixture_media_loads: Cell::new((0, 0)),
        #[cfg(feature = "lives-media")]
        video_crash_retried: Cell::new(false),
        #[cfg(feature = "lives-media")]
        video_recovery_revision: Cell::new(0),
        #[cfg(feature = "lives-media")]
        manual_video_revision: Cell::new(None),
        #[cfg(feature = "lives-media")]
        pending_automatic_pause: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        automatic_pause_serial: Cell::new(0),
        #[cfg(feature = "lives-media")]
        twitch_monitor: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        media_dir: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        composer,
        input,
        shown_account: Cell::new(account.get()),
        account,
        open_official,
        catalog: RefCell::new(Vec::new()),
        display_catalog: RefCell::new(Vec::new()),
        stale_catalog: RefCell::new([None, None]),
        viewers: RefCell::new(BTreeMap::new()),
        manual: RefCell::new(std::array::from_fn(|_| Vec::new())),
        selected: RefCell::new(None),
        saved_selection: RefCell::new(std::array::from_fn(|_| None)),
        filter: Cell::new(None),
        expanded: [Cell::new(true), Cell::new(false)],
        complete: Cell::new(false),
        selection_buttons: RefCell::new(Vec::new()),
        #[cfg(test)]
        fixture_list_builds: Cell::new(0),
        audience_rows: RefCell::new(Vec::new()),
    });
    page.set_video_hidden(false);
    page.show_auto_preference(false);
    {
        let weak = Rc::downgrade(&page);
        page.root.add_tick_callback(move |_, _| {
            if let Some((page, directory)) = weak.upgrade().zip(directory_layout.upgrade()) {
                let wide = page.root.width() >= 1180 && directory.width() >= 300;
                if page.balance_inline.replace(wide) != wide {
                    page.channel_actions_width.set_mode(if wide {
                        gtk::SizeGroupMode::Horizontal
                    } else {
                        gtk::SizeGroupMode::None
                    });
                    for (inline, compact) in page.balance_rows.borrow().iter() {
                        inline.set_visible(wide);
                        if let Some(group) = inline.parent().and_then(|reading| reading.parent()) { group.set_visible(wide); }
                        if let Some(coin) = inline.prev_sibling() { coin.set_visible(wide && inline.text() != "—"); }
                        compact.set_visible(!wide);
                    }
                }
            }
            gtk::glib::ControlFlow::Continue
        });
    }
    #[cfg(feature = "lives-media")]
    page.root.connect_unmap({
        let weak = Rc::downgrade(&page);
        move |_| {
            if let Some(page) = weak.upgrade() {
                page.close_login();
                page.invalidate_chat_balance();
                page.invalidate_video_visibility();
                page.reset_twitch_observation();
            }
        }
    });
    #[cfg(feature = "lives-media")]
    page.root.connect_map({
        let weak = Rc::downgrade(&page);
        move |_| if let Some(page) = weak.upgrade() { page.reset_twitch_observation(); page.resume_automatic_pause(); }
    });
    for (platform, button) in Platform::ALL.into_iter().zip(&page.login_controls) {
        let weak = Rc::downgrade(&page);
        button.connect_clicked(move |_| {
            if let Some(page) = weak.upgrade().filter(|page| {
                page.root.is_mapped() && page.shown_account.get() == page.account.get()
            }) {
                #[cfg(feature = "lives-media")]
                page.open_login(platform);
                #[cfg(not(feature = "lives-media"))]
                (page.open_official)(page.account.get(), platform.login_url().to_owned(), &page.error);
            }
        });
    }
    #[cfg(feature = "lives-media")]
    {
        let weak = Rc::downgrade(&page);
        page.video_resume.connect_clicked(move |button| {
            let Some(page) = weak.upgrade().filter(|page| page.root.is_mapped() && button.is_mapped()
                && page.account.get() == page.shown_account.get() && !page.video_cover.is_visible()) else { return };
            let channel = page.selected.borrow().clone();
            if let Some(channel) = channel.filter(|channel| channel.platform == Platform::Twitch
                && page.loaded_channel.borrow().as_ref() == Some(channel)) {
                page.resume_video(&channel, None);
            }
        });
    }
    let weak = Rc::downgrade(&page);
    page.video_toggle.connect_clicked(move |_| {
        if let Some(page) = weak.upgrade().filter(|p| p.shown_account.get() == p.account.get()) {
            if page.selected.borrow().is_some() {
                page.set_video_hidden(!page.video_cover.is_visible());
            }
        }
    });
    let weak = Rc::downgrade(&page);
    page.chest.connect_clicked(move |_| {
        if let Some(page) = weak.upgrade().filter(|p| p.shown_account.get() == p.account.get()) {
            if page.selected.borrow().as_ref().is_some_and(|channel| channel.platform == Platform::Twitch) {
                page.error.show("Baú indisponível no Hub.", "Confira o baú na página do canal.");
            }
        }
    });
    let weak = Rc::downgrade(&page);
    page.auto.connect_toggled(move |toggle| {
        rail.queue_draw();
        let Some(page) = weak.upgrade().filter(|p| !p.updating_auto.get()) else {
            return;
        };
        let account = page.shown_account.get();
        let scope = page.auto_scope.borrow();
        let Some(((character, session), dir)) = scope.as_ref().zip(page.auto_dir.as_deref()) else {
            page.show_auto_preference(false);
            return;
        };
        if account != page.account.get() {
            page.show_auto_preference(false);
            return;
        }
        let enabled = toggle.is_active();
        if crate::chrome_restock::save_live_playback_preference(
            dir, account, character, session, enabled,
        ).is_ok() {
            page.show_auto_preference(enabled);
        } else {
            let previous = crate::chrome_restock::live_playback_preference(dir, account, character);
            page.show_auto_preference(previous);
            page.error.show("Não foi possível salvar o Auto.", "Confira a conta selecionada e tente de novo.");
        }
    });
    #[cfg(feature = "lives-media")]
    {
        let weak = Rc::downgrade(&page);
        page.root.add_tick_callback(move |_, _| {
            if let Some(page) = weak.upgrade() {
                if page.shown_account.get() != page.account.get() {
                    page.update_media(None, false);
                }
            }
            gtk::glib::ControlFlow::Continue
        });
        let weak = Rc::downgrade(&page);
        page.root.connect_map(move |_| {
            if let Some(page) = weak.upgrade() {
                page.show_selection(true);
            }
        });
    }
    for (tab, filter) in page
        .tabs
        .iter()
        .zip([None, Some(Platform::Twitch), Some(Platform::Kick)])
    {
        let weak = Rc::downgrade(&page);
        tab.connect_clicked(move |_| {
            if let Some(page) = weak.upgrade() {
                page.filter.set(filter);
                page.refresh();
            }
        });
    }
    let weak = Rc::downgrade(&page);
    add.connect_clicked(move |_| {
        if let Some(page) = weak.upgrade() {
            page.add();
        }
    });
    let weak = Rc::downgrade(&page);
    page.input.connect_activate(move |_| {
        if let Some(page) = weak.upgrade() {
            page.add();
        }
    });
    page.refresh();
    page
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    #[ignore = "private GTK, no media, real Summary button and synthetic data"]
    fn fixture_summary_account_button_preserves_lives_selection() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        let kick = ["https://kick.com/beta".to_string()];
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.set_catalog(&twitch, &kick, true);
        page.tabs[2].emit_clicked();
        let stale_row=page.selection_buttons.borrow().iter().find(|(channel, _)| channel.name == "beta").unwrap().1.clone();
        stale_row.emit_clicked();
        let observed = Rc::new(Cell::new(false));
        let callback = { let page=page.clone(); let observed=observed.clone(); Rc::new(move |account| {observed.set(page.select_account(account));}) };
        let dir=std::env::temp_dir().join(format!("fixture-summary-account-{}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let summary=crate::chrome_summary::build(&dir,page.account.clone(),callback,Rc::new(|| {}));
        fn collect(widget:&gtk::Widget, found:&mut Vec<gtk::Button>) {
            if widget.has_css_class("resumo-account") { found.push(widget.clone().downcast::<gtk::Button>().unwrap()); }
            let mut child=widget.first_child();
            while let Some(w)=child {child=w.next_sibling();collect(&w,found);}
        }
        let mut cards=Vec::new(); collect(summary.upcast_ref(),&mut cards); assert_eq!(cards.len(),4);
        cards[1].emit_clicked();
        eprintln!("SUMMARY_REAL_CLICK current={} shown={} callback_changed={} saved={:?}",page.account.get(),page.shown_account.get(),observed.get(),page.saved_selection.borrow()[0]);
        assert!(observed.get(),"account transition must run from Summary");
        assert_eq!(page.account.get(),2); assert_eq!(page.shown_account.get(),2);
        assert!(page.selected.borrow().is_none(), "leaving A clears the shown selection");
        assert!(page.auto_scope.borrow().is_none(), "leaving A clears its active scope");
        stale_row.emit_clicked(); assert!(page.selected.borrow().is_none(), "old row cannot select in B");
        assert_eq!(page.saved_selection.borrow()[0].as_ref().map(|c|c.name.as_str()),Some("beta"));
        assert!(cards[1].has_css_class("selected"), "Summary refresh must select B immediately");
        cards[1].emit_clicked();
        assert!(!observed.get(), "same B must not reset again");
        assert_eq!(page.saved_selection.borrow()[0].as_ref().map(|c|c.name.as_str()),Some("beta"));
        cards[0].emit_clicked();
        assert!(observed.get()); assert_eq!(page.shown_account.get(),1);
        assert!(cards[0].has_css_class("selected"), "Summary refresh must select A immediately");
        page.set_auto_scope(1,Some(("fixture-a","session-a")));
        page.set_catalog(&twitch,&kick,true);
        assert_eq!(page.selected.borrow().as_ref().map(|c|c.name.as_str()),Some("beta"));
        cards[0].emit_clicked();
        assert!(!observed.get(), "same A must not reset again");
        assert_eq!(page.selected.borrow().as_ref().map(|c|c.name.as_str()),Some("beta"));
        #[cfg(feature = "lives-media")]
        assert!(page.media.borrow().is_none(), "unmapped synthetic fixture creates no media views");
        eprintln!("SUMMARY_REAL_RETURN selected=beta repeated_same=no_reset refresh=correct media=not_tested");
    }

    #[test]
    #[ignore = "private GTK, no media, synthetic catalog and identity"]
    fn fixture_return_partial_platform_selection_no_media() {
        gtk::init().unwrap();
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        let kick = ["https://kick.com/beta".to_string()];
        let make = || {
            let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
            page.set_auto_scope(1, Some(("fixture-a", "session-a")));
            page.set_catalog(&twitch, &kick, true);
            page.tabs[2].emit_clicked();
            page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "beta").unwrap().1.emit_clicked();
            assert_eq!(page.selected.borrow().as_ref().map(|c| c.name.as_str()), Some("beta"));
            assert!(page.select_account(2));
            assert!(page.selected.borrow().is_none());
            assert_eq!(page.saved_selection.borrow()[0].as_ref().map(|c|c.name.as_str()), Some("beta"));
            assert!(page.select_account(1));
            page.set_auto_scope(1, Some(("fixture-a", "session-a")));
            page
        };
        for stale in [false, true] {
            let page=make();
            page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), false, None, stale.then_some(kick.as_slice()));
            assert!(page.selected.borrow().is_none());
            assert_eq!(page.saved_selection.borrow()[0].as_ref().map(|c|c.name.as_str()), Some("beta"));
            eprintln!("RETURN_UNKNOWN stale_presentation={stale} pending=beta selected=none");
            page.update_catalog_with_history(&twitch, &kick, &BTreeMap::new(), true, None, None);
            assert_eq!(page.selected.borrow().as_ref().map(|c|c.name.as_str()), Some("beta"));
            assert!(page.saved_selection.borrow()[0].is_none());
            eprintln!("RETURN_CONFIRMED stale_presentation={stale} restored=beta");
        }
        let page = make();
        page.update_catalog_with_history(&[], &kick, &BTreeMap::new(), false, None, None);
        assert_eq!(page.selected.borrow().as_ref().map(|channel| channel.name.as_str()), Some("beta"),
            "fresh Kick confirms the saved channel even when Twitch is unknown");
        eprintln!("RETURN_OTHER_PLATFORM_UNKNOWN fresh_kick=beta");
        let page=make();
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None);
        assert!(page.selected.borrow().is_none() && page.saved_selection.borrow()[0].is_none());
        page.update_catalog_with_history(&twitch, &kick, &BTreeMap::new(), true, None, None);
        assert!(page.selected.borrow().is_none());
        eprintln!("RETURN_EMPTY confirmed=true pending=discarded later=not_restored");
        let page=make();
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), false, None, Some(&kick));
        page.forget_saved_selection(1); // toolbar clears a changed account/document/session scope
        page.set_auto_scope(1, Some(("fixture-a", "session-b")));
        page.update_catalog_with_history(&twitch, &kick, &BTreeMap::new(), true, None, None);
        assert!(page.selected.borrow().is_none() && page.saved_selection.borrow()[0].is_none());
        eprintln!("RETURN_SCOPE_CHANGED selection=discarded");
        let page=make();
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, Some(&kick));
        assert!(page.selected.borrow().is_none() && page.saved_selection.borrow()[0].is_none());
        eprintln!("COUNTERFACTUAL_INCONSISTENT_API complete=true kick_stale=true saved=discarded; NOT_PROVEN_TOOLBAR_OUTPUT");

        let page=build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.set_catalog(&twitch, &kick, true);
        page.tabs[2].emit_clicked();
        page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "beta").unwrap().1.emit_clicked();
        page.account.set(2); // Summary writes the shared cell before the callback.
        assert!(page.select_account(2));
        assert_eq!(page.account.get(), 2); assert_eq!(page.shown_account.get(), 2);
        assert!(page.selected.borrow().is_none());
        assert_eq!(page.saved_selection.borrow()[0].as_ref().map(|c|c.name.as_str()), Some("beta"));
        page.set_auto_scope(2, Some(("fixture-b", "session-b")));
        page.account.set(1); assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.set_catalog(&twitch, &kick, true);
        assert_eq!(page.selected.borrow().as_ref().map(|c|c.name.as_str()), Some("beta"));
        eprintln!("SUMMARY_PREWRITE corrected=true selection=restored");
        let page=build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.set_catalog(&twitch, &kick, true);
        page.tabs[2].emit_clicked();
        page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "beta").unwrap().1.emit_clicked();
        assert!(page.auto_scope.borrow().is_none());
        assert!(page.select_account(2)); assert!(page.saved_selection.borrow()[0].is_none());
        assert!(page.select_account(1)); page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.set_catalog(&twitch, &kick, true);
        assert!(page.selected.borrow().is_none());
        eprintln!("PICKER_NO_SCOPE selection_lost=true later_complete=not_restored; scenario_synthetic=true");


    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn fixture_expiry_keeps_exact_visible_row() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
        window.present();
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        let kick = ["https://kick.com/beta".to_string()];
        let viewers = BTreeMap::from([(twitch[0].clone(), 300), (kick[0].clone(), 12)]);
        page.update_catalog_with_history(&twitch, &kick, &viewers, true, None, None);
        let before = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "alpha").unwrap().1.clone();
        before.grab_focus();
        page.update_catalog_with_history(&[], &kick, &viewers, false, Some(&twitch), None);
        let after = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "alpha").map(|(_, b)| b.clone());
        assert_eq!(after.as_ref(), Some(&before), "expiry must retain the exact selectable row");
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(before.upcast_ref()));
        assert_eq!(page.viewers.borrow().get(&twitch[0]), Some(&300));
        assert_eq!(page.fixture_list_builds.get(), 2, "no rebuild on expiry");
        window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn fixture_expiry_preserves_scroll_and_focus() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || q.quit()); l.run(); };
        let twitch: Vec<_> = (0..30).map(|i| format!("https://www.twitch.tv/channel{i}")).collect();
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None); wait();
        let button = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "channel20").unwrap().1.clone();
        button.grab_focus(); wait();
        let adjustment = page.list_scroll.vadjustment(); adjustment.set_value(adjustment.upper() - adjustment.page_size()); wait();
        let before = adjustment.value(); assert!(before > 0.0, "fixture must really scroll");
        page.update_catalog_with_history(&[], &[], &BTreeMap::new(), false, Some(&twitch), None); wait();
        assert_eq!(adjustment.value(), before, "expiry must not move the list");
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(button.upcast_ref()));
        assert!(page.selection_buttons.borrow().iter().any(|(_, current)| *current == button));
        eprintln!("SILENT_SCROLL offset={before} focus=unchanged"); window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn fixture_fresh_twitch_update_preserves_kick_focus_and_scroll() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || q.quit()); l.run(); };
        let kick: Vec<_> = (0..30).map(|i| format!("https://kick.com/channel{i}")).collect();
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        page.update_catalog_with_history(&twitch, &kick, &BTreeMap::new(), true, None, None);
        page.tabs[2].emit_clicked(); wait();
        let row = || page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "channel20").unwrap().1.clone();
        let button = row(); button.grab_focus(); wait();
        let adjustment = page.list_scroll.vadjustment(); adjustment.set_value(adjustment.upper() - adjustment.page_size()); wait();
        let before = adjustment.value(); assert!(before > 0.0, "fixture must really scroll");
        let changed = ["https://www.twitch.tv/gamma".to_string()];
        page.update_catalog_with_history(&changed, &kick, &BTreeMap::new(), true, None, None); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(row().upcast_ref()), "fresh Twitch response must preserve equivalent Kick focus");
        assert_eq!(adjustment.value(), before, "fresh Twitch response must preserve Kick scroll");
        assert_eq!(row(), button, "hidden Twitch change must not rebuild visible Kick widgets");
        page.input.set_text("https://kick.com/manual"); page.add(); wait();
        let manual = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "manual").unwrap().1.clone();
        manual.grab_focus(); wait(); adjustment.set_value(adjustment.upper() - adjustment.page_size()); wait();
        let manual_scroll = adjustment.value(); assert!(manual_scroll > 0.0);
        page.update_catalog_with_history(&twitch, &kick, &BTreeMap::new(), true, None, None); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(manual.upcast_ref()), "manual row must retain focus");
        assert_eq!(adjustment.value(), manual_scroll, "manual row must retain scroll");
        assert!(page.selection_buttons.borrow().iter().any(|(_, b)| *b == manual));
        page.expanded[1].set(true); page.tabs[0].emit_clicked(); wait();
        let all_row = row(); all_row.grab_focus(); wait();
        adjustment.set_value(adjustment.upper() - adjustment.page_size()); wait();
        let all_scroll = adjustment.value(); assert!(all_scroll > 0.0);
        page.update_catalog_with_history(&changed, &kick, &BTreeMap::new(), true, None, None); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(row().upcast_ref()), "all view must restore equivalent Kick focus");
        assert_eq!(adjustment.value(), all_scroll, "all view must preserve scroll after Twitch rebuild");
        eprintln!("FRESH_OTHER_PLATFORM filtered_offset={before} manual_offset={manual_scroll} all_offset={all_scroll} focus=kick_and_manual retained=true"); window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn catalog_reorder_keeps_platform_header_focus() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || q.quit()); l.run(); };
        let twitch = ["https://www.twitch.tv/alpha".to_string(), "https://www.twitch.tv/beta".to_string()];
        let kick = ["https://kick.com/gamma".to_string(), "https://kick.com/delta".to_string()];
        page.update_catalog_with_history(&twitch, &kick, &BTreeMap::new(), true, None, None); wait();
        let header = |platform: Platform| { let mut child = page.list.first_child(); while let Some(w) = child {
            child = w.next_sibling(); if w.has_css_class("lives-platform") && w.has_css_class(platform.class()) { return w.downcast::<gtk::Button>().unwrap(); }
        } panic!("missing header") };
        let kick_header = header(Platform::Kick); assert!(kick_header.grab_focus()); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(kick_header.upcast_ref()));
        page.update_catalog_with_history(&[twitch[1].clone(), twitch[0].clone()], &kick, &BTreeMap::new(), true, None, None); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(header(Platform::Kick).upcast_ref()), "Kick header focus survives Twitch reorder");
        let twitch_header = header(Platform::Twitch); assert!(twitch_header.grab_focus()); wait();
        page.update_catalog_with_history(&twitch, &kick, &BTreeMap::new(), true, None, None); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(header(Platform::Twitch).upcast_ref()), "Twitch header focus survives reorder");
        eprintln!("HEADER_FOCUS twitch=preserved kick=preserved"); window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn catalog_reorder_keeps_official_button_focus() {
        gtk::init().unwrap();
        let calls = Rc::new(Cell::new(0)); let counter = calls.clone();
        let page = build(Rc::new(Cell::new(1)), Rc::new(move |_, _, _| counter.set(counter.get() + 1)), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || q.quit()); l.run(); };
        let twitch = ["https://www.twitch.tv/alpha".to_string(), "https://www.twitch.tv/beta".to_string()];
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None); wait();
        let official = |name: &str| { let selection = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == name).unwrap().1.clone();
            selection.parent().unwrap().last_child().unwrap().last_child().unwrap().downcast::<gtk::Button>().unwrap() };
        let open = official("beta"); assert!(open.grab_focus()); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(open.upcast_ref()));
        page.update_catalog_with_history(&[twitch[1].clone(), twitch[0].clone()], &[], &BTreeMap::new(), true, None, None); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(official("beta").upcast_ref()), "official action retains equivalent focus");
        assert_eq!(calls.get(), 0, "focus restoration never opens a channel");
        eprintln!("OFFICIAL_FOCUS retained=true opened=0"); window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn removed_catalog_row_moves_focus_to_its_platform() {
        gtk::init().unwrap();
        let calls = Rc::new(Cell::new(0)); let counter = calls.clone();
        let page = build(Rc::new(Cell::new(1)), Rc::new(move |_, _, _| counter.set(counter.get() + 1)), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || q.quit()); l.run(); };
        let twitch = ["https://www.twitch.tv/alpha".to_string(), "https://www.twitch.tv/beta".to_string()];
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None); wait();
        let row = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "beta").unwrap().1.clone();
        assert!(row.grab_focus()); wait();
        page.update_catalog_with_history(&[twitch[0].clone()], &[], &BTreeMap::new(), true, None, None); wait();
        let header = page.list.first_child().unwrap();
        assert!(header.has_css_class("lives-platform") && header.has_css_class("twitch"));
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(&header), "removed row must focus its platform header");
        assert_eq!(calls.get(), 0, "removal must not open a channel");
        eprintln!("REMOVED_ROW fallback=platform opened=0"); window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn removed_official_button_moves_focus_to_platform_filter() {
        gtk::init().unwrap(); let calls = Rc::new(Cell::new(0)); let counter = calls.clone();
        let page = build(Rc::new(Cell::new(1)), Rc::new(move |_, _, _| counter.set(counter.get() + 1)), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || q.quit()); l.run(); };
        let twitch = ["https://www.twitch.tv/alpha".to_string(), "https://www.twitch.tv/beta".to_string()];
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None); page.tabs[1].emit_clicked(); wait();
        let row = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "beta").unwrap().1.clone();
        let open = row.parent().unwrap().last_child().unwrap().last_child().unwrap(); assert!(open.grab_focus()); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(&open));
        page.update_catalog_with_history(&[twitch[0].clone()], &[], &BTreeMap::new(), true, None, None); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(page.tabs[1].upcast_ref()), "removed official button must focus the platform filter");
        assert_eq!(calls.get(), 0, "removal must not open a channel");
        eprintln!("REMOVED_OFFICIAL fallback=filter opened=0"); window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn stale_catalog_widgets_cannot_fire_after_two_rebuilds() {
        gtk::init().unwrap(); let calls = Rc::new(Cell::new(0)); let counter = calls.clone();
        let page = build(Rc::new(Cell::new(1)), Rc::new(move |_, _, _| counter.set(counter.get() + 1)), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let twitch = ["https://www.twitch.tv/alpha".to_string(), "https://www.twitch.tv/beta".to_string()];
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None);
        let old_header = page.list.first_child().unwrap().downcast::<gtk::Button>().unwrap();
        let old_row = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "beta").unwrap().1.clone();
        let old_open = old_row.parent().unwrap().last_child().unwrap().last_child().unwrap().downcast::<gtk::Button>().unwrap();
        let builds = page.fixture_list_builds.get();
        page.update_catalog_with_history(&[twitch[1].clone(), twitch[0].clone()], &[], &BTreeMap::new(), true, None, None);
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None);
        assert_eq!(page.fixture_list_builds.get() - builds, 2);
        let expanded = page.expanded[0].get(); let after = page.fixture_list_builds.get();
        old_header.emit_clicked(); old_row.emit_clicked(); old_open.emit_clicked();
        assert_eq!(page.expanded[0].get(), expanded, "detached header must not change group");
        assert_eq!(page.fixture_list_builds.get(), after, "detached header must not rebuild");
        assert!(page.selected.borrow().is_none(), "detached row must not select"); assert_eq!(calls.get(), 0, "detached action must not open");
        let row = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "beta").unwrap().1.clone();
        row.parent().unwrap().last_child().unwrap().last_child().unwrap().downcast::<gtk::Button>().unwrap().emit_clicked();
        assert_eq!(calls.get(), 1, "current action reaches only the synthetic closure");
        eprintln!("STALE_WIDGETS rebuilds=2 detached_actions=0 current_closure=1"); window.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a private GTK display and isolated network"]
    fn confirmed_empty_moves_header_focus_and_keeps_media() {
        gtk::init().unwrap();
        let actions = Rc::new(Cell::new(0)); let count = actions.clone();
        let page = build(Rc::new(Cell::new(1)), Rc::new(move |_, _, _| count.set(count.get()+1)), None);
        let session = webkit6::NetworkSession::new_ephemeral();
        let proxy = webkit6::NetworkProxySettings::new(Some("http://127.0.0.1:9"), &[]);
        session.set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&proxy));
        page.media_sessions.borrow_mut()[0] = Some(session);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let wait = |ms| { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || q.quit()); l.run(); };
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        page.set_auto_scope(1, Some(("fixture", "session")));
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let (player, chat) = { let slot = page.media.borrow(); let (_, m) = slot.as_ref().unwrap(); (m.player.clone(), m.chat.clone()) };
        player.load_html("<title>fixture video</title>", Some("http://localhost/")); chat.load_html("<title>fixture chat</title>", Some("http://localhost/"));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while (player.title().as_deref() != Some("fixture video") || chat.title().as_deref() != Some("fixture chat")) && std::time::Instant::now() < deadline { wait(30); }
        assert_eq!(player.title().as_deref(), Some("fixture video")); assert_eq!(chat.title().as_deref(), Some("fixture chat"));
        let header = page.list.first_child().unwrap(); assert!(header.has_css_class("twitch"));
        assert!(header.grab_focus()); wait(200);
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(&header));
        let loads = page.fixture_media_loads.get();
        page.update_catalog_with_history(&[], &[], &BTreeMap::new(), true, None, None); wait(200);
        assert!(page.tabs[0].is_visible() && page.tabs[0].is_sensitive());
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(page.tabs[0].upcast_ref()), "empty list must focus visible All filter");
        assert_eq!(actions.get(), 0); assert_eq!(page.fixture_media_loads.get(), loads);
        assert_eq!(page.selected.borrow().as_ref().map(|c| c.name.as_str()), Some("alpha"));
        { let slot = page.media.borrow(); let (_, m) = slot.as_ref().unwrap(); assert_eq!(m.player, player); assert_eq!(m.chat, chat); }
        assert_eq!(player.title().as_deref(), Some("fixture video")); assert_eq!(chat.title().as_deref(), Some("fixture chat"));
        eprintln!("EMPTY_HEADER fallback=all_filter actions=0 video_chat=same loads=unchanged"); window.close();
    }

    fn assert_accessible_label(button: &gtk::Button, text: &str) {
        use gtk::glib::translate::ToGlibPtr;
        let value = std::ffi::CString::new(text).unwrap();
        let accessible = button.upcast_ref::<gtk::Accessible>();
        let error = unsafe { gtk::ffi::gtk_test_accessible_check_property(accessible.to_glib_none().0, gtk::ffi::GTK_ACCESSIBLE_PROPERTY_LABEL, value.as_ptr()) };
        if !error.is_null() {
            let message = unsafe { std::ffi::CStr::from_ptr(error) }.to_string_lossy().into_owned();
            unsafe { gtk::glib::ffi::g_free(error.cast()); }
            panic!("accessible label: {message}");
        }
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn history_header_announces_stale_status() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
        window.present();
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        let kick = ["https://kick.com/beta".to_string()];
        page.update_catalog_with_history(&[], &kick, &BTreeMap::new(), false, Some(&twitch), None);
        let header = page.list.first_child().unwrap().downcast::<gtk::Button>().unwrap();
        assert_accessible_label(&header, "Twitch");
        page.update_catalog_with_history(&[], &kick, &BTreeMap::new(), true, None, None);
        let header = page.list.first_child().unwrap().downcast::<gtk::Button>().unwrap();
        assert_accessible_label(&header, "Twitch");
        window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn history_and_current_change_rebuild_only_once() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let kick = ["https://kick.com/beta".to_string()];
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        page.update_catalog_with_history(&[], &kick, &BTreeMap::new(), true, None, None);
        let before = page.fixture_list_builds.get();
        let both = [kick[0].clone(), "https://kick.com/delta".to_string()];
        page.update_catalog_with_history(&[], &both, &BTreeMap::new(), false, Some(&twitch), None);
        assert_eq!(page.fixture_list_builds.get() - before, 1, "current and history changes must rebuild once");
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn history_update_preserves_focus_and_accessible_status() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
        window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || q.quit()); l.run(); };
        let kick = ["https://kick.com/beta".to_string()];
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        page.update_catalog_with_history(&[], &kick, &BTreeMap::new(), true, None, None);
        page.tabs[2].emit_clicked();
        page.input.set_text("https://kick.com/manual"); page.add(); wait();
        let row = |name: &str| page.selection_buttons.borrow().iter().find(|(c, _)| c.name == name).unwrap().1.clone();
        let focused = |button: &gtk::Button| gtk::prelude::GtkWindowExt::focus(&window).as_ref() == Some(button.upcast_ref());
        let selected = row("beta"); assert!(selected.grab_focus()); wait(); assert!(focused(&selected), "GTK focus must initially target beta");
        let before = page.fixture_list_builds.get();
        page.update_catalog_with_history(&[], &kick, &BTreeMap::new(), false, Some(&twitch), None); wait();
        assert_eq!(page.fixture_list_builds.get() - before, 0, "hidden platform must not rebuild visible rows");
        assert!(focused(&row("beta")), "equivalent current row must retain GTK focus");
        let manual = row("manual"); assert!(manual.grab_focus()); wait(); assert!(focused(&manual));
        let stale_other = ["https://www.twitch.tv/gamma".to_string()];
        let before = page.fixture_list_builds.get();
        page.update_catalog_with_history(&[], &kick, &BTreeMap::new(), false, Some(&stale_other), None); wait();
        assert_eq!(page.fixture_list_builds.get() - before, 0);
        assert!(focused(&row("manual")), "equivalent manual row must retain GTK focus");
        let before = page.fixture_list_builds.get();
        let two_kick = [kick[0].clone(), "https://kick.com/delta".to_string()];
        page.update_catalog_with_history(&[], &two_kick, &BTreeMap::new(), false, Some(&twitch), None); wait();
        assert_eq!(page.fixture_list_builds.get() - before, 1, "current and history changes must not rebuild twice");
        assert!(focused(&row("manual")));
        page.tabs[0].emit_clicked(); wait();
        let header = || page.list.first_child().unwrap().downcast::<gtk::Button>().unwrap();
        assert_accessible_label(&header(), "Twitch");
        page.update_catalog_with_history(&[], &two_kick, &BTreeMap::new(), true, None, None); wait();
        assert_accessible_label(&header(), "Twitch");
        eprintln!("FOCUS_HISTORY live=equivalent manual=equivalent hidden_rebuild=none accessible=unchanged");
        window.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires private GTK and network namespace"]
    fn retained_catalog_keeps_selected_media_and_rows() {
        gtk::init().unwrap();
        let css = gtk::CssProvider::new(); css.load_from_data(STYLE);
        gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let width: i32 = std::env::var("FIXTURE_WIDTH").unwrap_or_else(|_| "1024".into()).parse().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let session = webkit6::NetworkSession::new_ephemeral();
        let proxy = webkit6::NetworkProxySettings::new(Some("http://127.0.0.1:9"), &[]);
        session.set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&proxy));
        page.media_sessions.borrow_mut()[0] = Some(session);
        let window = gtk::Window::builder().default_width(width).default_height(760).child(&page.root).build(); window.present();
        let wait = |ms| { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || q.quit()); l.run(); };
        wait(250);
        let twitch = ["https://www.twitch.tv/alpha".to_string()]; let kick = ["https://kick.com/beta".to_string()];
        let viewers = BTreeMap::from([(twitch[0].clone(), 300), (kick[0].clone(), 13)]);
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.update_catalog_with_history(&twitch, &kick, &viewers, true, None, None);
        let row = |name: &str| page.selection_buttons.borrow().iter().find(|(c, _)| c.name == name).unwrap().1.clone();
        let alpha = row("alpha"); alpha.emit_clicked();
        let (player, chat) = { let slot = page.media.borrow(); let (_, m) = slot.as_ref().unwrap(); (m.player.clone(), m.chat.clone()) };
        player.load_html("<title>fixture video</title>", Some("http://localhost/")); chat.load_html("<title>fixture chat</title>", Some("http://localhost/"));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while (player.title().as_deref() != Some("fixture video") || chat.title().as_deref() != Some("fixture chat")) && std::time::Instant::now() < deadline { wait(30); }
        assert_eq!(player.title().as_deref(), Some("fixture video")); assert_eq!(chat.title().as_deref(), Some("fixture chat"));
        alpha.grab_focus(); wait(200);
        let captures = |suffix: &str| if let Some(base) = std::env::var_os("FIXTURE_CAPTURE") {
            let path = format!("{}-{}.png", base.to_string_lossy(), suffix);
            assert!(std::process::Command::new("/usr/bin/grim").arg(path).status().unwrap().success());
        };
        captures("before");
        let loads = page.fixture_media_loads.get(); let builds = page.fixture_list_builds.get();
        page.update_catalog_with_history(&[], &kick, &viewers, false, Some(&twitch), None); wait(200);
        assert_eq!(row("alpha"), alpha, "the exact prior button stays");
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(alpha.upcast_ref()));
        assert_eq!(page.fixture_list_builds.get(), builds); assert_eq!(page.fixture_media_loads.get(), loads);
        assert!(page.catalog.borrow().iter().all(|c| c.name != "alpha"), "display is not current authority");
        assert_eq!(page.viewers.borrow().get(&twitch[0]), Some(&300));
        assert_accessible_label(&page.list.first_child().unwrap().downcast::<gtk::Button>().unwrap(), "Twitch");
        captures("expired");
        page.tabs[2].emit_clicked(); let beta = row("beta"); beta.emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "beta");
        page.tabs[0].emit_clicked(); row("alpha").emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "alpha", "retained row accepts explicit selection");
        page.update_catalog_with_history(&[], &kick, &BTreeMap::from([(kick[0].clone(), 13)]), false, None, None);
        assert!(page.selection_buttons.borrow().iter().all(|(c, _)| c.name != "alpha"), "confirmed empty replaces Twitch only");
        page.tabs[2].emit_clicked();
        assert!(page.selection_buttons.borrow().iter().any(|(c, _)| c.name == "beta"));
        assert!(page.select_account(2)); assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.update_catalog_with_history(&[], &kick, &viewers, false, Some(&twitch), None);
        assert!(page.selected.borrow().is_none(), "expired list cannot restore selection");
        page.reset(1); assert!(page.display_catalog.borrow().is_empty(), "new scope clears presentation");
        eprintln!("SILENT_CATALOG width={width} exact_row=retained focus=gtk metrics=retained media=unchanged manual=ok empty=per_platform scope=cleared restore=denied");
        window.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires private GTK and network namespace"]
    fn return_to_account_restores_current_valid_catalog_selection() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        window.present();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !page.root.is_mapped() && std::time::Instant::now() < end {
            gtk::glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(page.root.is_mapped());
        let new_session = || {
            let session = webkit6::NetworkSession::new_ephemeral();
            let proxy = webkit6::NetworkProxySettings::new(Some("http://127.0.0.1:9"), &[]);
            session.set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&proxy));
            session
        };
        page.media_sessions.borrow_mut()[0] = Some(new_session());
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        let kick = ["https://kick.com/beta".to_string()];
        page.set_catalog(&twitch, &kick, true);
        page.tabs[2].emit_clicked();
        let stale_row = page.selection_buttons.borrow().iter().find(|(channel, _)| channel.name == "beta").unwrap().1.clone();
        stale_row.emit_clicked();
        assert_eq!(page.fixture_media_loads.get(), (1, 1));
        assert_eq!(page.loaded_channel.borrow().as_ref().map(|c| c.name.as_str()), Some("beta"));
        let (old_player, old_chat) = {
            let media = page.media.borrow(); let (_, media) = media.as_ref().unwrap();
            (media.player.clone(), media.chat.clone())
        };
        assert!(page.select_account(2));
        assert!(old_player.parent().is_none() && old_chat.parent().is_none());
        stale_row.emit_clicked();
        assert!(page.selected.borrow().is_none(), "old row must not select in account B");
        assert!(page.select_account(1));
        page.media_sessions.borrow_mut()[0] = Some(new_session());
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.set_catalog(&twitch, &[], false);
        assert!(page.selected.borrow().is_none(), "incomplete catalog must not restore");
        assert!(page.select_account(2));
        assert!(page.selected.borrow().is_none(), "account B must remain empty");
        assert_eq!(page.saved_selection.borrow()[0].as_ref().map(|c| c.name.as_str()), Some("beta"), "pending choice must survive departure while catalog is incomplete");
        assert!(page.select_account(1));
        assert!(page.selected.borrow().is_none());
        assert!(page.select_account(2)); // leave before this account receives a new scope observation
        assert!(page.selected.borrow().is_none());
        assert_eq!(page.saved_selection.borrow()[0].as_ref().map(|c| c.name.as_str()), Some("beta"), "pending choice must survive an immediate return and departure");
        assert!(page.select_account(1));
        page.media_sessions.borrow_mut()[0] = Some(new_session());
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.set_catalog(&twitch, &[], false);
        assert!(page.selected.borrow().is_none());
        page.set_catalog(&[], &kick, false);
        assert_eq!(page.selected.borrow().as_ref().map(|c| c.name.as_str()), Some("beta"), "fresh Kick can restore without Twitch");
        assert_eq!(page.loaded_channel.borrow().as_ref().map(|c| c.name.as_str()), Some("beta"));
        let media = page.media.borrow(); let (owner, new) = media.as_ref().unwrap();
        assert_eq!(*owner, 1); assert_ne!(old_player, new.player); assert_ne!(old_chat, new.chat);
        drop(media);
        assert_eq!(page.fixture_media_loads.get(), (2, 2), "one load per view on return");
        page.set_catalog(&twitch, &kick, true);
        assert_eq!(page.fixture_media_loads.get(), (2, 2), "unchanged catalog must not reload");
        eprintln!("RETURN_RAPID account=1 channel=beta account2=empty fresh_media=true video_loads=1 chat_loads=1");

        assert!(page.select_account(2));
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.set_catalog(&twitch, &[], false);
        assert!(page.select_account(2));
        page.forget_saved_selection(1); // toolbar observed an account/document/session scope change
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "new-session")));
        page.set_catalog(&twitch, &kick, true);
        assert!(page.selected.borrow().is_none(), "scope change must discard the old selection");
        assert_eq!(page.fixture_media_loads.get(), (2, 2));
        eprintln!("RETURN_SCOPE_LOST selection=none stale_row=refused");

        page.media_sessions.borrow_mut()[0] = Some(new_session());
        page.selection_buttons.borrow().iter().find(|(channel, _)| channel.name == "beta").unwrap().1.emit_clicked();
        assert!(page.select_account(2));
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "new-session")));
        page.set_catalog(&twitch, &[], false);
        assert!(page.select_account(2));
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "new-session")));
        page.set_catalog(&twitch, &[], false);
        page.tabs[1].emit_clicked();
        page.selection_buttons.borrow().iter().find(|(channel, _)| channel.name == "alpha").unwrap().1.emit_clicked();
        page.set_catalog(&twitch, &kick, true);
        assert_eq!(page.selected.borrow().as_ref().map(|c| c.name.as_str()), Some("alpha"), "manual choice takes precedence over pending restore");
        eprintln!("RETURN_PENDING manual_choice=preserved");
        page.tabs[2].emit_clicked();
        page.media_sessions.borrow_mut()[0] = Some(new_session());
        page.selection_buttons.borrow().iter().find(|(channel, _)| channel.name == "beta").unwrap().1.emit_clicked();
        assert!(page.select_account(2));
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "new-session")));
        page.set_catalog(&twitch, &[], false);
        assert!(page.selected.borrow().is_none(), "incomplete catalog must not restore");
        assert!(page.select_account(2));
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "new-session")));
        page.set_catalog(&twitch, &[], false);
        page.set_catalog(&twitch, &[], true);
        assert!(page.selected.borrow().is_none(), "missing channel must discard saved selection");
        page.set_catalog(&twitch, &kick, true);
        assert!(page.selected.borrow().is_none(), "later reappearance must not revive discarded selection");
        eprintln!("RETURN_CATALOG incomplete=wait missing=discard reappearance=no_restore");

        page.input.set_text("https://kick.com/manual");
        page.add();
        page.selection_buttons.borrow().iter().find(|(channel, _)| channel.name == "manual").unwrap().1.emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().map(|c| c.name.as_str()), Some("manual"));
        assert!(page.select_account(2));
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "new-session")));
        page.set_catalog(&twitch, &kick, true);
        assert!(page.selected.borrow().is_none(), "manual channel absent from complete catalog must not restore");
        assert!(page.manual.borrow()[0].iter().any(|c| c.name == "manual"), "manual entry remains available");
        eprintln!("RETURN_MANUAL absent=no_restore entry=preserved");
        window.close();
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    #[ignore = "requires isolated GTK and network namespace"]
    fn kick_login_policy_subframe_fixture() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-policy-frame-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir);
        let main = gtk::Window::builder().default_width(800).default_height(600).child(&page.root).build();
        let surface = gtk::Window::builder().default_width(540).default_height(760).build();
        page.set_login_surface(&surface); main.present(); page.open_login(Platform::Kick);
        let content = surface.child().unwrap();
        let view = content.first_child().unwrap().last_child().unwrap().downcast::<webkit6::WebView>().unwrap();
        view.stop_loading();
        let toast_debug = |surface: &gtk::Window| surface.child().unwrap().last_child().unwrap().is_visible();
        let wait = |ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture timed out title={:?} loading={} toast={}", view.title(), view.is_loading(), toast_debug(&surface));
        };
        use gtk::glib::translate::IntoGlib;
        unsafe extern "C" fn count_navigation(_: *mut gtk::glib::gobject_ffi::GSignalInvocationHint,
            n: u32, values: *const gtk::glib::gobject_ffi::GValue, data: gtk::glib::ffi::gpointer) -> gtk::glib::ffi::gboolean {
            unsafe {
                if n >= 3 && gtk::glib::gobject_ffi::g_value_get_enum(values.add(2))
                    == webkit6::ffi::WEBKIT_POLICY_DECISION_TYPE_NAVIGATION_ACTION {
                    let count = &*(data as *const Cell<u32>);
                    count.set(count.get() + 1);
                }
            }
            1
        }
        struct Hook(u32, std::ffi::c_ulong);
        impl Drop for Hook {
            fn drop(&mut self) { unsafe { gtk::glib::gobject_ffi::g_signal_remove_emission_hook(self.0, self.1); } }
        }
        let decisions = Cell::new(0u32);
        let signal = unsafe { gtk::glib::gobject_ffi::g_signal_lookup(c"decide-policy".as_ptr(), webkit6::WebView::static_type().into_glib()) };
        assert_ne!(signal, 0);
        let hook = unsafe { gtk::glib::gobject_ffi::g_signal_add_emission_hook(signal, 0, Some(count_navigation), &decisions as *const _ as *mut _, None) };
        assert_ne!(hook, 0);
        let _hook = Hook(signal, hook);
        let blocked_count = || crate::chrome_activity::recent(&dir).unwrap_or_default().iter().filter(|entry| entry.event == "lives.login.politica_bloqueada").count();
        let quiet = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || q.quit()); l.run(); };
        let toast = content.last_child().unwrap();
        view.load_html("<title>main fixture</title>", Some("https://kick.com/login"));
        wait(&|| view.title().as_deref() == Some("main fixture") && !view.is_loading());
        quiet();
        let before_decisions = decisions.get();
        let before_blocked = blocked_count();
        view.evaluate_javascript("let f=document.createElement('iframe');f.src='https://frame.invalid/frame';document.body.appendChild(f)", None, None, gtk::gio::Cancellable::NONE, |_| {});
        wait(&|| blocked_count() > before_blocked);
        quiet();
        assert_eq!(decisions.get() - before_decisions, 1, "only the iframe action must be decided");
        assert_eq!(blocked_count() - before_blocked, 1, "the iframe action must be blocked");
        assert_eq!(view.title().as_deref(), Some("main fixture"));
        assert!(!toast.is_visible(), "a rejected subframe must not show a main-document error");
        eprintln!("FRAME: decisions=1 blocked=1 main-visible=true toast=false");
        page.open_login(Platform::Kick);
        let next = surface.child().unwrap();
        let next_view = next.first_child().unwrap().last_child().unwrap().downcast::<webkit6::WebView>().unwrap();
        next_view.stop_loading();
        next_view.load_html("<title>main control</title>", Some("https://kick.com/login"));
        wait(&|| next_view.title().as_deref() == Some("main control") && !next_view.is_loading());
        quiet();
        let before_decisions = decisions.get();
        let before_blocked = blocked_count();
        next_view.evaluate_javascript("location.href='https://frame.invalid/frame'", None, None, gtk::gio::Cancellable::NONE, |_| {});
        wait(&|| blocked_count() > before_blocked);
        quiet();
        assert_eq!(decisions.get() - before_decisions, 1, "only the top action must be decided");
        assert_eq!(blocked_count() - before_blocked, 1, "the top action must be blocked");
        let next_toast = next.last_child().unwrap();
        assert!(!next_toast.is_visible(), "a policy decision with unknown frame must not invent a main failure");
        eprintln!("MAIN: decisions=1 blocked=1 toast=false");
        surface.close(); main.close(); drop(page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and network namespace"]
    fn kick_login_reports_unhandled_policy_failure() {
        gtk::init().unwrap();
        let css = gtk::CssProvider::new();
        css.load_from_data(crate::chrome_pages::TOAST_STYLE);
        gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let dir = std::env::temp_dir().join(format!("pokehub-kick-policy-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir);
        let main = gtk::Window::builder().default_width(800).default_height(600).child(&page.root).build();
        let surface = gtk::Window::builder().default_width(540).default_height(760).build();
        page.set_login_surface(&surface);
        main.present();
        page.open_login(Platform::Kick);
        let content = surface.child().unwrap();
        let view = content.first_child().unwrap().last_child().unwrap().downcast::<webkit6::WebView>().unwrap();
        view.stop_loading();
        view.load_html("<title>fixture</title>", Some("https://kick.com/login"));
        let until = |ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture timeout");
        };
        until(&|| view.title().as_deref() == Some("fixture") && !view.is_loading());
        let toast = content.last_child().unwrap();
        let labels = || {
            let copy = toast.last_child().unwrap().first_child().unwrap().next_sibling().unwrap();
            let title = copy.first_child().unwrap();
            let detail = title.next_sibling().unwrap();
            (title.downcast::<gtk::Label>().unwrap(), detail.downcast::<gtk::Label>().unwrap())
        };
        let fits = || {
            until(&|| surface.width() == 540 && labels().0.width() > 0
                && labels().0.attributes().is_some() && !labels().0.layout().is_ellipsized());
            for label in [labels().0, labels().1] {
                let layout = label.layout();
                assert!(!layout.is_ellipsized(), "toast text must fit at 540px: {}", label.text());
                assert!(layout.pixel_size().0 <= 166, "toast line exceeds available width: {}", label.text());
            }
        };
        assert!(!toast.is_visible());
        #[cfg(feature = "dev-logs")]
        let failures_before_cancel = crate::chrome_activity::recent(&dir).unwrap_or_default().iter().filter(|entry| entry.event == "lives.login.carga_nativa_falhou").count();
        let cancelled = gtk::glib::Error::new(webkit6::NetworkError::Cancelled, "fixture");
        toast.set_visible(false);
        view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &"https://kick.com/login", &cancelled]);
        assert!(!toast.is_visible(), "cancelled load must not show an error");
        #[cfg(feature = "dev-logs")]
        assert_eq!(crate::chrome_activity::recent(&dir).unwrap_or_default().iter().filter(|entry| entry.event == "lives.login.carga_nativa_falhou").count(), failures_before_cancel);
        let cause = gtk::glib::Error::new(webkit6::PolicyError::FrameLoadInterruptedByPolicyChange, "fixture");
        toast.set_visible(false);
        view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Committed, &"https://kick.com/login", &cause]);
        assert!(toast.is_visible(), "unreported main-document interruption needs an error");
        assert_eq!(labels().0.text(), "Página de login");
        assert_eq!(labels().1.text(), "não carregou.");
        fits();
        let transport = gtk::glib::Error::new(webkit6::NetworkError::Transport, "fixture");
        toast.set_visible(false);
        view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &"https://kick.com/login", &transport]);
        assert!(toast.is_visible());
        assert_eq!(labels().0.text(), "Página de login");
        assert_eq!(labels().1.text(), "não carregou.");
        let blocked = "http://127.0.0.1:9/blocked";
        toast.set_visible(false);
        view.load_uri(blocked);
        #[cfg(feature = "dev-logs")]
        until(&|| crate::chrome_activity::recent(&dir).unwrap_or_default().iter().any(|entry| entry.event == "lives.login.politica_bloqueada"));
        assert!(!toast.is_visible());
        toast.set_visible(false);
        view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &blocked, &cause]);
        assert!(toast.is_visible(), "main-document failure must remain visible");
        assert_eq!(labels().0.text(), "Página de login");
        assert_eq!(labels().1.text(), "não carregou.");
        view.load_html("<title>popup fixture</title>", Some("https://kick.com/login"));
        until(&|| view.title().as_deref() == Some("popup fixture") && !view.is_loading());
        webkit6::prelude::WebViewExt::settings(&view).unwrap().set_javascript_can_open_windows_automatically(true);
        view.evaluate_javascript("window.open('about:blank')", None, None, gtk::gio::Cancellable::NONE, |_| {});
        until(&|| labels().0.text() == "Janela bloqueada.");
        fits();
        toast.set_visible(false);
        for title in ["HTTP 200 fixture", "HTTP 429 fixture"] {
            view.load_html(&format!("<title>{title}</title><p>Too many attempts</p>"), Some("https://kick.com/login"));
            until(&|| view.title().as_deref() == Some(title) && !view.is_loading());
            assert!(!toast.is_visible(), "page content must not create a native failure");
        }
        page.open_login(Platform::Kick);
        let next = surface.child().unwrap();
        let next_view = next.first_child().unwrap().last_child().unwrap().downcast::<webkit6::WebView>().unwrap();
        next_view.stop_loading();
        let next_toast = next.last_child().unwrap();
        view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Committed, &"https://kick.com/login", &cause]);
        assert!(!next_toast.is_visible(), "stale view cannot report on the reopened login");
        #[cfg(feature = "dev-logs")]
        {
            let entries = crate::chrome_activity::recent(&dir).unwrap();
            for event in ["lives.login.carga_nativa_falhou", "lives.login.politica_bloqueada", "lives.login.popup_bloqueado"] {
                assert!(entries.iter().any(|entry| entry.event == event && entry.account.is_none()), "missing {event}");
            }
        }
        surface.close(); main.close(); drop(page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and loopback"]
    fn loopback_http_refusals_stay_pages_and_subframe_failures_stay_secondary() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            sync::{Arc, atomic::{AtomicBool, Ordering}},
            thread,
            time::{Duration, Instant},
        };
        use webkit6::prelude::*;

        gtk::init().unwrap();
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let closed_address = closed.local_addr().unwrap();
        drop(closed);

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let frame_requested = Arc::new(AtomicBool::new(false));
        let server_frame_requested = frame_requested.clone();
        let stopping = Arc::new(AtomicBool::new(false));
        let server_stopping = stopping.clone();
        let server = thread::spawn(move || {
            while !server_stopping.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let mut bytes = [0; 4096];
                        let n = stream.read(&mut bytes).unwrap_or(0);
                        let request = String::from_utf8_lossy(&bytes[..n]);
                        let path = request.lines().next().and_then(|line| line.split_whitespace().nth(1)).unwrap_or("/");
                        if path == "/frame" {
                            server_frame_requested.store(true, Ordering::Relaxed);
                            continue;
                        }
                        let (status, body) = if path.starts_with("/login?status=429") {
                            ("429 Too Many Requests", "<title>limit-429</title><p>Too many attempts</p>".to_owned())
                        } else if path.starts_with("/login?status=200") {
                            ("200 OK", "<title>limit-200</title><p>Too many attempts</p>".to_owned())
                        } else if path.starts_with("/login?status=frame") {
                            ("200 OK", "<title>frame-page</title><iframe src='/frame'></iframe>".to_owned())
                        } else {
                            ("200 OK", "<title>local</title>".to_owned())
                        };
                        let response = format!(
                            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nSet-Cookie: fixture=kept; Path=/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len(),
                        );
                        let _ = stream.write_all(response.as_bytes());
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(5)),
                    Err(_) => break,
                }
            }
        });
        struct StopServer(Arc<AtomicBool>);
        impl Drop for StopServer {
            fn drop(&mut self) { self.0.store(true, Ordering::Relaxed); }
        }
        let _stop_server = StopServer(stopping.clone());

        let session = webkit6::NetworkSession::new_ephemeral();
        let view = Media::new_view(&session);
        let failures = Rc::new(RefCell::new(Vec::<String>::new()));
        let statuses = Rc::new(RefCell::new(Vec::<u32>::new()));
        let finished = Rc::new(Cell::new(0));
        view.connect_load_changed({
            let finished = finished.clone();
            move |_, event| if event == webkit6::LoadEvent::Finished { finished.set(finished.get() + 1); }
        });
        view.connect_decide_policy({
            let statuses = statuses.clone();
            move |_, decision, kind| {
                if kind == webkit6::PolicyDecisionType::Response {
                    if let Some(response) = decision.downcast_ref::<webkit6::ResponsePolicyDecision>().and_then(|d| d.response()) {
                        statuses.borrow_mut().push(response.status_code());
                    }
                }
                false
            }
        });
        view.connect_load_failed({
            let failures = failures.clone();
            move |_, _, uri, _| {
                failures.borrow_mut().push(uri.to_owned());
                true
            }
        });
        let window = gtk::Window::builder().default_width(640).default_height(480).child(&view).build();
        window.present();
        let until = |ready: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(8);
            while !ready() && Instant::now() < deadline {
                while gtk::glib::MainContext::default().pending() {
                    gtk::glib::MainContext::default().iteration(false);
                }
                thread::sleep(Duration::from_millis(10));
            }
            assert!(ready(), "loopback WebKit fixture timed out");
        };
        let evaluate = |view: &webkit6::WebView, script: &str| {
            let value = Rc::new(RefCell::new(None::<String>));
            let done = Rc::new(Cell::new(false));
            view.evaluate_javascript(script, None, None, gtk::gio::Cancellable::NONE, {
                let value = value.clone();
                let done = done.clone();
                move |result| {
                    *value.borrow_mut() = result.ok().map(|value| value.to_str().to_string());
                    done.set(true);
                }
            });
            until(&|| done.get());
            value.borrow().clone().unwrap()
        };

        for (status, title, code) in [("429", "limit-429", 429), ("200", "limit-200", 200)] {
            view.load_uri(&format!("http://{address}/login?status={status}"));
            until(&|| view.title().as_deref() == Some(title) && !view.is_loading());
            assert!(evaluate(&view, "document.body.innerText").contains("Too many attempts"));
            assert_eq!(statuses.borrow().last(), Some(&code));
            assert!(failures.borrow().is_empty(), "HTTP {status} must remain page content, not a transport failure");
        }
        assert!(evaluate(&view, "document.cookie").contains("fixture=kept"));
        let before_reload = finished.get();
        view.reload();
        until(&|| finished.get() > before_reload && !view.is_loading());
        assert!(evaluate(&view, "document.cookie").contains("fixture=kept"), "reload must preserve the session");
        assert!(failures.borrow().is_empty());

        let transport_uri = format!("http://{closed_address}/login?status=transport");
        view.load_uri(&transport_uri);
        until(&|| failures.borrow().iter().any(|uri| uri == &transport_uri));

        failures.borrow_mut().clear();
        view.load_uri(&format!("http://{address}/login?status=frame"));
        until(&|| view.title().as_deref() == Some("frame-page") && !view.is_loading());
        assert!(frame_requested.load(Ordering::Relaxed), "fixture must request and disconnect the iframe");
        assert!(failures.borrow().is_empty(), "iframe failure must not emit WebView load-failed");
        assert_eq!(view.title().as_deref(), Some("frame-page"), "frame failure must leave the login document open");

        window.close();
        stopping.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    fn login_diagnostics_use_fixed_account_free_messages() {
        let dir = std::env::temp_dir().join(format!("pokehub-login-diagnostic-{}", std::process::id()));
        crate::private_dir(&dir).unwrap();
        let seen = RefCell::new(std::collections::BTreeSet::new());
        record_login_diagnostic(Some(&dir), &seen, "lives.login.carga_nativa_falhou", "WebKit falhou ao carregar o documento principal do login.");
        record_login_diagnostic(Some(&dir), &seen, "lives.login.carga_nativa_falhou", "texto bruto deve ser ignorado");
        let entries = crate::chrome_activity::recent(&dir).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].account, None);
        assert_eq!(entries[0].message, "WebKit falhou ao carregar o documento principal do login.");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "requires an isolated GTK display"]
    fn audience_only_updates_preserve_real_keyboard_focus() {
        gtk::init().unwrap();
        let account = Rc::new(Cell::new(1));
        let page = build(account.clone(), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1440).default_height(900).child(&page.root).build();
        let twitch = vec!["https://www.twitch.tv/alpha".to_owned(), "https://www.twitch.tv/beta".to_owned()];
        let kick = vec!["https://kick.com/gamma".to_owned()];
        let mut viewers = BTreeMap::from([(twitch[0].clone(), 10)]);
        page.update_catalog(&twitch, &kick, &viewers, true);
        window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None,false); let q = l.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300),move || q.quit()); l.run(); };
        wait();
        let first = page.selection_buttons.borrow()[0].1.clone();
        assert!(first.grab_focus()); wait();
        assert!(first.has_focus(), "fixture must start with real keyboard focus");
        viewers.insert(twitch[0].clone(), 25);
        page.update_catalog(&twitch, &kick, &viewers, true); wait();
        assert_eq!(page.selection_buttons.borrow()[0].1, first, "audience update must keep the button");
        assert!(first.has_focus(), "audience update must keep keyboard focus");
        let actions = first.parent().unwrap().last_child().unwrap();
        let metric = actions.first_child().unwrap();
        let value = metric.last_child().unwrap().downcast::<gtk::Label>().unwrap();
        assert_eq!(value.text(), "25");
        page.update_catalog(&twitch, &kick, &viewers, false); wait();
        assert_eq!(page.selection_buttons.borrow()[0].1, first, "freshness metadata must not replace a row");
        assert!(first.has_focus());
        page.update_catalog(&twitch, &kick, &viewers, true); wait();
        assert_eq!(page.selection_buttons.borrow()[0].1, first);
        assert!(first.has_focus());
        viewers.remove(&twitch[0]); viewers.insert(twitch[1].clone(), 0);
        page.update_catalog(&twitch, &kick, &viewers, true); wait();
        assert_eq!(page.selection_buttons.borrow()[0].1, first);
        assert!(first.has_focus());
        assert!(!metric.is_visible(), "missing count hides only its audience");
        let second = page.selection_buttons.borrow()[1].1.clone();
        let second_actions = second.parent().unwrap().last_child().unwrap();
        assert!(second_actions.first_child().unwrap().is_visible());
        assert_eq!(second_actions.first_child().unwrap().last_child().unwrap().downcast::<gtk::Label>().unwrap().text(), "0");
        page.update_catalog(&[twitch[1].clone(), twitch[0].clone()], &kick, &viewers, true);
        assert_ne!(page.selection_buttons.borrow()[0].1, first, "order change replaces the rows");
        let before_filter = page.selection_buttons.borrow()[0].1.clone();
        page.tabs[1].emit_clicked();
        assert_ne!(page.selection_buttons.borrow()[0].1, before_filter, "group change replaces rows");
        let before_account = page.selection_buttons.borrow()[0].1.clone();
        page.select_account(2);
        assert!(!before_account.is_ancestor(&page.list), "account change detaches old rows");
        window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn expired_catalog_preserves_manual_channel_and_selection() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.input.set_text("https://kick.com/manual");
        page.add();
        page.tabs[2].emit_clicked();
        let manual = page.selection_buttons.borrow().iter().find(|(channel, _)| channel.name == "manual").unwrap().1.clone();
        manual.emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "manual");
        page.update_catalog(&[], &[], &BTreeMap::new(), false);
        assert!(page.catalog.borrow().is_empty(), "expired catalog must be removed");
        assert!(page.manual.borrow()[0].iter().any(|channel| channel.name == "manual"));
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "manual");
        assert!(page.selection_buttons.borrow().iter().any(|(channel, _)| channel.name == "manual"));
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a private GTK display"]
    fn expired_catalog_does_not_cancel_user_selected_partner() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-expire-selection-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let window = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        window.present();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !page.root.is_mapped() && std::time::Instant::now() < end { gtk::glib::MainContext::default().iteration(false); std::thread::sleep(std::time::Duration::from_millis(5)); }
        assert!(page.root.is_mapped());
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "alpha");
        let (player, chat) = { let media = page.media.borrow(); let (_, media) = media.as_ref().unwrap(); (media.player.clone(), media.chat.clone()) };
        page.update_catalog(&[], &[], &BTreeMap::new(), false);
        assert!(page.catalog.borrow().is_empty(), "expired row must disappear");
        assert_eq!(page.selected.borrow().as_ref().map(|channel| channel.name.as_str()), Some("alpha"), "the user's selection must survive expiry");
        {
            let media = page.media.borrow();
            let (_, media) = media.as_ref().unwrap();
            assert_eq!(media.player, player, "expiry must not replace the video");
            assert_eq!(media.chat, chat, "expiry must not replace the chat");
        }
        window.close();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn official_menu_fixture_confirms_only_visible_unique_owned_account() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-menu-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        let wait = |ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(6);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "timed out waiting for fixture");
        };
        wait(&|| page.root.is_mapped());
        for (platform, origin, menu, expected) in [
            (Platform::Twitch, "https://www.twitch.tv/", "<header><button data-a-target='user-menu-toggle' aria-expanded='true' aria-controls='ownmenu'>Menu</button></header><div id='ownmenu' role='menu'><a data-a-target='user-menu-profile' href='/viewer_one'>Channel</a><button>Log Out</button></div>", "viewer_one"),
            (Platform::Kick, "https://kick.com/", "<header><button data-testid='dropdown-trigger' aria-expanded='true' aria-controls='ownmenu'>Menu</button></header><div id='ownmenu' role='menu'><a href='/viewer-two'>View your channel</a><button>Log out</button></div>", "viewer-two"),
        ] {
            page.login_controls[platform.index()].emit_clicked();
            let window = page.login_window.borrow().as_ref().unwrap().clone();
            let view = window.child().unwrap().downcast::<webkit6::WebView>().unwrap();
            view.load_html("<title>fixture-anonymous</title><a href='/other'>Other</a>", Some(origin));
            wait(&|| view.title().as_deref() == Some("fixture-anonymous") && !view.is_loading());
            let quiet = gtk::glib::MainLoop::new(None, false);
            let quit = quiet.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(2300), move || quit.quit());
            quiet.run();
            assert!(page.login_window.borrow().is_some());
            assert!(!page.login_controls[platform.index()].has_css_class("connected"));
            let foreign = match platform {
                Platform::Twitch => "<header><button data-a-target='user-menu-toggle' aria-expanded='true' aria-controls='ownmenu'>Menu</button></header><div id='ownmenu' role='menu'><a data-a-target='user-menu-profile' href='/other'>Channel</a></div><button>Log Out</button>",
                Platform::Kick => "<header><button data-testid='dropdown-trigger' aria-expanded='true' aria-controls='ownmenu'>Menu</button></header><div id='ownmenu' role='menu'><a href='/other'>View your channel</a></div><button>Log out</button>",
            };
            view.load_html(&format!("<title>fixture-foreign</title>{foreign}"), Some(origin));
            wait(&|| view.title().as_deref() == Some("fixture-foreign") && !view.is_loading());
            let quiet = gtk::glib::MainLoop::new(None, false);
            let quit = quiet.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit());
            quiet.run();
            assert!(page.login_window.borrow().is_some(), "logout outside menu cannot confirm a channel");
            assert!(!page.login_controls[platform.index()].has_css_class("connected"));
            view.load_html(&format!("<title>fixture-ambiguous</title>{menu}<div role='menu'><button>Log Out</button></div>"), Some(origin));
            wait(&|| view.title().as_deref() == Some("fixture-ambiguous") && !view.is_loading());
            let quiet = gtk::glib::MainLoop::new(None, false);
            let quit = quiet.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit());
            quiet.run();
            assert!(page.login_window.borrow().is_some(), "multiple account menus cannot confirm identity");
            let cross_origin = match platform {
                Platform::Twitch => "<header><button data-a-target='user-menu-toggle' aria-expanded='true' aria-controls='ownmenu'>Menu</button></header><div id='ownmenu' role='menu'><a data-a-target='user-menu-profile' href='https://other.invalid/viewer'>Channel</a><button>Log Out</button></div>",
                Platform::Kick => "<header><button data-testid='dropdown-trigger' aria-expanded='true' aria-controls='ownmenu'>Menu</button></header><div id='ownmenu' role='menu'><a href='https://other.invalid/viewer'>View your channel</a><button>Log out</button></div>",
            };
            view.load_html(&format!("<title>fixture-cross-origin</title>{cross_origin}"), Some(origin));
            wait(&|| view.title().as_deref() == Some("fixture-cross-origin") && !view.is_loading());
            let quiet = gtk::glib::MainLoop::new(None, false);
            let quit = quiet.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit());
            quiet.run();
            assert!(page.login_window.borrow().is_some(), "foreign origin cannot confirm identity");
            let unlinked = match platform {
                Platform::Twitch => "<header><button data-a-target='user-menu-toggle' aria-expanded='false' aria-controls='ownmenu'>Menu</button></header><div id='othermenu' role='menu'><a data-a-target='user-menu-profile' href='/other'>Channel</a><button>Log Out</button></div>",
                Platform::Kick => "<header><button data-testid='dropdown-trigger' aria-expanded='false' aria-controls='ownmenu'>Menu</button></header><div id='othermenu' role='menu'><a href='/other'>View your channel</a><button>Log out</button></div>",
            };
            view.load_html(&format!("<title>fixture-unlinked</title>{unlinked}"), Some(origin));
            wait(&|| view.title().as_deref() == Some("fixture-unlinked") && !view.is_loading());
            let quiet = gtk::glib::MainLoop::new(None, false);
            let quit = quiet.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit());
            quiet.run();
            assert!(page.login_window.borrow().is_some(), "unrelated menu must not confirm identity");
            view.load_html(&format!("<title>fixture-menu</title>{menu}"), Some(origin));
            wait(&|| page.login_window.borrow().is_none());
            assert!(page.login_controls[platform.index()].has_css_class("connected"));
            assert_eq!(page.login_controls[platform.index()].tooltip_text().as_deref(), Some(format!("{} conectada como {expected}", platform.title()).as_str()));
        }
        main.close();
        drop(page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn login_confirmation_refreshes_only_current_platform_media() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-login-refresh-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        let wait = |ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(6);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "timed out waiting for fixture");
        };
        wait(&|| page.root.is_mapped());
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let (player, chat) = { let slot = page.media.borrow(); let media = &slot.as_ref().unwrap().1; (media.player.clone(), media.chat.clone()) };
        let video_starts = Rc::new(Cell::new(0));
        let chat_starts = Rc::new(Cell::new(0));
        player.connect_load_changed({ let starts = video_starts.clone(); move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); } });
        chat.connect_load_changed({ let starts = chat_starts.clone(); move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); } });
        for platform in Platform::ALL {
            player.load_html("<title>fixture-video</title>", Some("http://localhost/"));
            chat.load_html("<title>fixture-chat</title>", Some("http://localhost/"));
            wait(&|| player.title().as_deref() == Some("fixture-video") && chat.title().as_deref() == Some("fixture-chat") && !player.is_loading() && !chat.is_loading());
            player.set_visible(true); chat.set_visible(true);
            page.set_video_hidden(true);
            page.login_controls[platform.index()].emit_clicked();
            let window = page.login_window.borrow().as_ref().unwrap().clone();
            let view = window.child().unwrap().downcast::<webkit6::WebView>().unwrap();
            let origin = if platform == Platform::Twitch { "https://www.twitch.tv/" } else { "https://kick.com/" };
            view.load_html("<title>fixture-login</title>", Some(origin));
            wait(&|| view.title().as_deref() == Some("fixture-login") && !view.is_loading() && view.is_mapped());
            let before = (video_starts.get(), chat_starts.get());
            assert!(page.confirm_login_identity(1, platform, &window, &view, page.login_generation.get(), "fixture_name"));
            if platform == Platform::Twitch {
                wait(&|| video_starts.get() > before.0 && chat_starts.get() > before.1);
                assert_eq!((video_starts.get(), chat_starts.get()), (before.0 + 1, before.1 + 1));
            } else {
                let quiet = gtk::glib::MainLoop::new(None, false);
                let quit = quiet.clone();
                gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || quit.quit());
                quiet.run();
                assert_eq!((video_starts.get(), chat_starts.get()), before, "other platform must not refresh current video or chat");
            }
            assert!(page.video_cover.is_visible());
            assert_eq!(page.selected.borrow().as_ref().unwrap().name, "alpha");
            let slot = page.media.borrow();
            let media = &slot.as_ref().unwrap().1;
            assert_eq!(media.player, player); assert_eq!(media.chat, chat);
        }
        main.close(); drop(page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    const TWITCH_LOGIN_PROBE: &str = r#"(()=>{const v=e=>!!e&&e.getClientRects().length>0&&getComputedStyle(e).visibility==='visible';const t=document.querySelector('button[data-a-target="user-menu-toggle"]');const p=document.querySelector('a[data-a-target="user-menu-profile"]');return JSON.stringify([!!t,v(t),!!p,v(p),!!t?.querySelector('img[alt]')])})()"#;
    #[cfg(feature = "lives-media")]
    const KICK_LOGIN_PROBE: &str = r#"(()=>{const v=e=>!!e&&e.getClientRects().length>0&&getComputedStyle(e).visibility==='visible';const t=document.querySelector('[data-testid="dropdown-trigger"]');const p=document.querySelector('a[href="/settings/profile"]');return JSON.stringify([!!t,v(t),!!p,v(p),!!t?.querySelector('img[alt]')])})()"#;

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn fixture_login_confirmation_is_scoped_and_closes_owned_window() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-login-contract-{}", std::process::id()));
        let account = Rc::new(Cell::new(1));
        let page = build(account.clone(), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        let wait = |name: &str, ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(7);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture timeout: {name}");
        };
        wait("mapped", &|| page.root.is_mapped());
        for (platform, fixture_name) in [(Platform::Twitch, "viewer_one"), (Platform::Kick, "viewer-two")] {
            page.login_controls[platform.index()].emit_clicked();
            let window = page.login_window.borrow().as_ref().unwrap().clone();
            let view = window.child().unwrap().downcast::<webkit6::WebView>().unwrap();
            let origin = match platform { Platform::Twitch => "https://www.twitch.tv/", Platform::Kick => "https://kick.com/" };
            view.load_html("<html><title>fixture anonymous</title></html>", Some(origin));
            wait("anonymous", &|| view.title().as_deref() == Some("fixture anonymous") && !view.is_loading());
            let old_generation = page.login_generation.get();
            let sibling = Media::new_view(&view.network_session().unwrap());
            sibling.load_html("<title>other view</title>", Some(origin));
            wait("sibling", &|| sibling.title().as_deref() == Some("other view") && !sibling.is_loading());
            assert!(!page.confirm_login_identity(1, platform, &window, &view, old_generation, ""));
            assert!(!page.confirm_login_identity(2, platform, &window, &view, old_generation, fixture_name));
            assert!(!page.confirm_login_identity(1, platform, &window, &view, old_generation, "bad/name"));
            assert!(!page.confirm_login_identity(1, platform, &window, &sibling, old_generation, fixture_name), "another view cannot confirm");
            let wrong_platform = if platform == Platform::Twitch { Platform::Kick } else { Platform::Twitch };
            assert!(!page.confirm_login_identity(1, wrong_platform, &window, &view, old_generation, fixture_name));
            assert!(page.login_window.borrow().is_some());
            assert!(!page.login_controls[platform.index()].has_css_class("connected"));
            let markers = match platform {
                Platform::Twitch => "<button data-a-target='user-menu-toggle'><img alt='fixture'></button><a data-a-target='user-menu-profile'>fixture</a>",
                Platform::Kick => "<button data-testid='dropdown-trigger'><img alt='fixture'></button><a href='/settings/profile'>fixture</a>",
            };
            let html = format!("<html><title>fixture authenticated</title>{markers}<div data-fixture-own-name>{fixture_name}</div></html>");
            view.load_html(&html, Some(origin));
            wait("authenticated fixture", &|| view.title().as_deref() == Some("fixture authenticated") && !view.is_loading());
            assert!(!page.confirm_login_identity(1, platform, &window, &view, old_generation, fixture_name), "old document cannot confirm a new document");
            let generation = page.login_generation.get();
            let marker_result = Rc::new(RefCell::new(None::<Vec<bool>>));
            let marker_done = marker_result.clone();
            let probe = match platform { Platform::Twitch => TWITCH_LOGIN_PROBE, Platform::Kick => KICK_LOGIN_PROBE };
            view.evaluate_javascript(probe, Some("pokehub-login-probe"), None, gtk::gio::Cancellable::NONE, move |value| {
                if let Ok(value) = value { marker_done.replace(serde_json::from_str(&value.to_str()).ok()); }
            });
            wait("marker probe", &|| marker_result.borrow().is_some());
            assert_eq!(marker_result.borrow().as_deref(), Some([true, true, true, true, true].as_slice()));
            let done = Rc::new(Cell::new(false));
            let result = Rc::new(Cell::new(false));
            let expected_page = Rc::downgrade(&page);
            let expected_window = window.downgrade();
            let expected_view = view.downgrade();
            let done2 = done.clone();
            let result2 = result.clone();
            view.evaluate_javascript("document.querySelector('[data-fixture-own-name]')?.textContent || ''", Some("pokehub-fixture-login"), None, gtk::gio::Cancellable::NONE, move |value| {
                if let (Some(page), Some(window), Some(view), Ok(value)) = (expected_page.upgrade(), expected_window.upgrade(), expected_view.upgrade(), value) {
                    result2.set(page.confirm_login_identity(1, platform, &window, &view, generation, &value.to_str()));
                }
                done2.set(true);
            });
            wait("fixture signal", &|| done.get());
            assert!(result.get(), "valid synthetic signal must close the owned window");
            assert!(page.login_window.borrow().is_none());
            assert!(!window.is_visible());
            assert!(page.login_controls[platform.index()].has_css_class("connected"));
            assert_eq!(page.login_controls[platform.index()].tooltip_text().as_deref(), Some(format!("{} conectada como {fixture_name}", platform.title()).as_str()));
            assert!(!page.confirm_login_identity(1, platform, &window, &view, generation, fixture_name), "late result must not reuse a closed window");
        }
        page.select_account(2);
        assert!(!page.login_controls[0].has_css_class("connected"));
        assert!(!page.login_controls[1].has_css_class("connected"));
        let surface = gtk::Window::new();
        page.set_login_surface(&surface);
        page.login_controls[0].emit_clicked();
        let view_for = |window: &gtk::Window| {
            window.child().unwrap().first_child().unwrap().last_child().unwrap().downcast::<webkit6::WebView>().unwrap()
        };
        let old_view = view_for(&surface);
        assert!(page.is_current_login_view(&surface, &old_view));
        page.login_controls[0].emit_clicked();
        let view = view_for(&surface);
        let generation = page.login_generation.get();
        assert!(!page.is_current_login_view(&surface, &old_view));
        assert!(page.is_current_login_view(&surface, &view));
        view.load_uri("http://localhost/blocked-login-destination");
        let toast = surface.child().unwrap().last_child().unwrap();
        wait("login toast", &|| toast.is_visible() && toast.is_mapped());
        assert!(toast.has_css_class("hub-error-toast"));
        main.set_child(gtk::Widget::NONE);
        wait("unmapped", &|| !page.root.is_mapped());
        assert!(!surface.is_visible());
        assert!(page.login_window.borrow().is_none());
        assert_ne!(page.login_generation.get(), generation);
        assert!(!page.confirm_login_identity(2, Platform::Twitch, &surface, &view, generation, "viewer_one"));
        surface.close();
        main.close();
        drop(page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn selected_kick_chat_reflects_visible_own_points() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-kick-balance-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let window = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        window.present();
        let wait = |name: &str, ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture timed out: {name}");
        };
        wait("mapped", &|| page.root.is_mapped());
        page.set_catalog(&[], &["https://kick.com/alpha".into(), "https://kick.com/beta".into()], true);
        page.tabs[2].emit_clicked();
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let chat = page.media.borrow().as_ref().unwrap().1.chat.clone();
        chat.load_html("<title>kick</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'>300</span></button><button>500</button>", Some("https://kick.com/popout/alpha/chat"));
        wait("Kick 300", &|| page.balance_rows.borrow()[0].0.text() == "300");
        assert_eq!(page.balance_rows.borrow()[1].0.text(), "—");
        chat.load_html("<title>zero</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'>0</span></button><button>500</button>", Some("https://kick.com/popout/alpha/chat"));
        wait("Kick zero", &|| page.balance_rows.borrow()[0].0.text() == "0");
        chat.load_html("<title>old</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'>777</span></button>", Some("https://kick.com/popout/alpha/chat"));
        wait("old document", &|| chat.title().as_deref() == Some("old") && !chat.is_loading());
        page.chat_balance_test_hold.set(true);
        wait("old JS response", &|| page.chat_balance_test_delivery.borrow().is_some());
        assert_eq!(page.chat_balance_test_value.get(), Some(777));
        page.selected.borrow_mut().take();
        page.update_media(None, false);
        page.selection_buttons.borrow()[1].1.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        page.chat_balance_test_delivery.borrow_mut().take().unwrap()();
        assert!(page.balance_rows.borrow().iter().all(|(inline, _)| inline.text() == "—"), "stale Kick response must not reach beta");
        chat.load_html("<title>beta</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'>55</span></button>", Some("https://kick.com/popout/beta/chat"));
        wait("Kick beta 55", &|| page.balance_rows.borrow()[1].0.text() == "55");
        chat.terminate_web_process();
        wait("chat hidden after renderer exit", &|| !chat.is_visible());
        assert_eq!(page.balance_rows.borrow()[1].0.text(), "—", "a failed chat cannot supply a current balance");
        chat.set_visible(true);
        chat.load_html("<title>missing</title><button data-testid='channel-points-button'>500</button>", Some("https://kick.com/popout/beta/chat"));
        wait("missing document", &|| chat.title().as_deref() == Some("missing") && !chat.is_loading());
        let quiet = |ms| {
            let loop_ = gtk::glib::MainLoop::new(None, false);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || quit.quit()); loop_.run();
        };
        quiet(1300);
        assert_eq!(page.balance_rows.borrow()[1].0.text(), "—", "cost alone is not balance");
        chat.load_html("<title>ambiguous</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'>1</span></button><button data-testid='channel-points-button'><span data-testid='channel-points-value'>2</span></button>", Some("https://kick.com/popout/beta/chat"));
        wait("ambiguous document", &|| chat.title().as_deref() == Some("ambiguous") && !chat.is_loading());
        quiet(1300);
        assert_eq!(page.balance_rows.borrow()[1].0.text(), "—", "multiple buttons are ambiguous");
        chat.load_html("<title>foreign</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'>888</span></button>", Some("https://kick.com/popout/alpha/chat"));
        wait("foreign document", &|| chat.title().as_deref() == Some("foreign") && !chat.is_loading());
        quiet(1300);
        assert_eq!(page.balance_rows.borrow()[1].0.text(), "—", "another channel URL must not supply beta");
        chat.load_html("<title>old account</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'>444</span></button>", Some("https://kick.com/popout/beta/chat"));
        wait("old account document", &|| chat.title().as_deref() == Some("old account") && !chat.is_loading());
        page.chat_balance_test_hold.set(true);
        wait("old account response", &|| page.chat_balance_test_delivery.borrow().is_some());
        assert_eq!(page.chat_balance_test_value.get(), Some(444));
        page.select_account(2);
        page.chat_balance_test_delivery.borrow_mut().take().unwrap()();
        assert!(page.chat_balance.borrow().is_none(), "account switch clears balance");
        eprintln!("fixture Kick 300/0/beta 55; stale, absent, ambiguous, foreign and account switch rejected");
        window.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn reused_chat_tracks_new_twitch_channel() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-rebind-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let window = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        window.present();
        let wait = |name: &str, ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture timed out: {name}");
        };
        wait("mapped", &|| page.root.is_mapped());
        page.set_catalog(&["https://www.twitch.tv/alpha".into(), "https://www.twitch.tv/beta".into()], &["https://kick.com/kappa".into()], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let chat = page.media.borrow().as_ref().unwrap().1.chat.clone();
        chat.load_html("<title>alpha</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>300</span></div>", Some("https://www.twitch.tv/popout/alpha/chat"));
        wait("alpha 300", &|| page.balance_rows.borrow()[0].0.text() == "300");
        page.selected.borrow_mut().take();
        page.update_media(None, false);
        page.selection_buttons.borrow()[1].1.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat, "same WebView");
        chat.load_html("<title>beta</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>700</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        wait("beta document", &|| chat.title().as_deref() == Some("beta") && !chat.is_loading());
        wait("beta 700", &|| page.balance_rows.borrow()[1].0.text() == "700");
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "—");
        let compact = page.balance_rows.borrow()[1].1.clone();
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit()); quiet.run();
        assert_eq!(page.balance_rows.borrow()[1].1, compact, "unchanged sample must not rebuild the compact row");
        eprintln!("fixture A=300 B=700 same WebView; unchanged row preserved");
        chat.load_html("<title>late</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>777</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        wait("late document", &|| chat.title().as_deref() == Some("late") && !chat.is_loading());
        page.chat_balance_test_hold.set(true);
        wait("actual JS response held", &|| page.chat_balance_test_delivery.borrow().is_some());
        assert_eq!(page.chat_balance_test_value.get(), Some(777), "must hold the real old WebKit response");
        page.selected.borrow_mut().take();
        page.update_media(None, false);
        page.tabs[2].emit_clicked();
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let delayed = page.chat_balance_test_delivery.borrow_mut().take().unwrap();
        delayed();
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "—", "old JS callback must not paint Kick");
        eprintln!("fixture old WebKit result 777 rejected after switching to Kick");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat, "Twitch to Kick must reuse the chat");
        chat.load_html("<title>kick</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>999</span></div>", Some("https://kick.com/popout/kappa/chat"));
        wait("Kick document", &|| chat.title().as_deref() == Some("kick") && !chat.is_loading());
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit()); quiet.run();
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "—");
        page.selected.borrow_mut().take();
        page.update_media(None, false);
        page.tabs[1].emit_clicked();
        page.selection_buttons.borrow()[0].1.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat, "Kick to Twitch must reuse the chat");
        chat.load_html("<title>return</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>900</span></div>", Some("https://www.twitch.tv/popout/alpha/chat"));
        wait("return 900", &|| page.balance_rows.borrow()[0].0.text() == "900");
        eprintln!("fixture Twitch to Kick to Twitch=900 same WebView");
        page.select_account(2);
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &["https://kick.com/kappa".into()], true);
        page.tabs[2].emit_clicked();
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let first_kick = page.media.borrow().as_ref().unwrap().1.chat.clone();
        page.selected.borrow_mut().take();
        page.update_media(None, false);
        page.tabs[1].emit_clicked();
        page.selection_buttons.borrow()[0].1.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, first_kick, "initial Kick to Twitch must reuse the chat");
        first_kick.load_html("<title>new account</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>500</span></div>", Some("https://www.twitch.tv/popout/alpha/chat"));
        wait("initial Kick to Twitch 500", &|| page.balance_rows.borrow()[0].0.text() == "500");
        eprintln!("fixture initial Kick to Twitch=500 same WebView and new account");
        window.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    fn chat_balance_parser_rejects_ambiguous_or_abbreviated_values() {
        for (raw, expected) in [("0", Some(0)), ("300", Some(300)), ("1.234", Some(1234)), ("1,234", Some(1234)),
            ("1.2k", None), ("1,2 mil", None), ("1,23", None), ("1.234,00", None), ("300 pts", None), ("", None),
            ("18446744073709551616", None)] { assert_eq!(parse_chat_balance(raw), expected, "{raw}"); }
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    fn site_check_records_only_fixed_messages() {
        let dir = std::env::temp_dir().join(format!("pokehub-site-check-{}", std::process::id()));
        crate::private_dir(&dir).unwrap();
        let seen = RefCell::new(std::collections::BTreeSet::new());
        for value in ["fixture-private", "#value", "#detected", "#value", "#bad-private"] {
            record_site_check(Some(&dir), &seen, "lives.saldo.sinal", value);
        }
        let entries = crate::chrome_activity::recent(&dir).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|entry| entry.account.is_none() && !entry.message.contains("private")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn selected_twitch_chat_reflects_only_its_channel_points() {
        gtk::init().unwrap();
        let css = gtk::CssProvider::new();
        css.load_from_data(STYLE);
        gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let dir = std::env::temp_dir().join(format!("pokehub-balance-{}", std::process::id()));
        let account = Rc::new(Cell::new(1));
        let page = build(account.clone(), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let width: i32 = std::env::var("POKEHUB_BALANCE_WIDTH").unwrap_or_else(|_| "1440".into()).parse().unwrap();
        let window = gtk::Window::builder().default_width(width).default_height(900).child(&page.root).build();
        window.present();
        let wait = |ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(6);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "balance fixture timed out");
        };
        wait(&|| page.root.is_mapped());
        wait(&|| page.root.width() == width);
        page.set_catalog(&["https://www.twitch.tv/alpha".into(), "https://www.twitch.tv/beta".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let chat = page.media.borrow().as_ref().unwrap().1.chat.clone();
        chat.load_html("<title>fixture</title><div class='community-points-summary'><span data-test-selector='bits-balance-string'>0</span><span data-test-selector='copo-balance-string'><span>300</span><span hidden>400</span></span></div><button>500</button>", Some("https://www.twitch.tv/popout/alpha/chat?darkpopout"));
        wait(&|| chat.title().as_deref() == Some("fixture") && !chat.is_loading());
        wait(&|| page.balance_rows.borrow()[0].0.text() == "300");
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "300");
        assert_eq!(page.balance_rows.borrow()[1].0.text(), "—");
        let (inline, compact) = page.balance_rows.borrow()[0].clone();
        assert_eq!(inline.is_visible(), width == 1440);
        assert_eq!(compact.is_visible(), width == 1024);
        let coin = inline.prev_sibling().expect("desktop balance has a coin before its value");
        assert!(coin.is::<gtk::DrawingArea>());
        assert_eq!(coin.is_visible(), width == 1440);
        let unknown = page.balance_rows.borrow()[1].0.clone();
        assert!(!unknown.prev_sibling().unwrap().is_visible(), "unknown has no coin");
        let capture = |state: &str| {
            if let Some(dir) = std::env::var_os("POKEHUB_LIVES_CAPTURE_DIR") {
                let paint = gtk::glib::MainLoop::new(None, false);
                let quit = paint.clone();
                gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || quit.quit());
                paint.run();
                let snapshot = gtk::Snapshot::new();
                window.snapshot_child(&page.root, &snapshot);
                window.renderer().unwrap().render_texture(&snapshot.to_node().unwrap(), None)
                    .save_to_png(std::path::Path::new(&dir).join(format!("coin-{width}-{state}.png"))).unwrap();
            }
        };
        let group = inline.parent().unwrap().parent().unwrap();
        if width == 1440 {
            let row = group.parent().unwrap();
            let bounds = group.compute_bounds(&row).unwrap();
            let actions = group.next_sibling().unwrap().compute_bounds(&row).unwrap();
            assert!(bounds.x() + bounds.width() <= actions.x(), "balance must not overlap actions");
        }
        capture("available-and-unknown");
        let before = if width == 1440 { group.compute_bounds(&page.list) } else { None };
        if width == 1440 {
            let before = before.unwrap();
            let unknown_group = unknown.parent().unwrap().parent().unwrap();
            let unknown_bounds = unknown_group.compute_bounds(&page.list).unwrap();
            assert_eq!((before.x(), before.width()), (unknown_bounds.x(), unknown_bounds.width()));
        }
        let compact_text = |strip: &gtk::Overlay| strip.last_child().unwrap().last_child().unwrap().last_child().unwrap().downcast::<gtk::Label>().unwrap().text();
        assert_eq!(compact_text(&compact), "300 pts");
        chat.load_html("<title>zero</title><div class='community-points-summary'><span data-test-selector='bits-balance-string'>300</span><span data-test-selector='copo-balance-string'>0</span></div>", Some("https://www.twitch.tv/popout/alpha/chat?darkpopout"));
        wait(&|| chat.title().as_deref() == Some("zero") && !chat.is_loading());
        wait(&|| page.balance_rows.borrow()[0].0.text() == "0");
        assert_eq!(compact_text(&page.balance_rows.borrow()[0].1), "0 pts");
        assert_eq!(coin.is_visible(), width == 1440, "zero is a known balance");
        capture("zero");
        if width == 1440 {
            let after = group.compute_bounds(&page.list).unwrap();
            let before = before.unwrap();
            assert_eq!((before.x(), before.width()), (after.x(), after.width()), "zero does not move the balance column");
        }
        let old_revision = page.chat_balance_revision.get();
        let old_uri = chat.uri().unwrap();
        let alpha = Channel::named(Platform::Twitch, "alpha").unwrap();
        chat.load_html("<title>abbreviated</title><div class='community-points-summary'><span data-test-selector='bits-balance-string'>0</span><span data-test-selector='copo-balance-string'>1.2k</span></div><button>500</button>", Some("https://www.twitch.tv/popout/alpha/chat?darkpopout"));
        wait(&|| chat.title().as_deref() == Some("abbreviated") && !chat.is_loading());
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "—");
        page.apply_chat_balance(1, &alpha, &chat, old_revision, &old_uri, Some(300));
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "—", "old document callback must be rejected");
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit()); quiet.run();
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "—", "abbreviated value is unknown");
        chat.load_html("<title>missing</title><div class='community-points-summary'><span data-test-selector='bits-balance-string'>0</span><button>500</button></div>", Some("https://www.twitch.tv/popout/alpha/chat?darkpopout"));
        wait(&|| chat.title().as_deref() == Some("missing") && !chat.is_loading());
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit()); quiet.run();
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "—", "bits and reward costs are not balance");
        chat.load_html("<title>ambiguous</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>300</span><span data-test-selector='copo-balance-string'>0</span></div>", Some("https://www.twitch.tv/popout/alpha/chat?darkpopout"));
        wait(&|| chat.title().as_deref() == Some("ambiguous") && !chat.is_loading());
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit()); quiet.run();
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "—", "ambiguous counters are unknown");
        chat.load_html("<title>foreign</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>300</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        wait(&|| chat.title().as_deref() == Some("foreign") && !chat.is_loading());
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit()); quiet.run();
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "—", "other channel URL cannot supply selected balance");
        page.selection_buttons.borrow()[1].1.emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "beta");
        page.apply_chat_balance(1, &alpha, &chat, old_revision, &old_uri, Some(300));
        assert!(page.balance_rows.borrow().iter().all(|(inline, _)| inline.text() == "—"));
        page.select_account(2);
        page.apply_chat_balance(1, &alpha, &chat, old_revision, &old_uri, Some(300));
        assert!(page.chat_balance.borrow().is_none(), "late result from another account must be discarded");
        window.close(); drop(page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn login_buttons_open_fixed_official_urls_for_selected_account() {
        gtk::init().unwrap();
        let temp = std::env::temp_dir().join(format!("pokehub-owned-login-{}", std::process::id()));
        let account = Rc::new(Cell::new(1));
        let opened = Rc::new(RefCell::new(Vec::<(u8, String)>::new()));
        let calls = opened.clone();
        let page = build(account.clone(), Rc::new(move |seat, url, _| calls.borrow_mut().push((seat, url))), None);
        page.enable_media(&temp.join("automacao"));
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        let wait = |ready: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !ready() && std::time::Instant::now() < deadline {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready());
        };
        wait(&|| page.root.is_mapped());
        page.login_controls[0].emit_clicked();
        assert!(opened.borrow().is_empty());
        let first = page.login_window.borrow().as_ref().unwrap().clone();
        let view = first.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        assert_eq!(view.uri().as_deref(), Some("https://www.twitch.tv/login"));
        let session = view.network_session().unwrap();
        assert!(page.selected.borrow().is_none());
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let (player, chat) = { let slot = page.media.borrow(); let media = &slot.as_ref().unwrap().1; (media.player.clone(), media.chat.clone()) };
        assert_eq!(player.network_session().as_ref(), Some(&session));
        assert_eq!(chat.network_session().as_ref(), Some(&session));
        page.login_controls[1].emit_clicked();
        let second = page.login_window.borrow().as_ref().unwrap().clone();
        let second_view = second.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        assert_eq!(second_view.uri().as_deref(), Some("https://kick.com/"));
        assert_eq!(second_view.network_session().as_ref(), Some(&session));
        assert!(!first.is_visible());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        second.close();
        assert!(page.login_window.borrow().is_none());
        assert!(!page.login_controls[0].has_css_class("connected"));
        assert!(!page.login_controls[1].has_css_class("connected"));
        account.set(2); page.login_controls[0].emit_clicked();
        assert!(page.login_window.borrow().is_none(), "stale account must not open a window");
        account.set(1); assert!(page.select_account(2));
        page.login_controls[1].emit_clicked();
        let other = page.login_window.borrow().as_ref().unwrap().clone();
        let other_session = other.child().unwrap().downcast::<webkit6::WebView>().unwrap().network_session().unwrap();
        assert_ne!(other_session, session, "different accounts must never share the session object");
        let late_error = gtk::glib::Error::new(webkit6::NetworkError::Transport, "fixture late failure");
        second_view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &"https://kick.com/login", &late_error]);
        assert!(!page.error.root.is_visible(), "an old window must not report errors in the new account");
        assert_eq!(page.login_window.borrow().as_ref(), Some(&other));
        page.select_account(1);
        assert!(page.login_window.borrow().is_none(), "account change closes only its owned login");
        page.login_controls[0].emit_clicked();
        let returned = page.login_window.borrow().as_ref().unwrap().clone();
        let returned_view = returned.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        assert_eq!(returned_view.network_session().as_ref(), Some(&session), "returning to A must reuse its session object");
        page.reset(1);
        assert!(page.login_window.borrow().is_none());
        page.login_controls[0].emit_clicked();
        let reopened = page.login_window.borrow().as_ref().unwrap().clone();
        let reopened_view = reopened.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        assert_eq!(reopened_view.network_session().as_ref(), Some(&session), "a game reset must not create a second session for the same persistent profile");
        page.close_login();
        main.close();
        drop(page);
        let _ = std::fs::remove_dir_all(temp);
    }

    #[test]
    #[ignore = "requires an isolated GTK display"]
    fn f26_header_and_balances_for_capture() {
        gtk::init().unwrap();
        let css = gtk::CssProvider::new();
        css.load_from_data(STYLE);
        gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let twitch = ["https://www.twitch.tv/treinador_live".to_owned(), "https://www.twitch.tv/canal_parceiro".to_owned()];
        let kick = ["https://kick.com/rota-verde".into()];
        let viewers = BTreeMap::from([(twitch[0].clone(), 1_248), (twitch[1].clone(), 92)]);
        page.update_catalog(&twitch, &kick, &viewers, true);
        let width: i32 = std::env::var("POKEHUB_FIXTURE_WIDTH").unwrap().parse().unwrap();
        let window = gtk::Window::builder().default_width(width).default_height(900).child(&page.root).build();
        window.present();
        let paint = || {
            let loop_ = gtk::glib::MainLoop::new(None, false);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || quit.quit());
            loop_.run();
        };
        let capture = |state: &str| {
            if let Some(dir) = std::env::var_os("POKEHUB_LIVES_CAPTURE_DIR") {
                let snapshot = gtk::Snapshot::new();
                window.snapshot_child(&page.root, &snapshot);
                let node = snapshot.to_node().unwrap();
                window.renderer().unwrap().render_texture(&node, None)
                    .save_to_png(std::path::Path::new(&dir).join(format!("f26-{width}-{state}.png"))).unwrap();
            }
        };
        paint();
        assert_eq!(page.root.width(), width);
        let (inline, compact) = page.balance_rows.borrow()[0].clone();
        if width == 1024 { assert!(!inline.is_visible() && compact.is_visible()); }
        if width == 1440 {
            assert!(inline.is_visible() && !compact.is_visible());
            let rows = page.balance_rows.borrow();
            let column_x = |i: usize| rows[i].0.compute_bounds(&page.list).unwrap().x();
            assert_eq!(column_x(0), column_x(1), "balance column must align across audience sizes");
        }
        assert_eq!(page.auto_state.text(), "Desligado");
        let auto_width = page.auto.width();
        assert!(auto_width > 0);
        capture("disconnected-off");
        for (platform, button) in Platform::ALL.into_iter().zip(&page.login_controls) {
            let identity = if platform == Platform::Twitch { "treinador_com_nome_muito_longo" } else { "rota_verde" };
            show_login_identity(button, platform, Some(identity));
        }
        page.show_auto_preference(true);
        paint();
        assert_eq!(page.root.width(), width);
        assert_eq!(page.auto.width(), auto_width);
        assert_eq!(page.auto_state.text(), "Ligado");
        assert_eq!(page.login_controls[0].tooltip_text().as_deref(),
            Some("Twitch conectada como treinador_com_nome_muito_longo"));
        let twitch_content = page.login_controls[0].child().unwrap();
        let icon = twitch_content.first_child().unwrap();
        let name = icon.next_sibling().unwrap().downcast::<gtk::Label>().unwrap();
        let check = name.next_sibling().unwrap();
        assert!(name.layout().is_ellipsized());
        let name = name.compute_bounds(&twitch_content).unwrap();
        let check = check.compute_bounds(&twitch_content).unwrap();
        assert_eq!(check.x() - name.x() - name.width(), 8.0);
        capture("connected-on");
        window.close();
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn auto_choice_and_controls_are_isolated_per_account() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-auto-gtk-{}", std::process::id()));
        crate::private_dir(&dir).unwrap();
        for slot in [1, 2] {
            std::fs::write(
                dir.join(format!("conta-{slot}-status.json")),
                r#"{"connected":true,"character":"Treinador A","session":"session-a"}"#,
            ).unwrap();
        }
        let account = Rc::new(Cell::new(1));
        let page = build(account.clone(), Rc::new(|_, _, _| {}), Some(&dir));
        let twitch = vec!["https://www.twitch.tv/alpha".to_owned()];
        let kick = vec!["https://kick.com/beta".to_owned()];
        page.set_auto_scope(1, Some(("Treinador A", "session-a")));
        page.set_catalog(&twitch, &kick, true);
        assert!(!page.auto.is_active());
        assert!(page.selected.borrow().is_none());
        page.auto.set_active(true);
        assert_eq!(page.auto_state.text(), "Ligado");
        assert!(page.selected.borrow().is_none());
        page.refresh();
        assert!(page.selected.borrow().is_none());
        assert!(!page.select_account(1));
        assert!(page.auto.is_active());
        assert_eq!(page.catalog.borrow().len(), 2);
        assert!(page.select_account(2));
        assert_eq!(account.get(), 2);
        assert!(page.catalog.borrow().is_empty());
        assert!(!page.auto.is_active());
        assert!(!page.auto.is_sensitive());
        page.set_auto_scope(2, Some(("Treinador A", "session-a")));
        assert!(!page.auto.is_active());
        assert!(page.selected.borrow().is_none());
        page.set_catalog(&twitch, &kick, true);
        assert!(page.selected.borrow().is_none());
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("Outro treinador", "session-a")));
        assert!(!page.auto.is_active());
        page.set_auto_scope(1, Some(("Treinador A", "session-a")));
        assert!(page.auto.is_active());
        let restarted = build(account, Rc::new(|_, _, _| {}), Some(&dir));
        restarted.set_auto_scope(1, Some(("Treinador A", "session-b")));
        assert!(restarted.auto.is_active(), "the preference survives runtime reconstruction");
        assert_eq!(restarted.auto_state.text(), "Ligado");
        assert!(restarted.selected.borrow().is_none());
        restarted.auto.set_active(false);
        assert!(restarted.auto.is_active(), "a stale session cannot overwrite the preference");
        restarted.reset(1);
        assert!(restarted.auto_scope.borrow().is_none(), "disconnect must drop the old session");
        assert!(!restarted.auto.is_sensitive());
        assert!(!restarted.auto.is_active());
        assert!(crate::chrome_restock::live_playback_preference(&dir, 1, "Treinador A"));
        restarted.set_auto_scope(1, Some(("Treinador A", "session-a")));
        assert!(restarted.auto.is_sensitive());
        assert!(restarted.auto.is_active());
        restarted.auto.set_active(false);
        assert!(!crate::chrome_restock::live_playback_preference(&dir, 1, "Treinador A"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn identity_reset_detaches_the_current_player_and_chat() {
        gtk::init().unwrap();
        let account = Rc::new(Cell::new(1));
        let page = build(account.clone(), Rc::new(|_, _, _| {}), None);
        let session = webkit6::NetworkSession::new_ephemeral();
        let media = Media::with_session(&session);
        let player = media.player.clone();
        let chat = media.chat.clone();
        page.player.root.add_overlay(&player);
        page.chat.root.add_overlay(&chat);
        page.media.replace(Some((1, media)));
        page.selected.replace(Some(Channel::named(Platform::Twitch, "alpha").unwrap()));
        page.loaded_channel.replace(Some(Channel::named(Platform::Twitch, "alpha").unwrap()));
        let prior_revision = page.video_recovery_revision.get();
        page.reset(1);
        assert!(page.media.borrow().is_none(), "identity change must discard both old views");
        assert!(player.parent().is_none() && chat.parent().is_none());
        assert!(page.selected.borrow().is_none());
        assert!(page.loaded_channel.borrow().is_none());
        assert_ne!(page.video_recovery_revision.get(), prior_revision, "late recovery must be cancelled");
        let old = Media::with_session(&session);
        let old_player = old.player.clone();
        page.player.root.add_overlay(&old.player);
        page.chat.root.add_overlay(&old.chat);
        page.media.replace(Some((1, old)));
        assert!(page.select_account(2));
        assert!(page.media.borrow().is_none() && old_player.parent().is_none());
        let other_session = webkit6::NetworkSession::new_ephemeral();
        let other = Media::with_session(&other_session);
        assert_ne!(other.player.network_session().unwrap(), session);
        page.media.replace(Some((2, other)));
        assert_eq!(page.media.borrow().as_ref().unwrap().0, 2);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn single_player_keeps_documents_between_pages_and_clears_at_account_switch() {
        gtk::init().unwrap();
        let temp = std::env::temp_dir().join(format!("pokehub-lives-auto-{}", std::process::id()));
        std::fs::create_dir_all(&temp).unwrap();
        let account = Rc::new(Cell::new(1));
        let page = build(account.clone(), Rc::new(|_, _, _| {}), None);
        let media = Media::new(&temp.join("automacao"), 1).unwrap();
        assert!(media.player.is_muted(), "the Lives video view must start muted");
        assert!(media.chat.is_muted());
        let proxy = webkit6::NetworkProxySettings::new(Some("http://127.0.0.1:9"), &[]);
        media.player.network_session().unwrap()
            .set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&proxy));
        page.player.root.add_overlay(&media.player);
        page.chat.root.add_overlay(&media.chat);
        page.media.replace(Some((1, media)));
        let window = gtk::Window::builder().default_width(2048).default_height(1600)
            .child(&page.root).build();
        window.present();
        let paint = || {
            let loop_ = gtk::glib::MainLoop::new(None, false);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || quit.quit());
            loop_.run();
        };
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &["https://kick.com/beta".into()], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        paint();
        page.show_selection(false);
        paint();
        assert_eq!(page.loaded_channel.borrow().as_ref().map(|c| c.name.as_str()), Some("alpha"));
        fn webviews(widget: &gtk::Widget) -> usize {
            let mut count = usize::from(widget.is::<webkit6::WebView>());
            let mut child = widget.first_child();
            while let Some(node) = child {
                count += webviews(&node);
                child = node.next_sibling();
            }
            count
        }
        assert_eq!(webviews(page.root.upcast_ref()), 2, "one video and one chat");
        page.selected.replace(Some(Channel::named(Platform::Kick, "beta").unwrap()));
        page.show_selection(false);
        assert_eq!(page.loaded_channel.borrow().as_ref().map(|c| c.name.as_str()), Some("beta"));
        assert_eq!(webviews(page.root.upcast_ref()), 2);
        let session = page.media.borrow();
        let (_, media) = session.as_ref().unwrap();
        assert!(media.player.is_muted());
        assert!(media.chat.is_muted());
        let player = media.player.clone();
        let chat = media.chat.clone();
        drop(session);
        player.load_html("<title>current video</title>", Some("http://localhost/"));
        chat.load_html("<title>current chat</title>", Some("http://localhost/"));
        for _ in 0..12 {
            paint();
            if player.title().as_deref() == Some("current video")
                && chat.title().as_deref() == Some("current chat")
            {
                break;
            }
        }
        assert_eq!(player.title().as_deref(), Some("current video"));
        assert_eq!(chat.title().as_deref(), Some("current chat"));
        let chat_uri = chat.uri();
        let video_uri = player.uri();
        let navigations = Rc::new(Cell::new(0));
        player.connect_load_changed({
            let navigations = navigations.clone();
            move |_, event| {
                if event == webkit6::LoadEvent::Started {
                    navigations.set(navigations.get() + 1);
                }
            }
        });
        page.video_toggle.emit_clicked();
        assert!(page.video_cover.is_visible());
        assert_eq!(player.uri(), video_uri, "hiding must keep the video document");
        assert!(player.is_mapped(), "hiding must leave the player mapped beneath the cover");
        assert!(!player.can_target());
        assert!(!player.can_focus());
        assert!(chat.is_visible());
        assert_eq!(chat.uri(), chat_uri);
        page.video_toggle.emit_clicked();
        assert!(!page.video_cover.is_visible());
        assert!(player.is_mapped());
        assert!(player.can_target());
        assert!(player.can_focus());
        assert_eq!(player.uri(), video_uri);
        assert_eq!(navigations.get(), 0, "hiding or showing must not start navigation");
        assert_eq!(chat.uri(), chat_uri);
        let stack = gtk::Stack::new();
        window.set_child(gtk::Widget::NONE);
        stack.add_named(&page.root, Some("lives"));
        stack.add_named(&gtk::Box::new(gtk::Orientation::Vertical, 0), Some("jogo"));
        window.set_child(Some(&stack));
        paint();
        stack.set_visible_child_name("jogo");
        paint();
        assert!(!page.root.is_mapped());
        let saved_navigations = navigations.get();
        page.set_catalog(&["https://www.twitch.tv/other".into()], &["https://kick.com/beta".into()], true);
        paint();
        assert_eq!(page.loaded_channel.borrow().as_ref().map(|c| c.name.as_str()), Some("beta"));
        assert_eq!(player.uri(), video_uri);
        assert_eq!(chat.uri(), chat_uri);
        assert_eq!(navigations.get(), saved_navigations);

        stack.set_visible_child_name("lives");
        paint();
        assert!(page.root.is_mapped());
        assert_eq!(navigations.get(), saved_navigations);
        assert_eq!(webviews(page.root.upcast_ref()), 2);
        stack.set_visible_child_name("jogo");
        assert!(page.select_account(2));
        assert!(!player.is_mapped());
        assert!(!chat.is_mapped());
        assert!(page.media.borrow().is_none());
        assert!(!page.auto.is_active());
        window.set_child(gtk::Widget::NONE);
        window.close();
        drop(page);
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn twitch_auto_recovery_keeps_player_and_chat() {
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        #[cfg(feature = "dev-logs")]
        let diagnostic_dir = std::env::temp_dir().join(format!("pokehub-stage-test-{}",std::process::id()));
        #[cfg(feature = "dev-logs")]
        page.enable_media(&diagnostic_dir);
        let win = gtk::Window::builder().default_width(1600).default_height(1000).child(&page.root).build();
        win.present();
        let until = |ready: &dyn Fn() -> bool| {
            let deadline=std::time::Instant::now()+std::time::Duration::from_secs(12);
            while !ready() && std::time::Instant::now()<deadline {
                let ctx=gtk::glib::MainContext::default();
                while ctx.pending() {ctx.iteration(false);}
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture did not reach expected state");
        };
        until(&|| page.root.is_mapped());
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let child_origin=format!("http://{}",listener.local_addr().unwrap());
        let server=std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut stream, _)=listener.accept().unwrap();
            let mut bytes=[0u8;4096]; let _=stream.read(&mut bytes);
            let body=r#"<video></video><script>addEventListener('message',e=>{if(e.data==='resume')setTimeout(()=>parent.postMessage('resumed-next','*'),100)})</script>"#;
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        });
        let session=webkit6::NetworkSession::new_ephemeral();
        let media=Media::with_session(&session);
        page.attach_video(&media.player,1);page.chat.root.add_overlay(&media.chat);
        let player=media.player.clone();let chat=media.chat.clone();page.media.replace(Some((1,media)));
        page.set_catalog(&["https://www.twitch.tv/alpha".into()],&[],true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let original=crate::chrome_lives_media::TWITCH_MONITOR;
        let start=original.find("      try {\n        const list=document.querySelectorAll('video')").unwrap();
        let end=original[start..].find("      const sample=").unwrap()+start;
        // Fixture media samples model a progressing segment, then a stall with growing buffer.
        let test_metrics="      const v=document.querySelector('video');\n      if(video!==v){video=v;element=random();}\n      const n=window.__sample=(window.__sample||0)+1;\n      metrics=[Math.min(n,2),Math.min(n,2)*10,n,1];\n";
        let mut script=format!("{}{}{}",&original[..start],test_metrics,&original[end..]);
        script=script.replace("https://player.twitch.tv",&child_origin)
            .replace("setTimeout(issue,1000)","setTimeout(issue,150)")
            .replace("},2500)","},800)").replace(">=12000",">=1500");
        page.twitch_monitor.borrow().as_ref().unwrap().1.borrow_mut().set_test_script(script);
        let fixture=crate::chrome_lives_media::twitch_embed("alpha").replace(
            r#"<script src="https://player.twitch.tv/js/embed/v1.js"></script>"#,
            r#"<title>ready</title><script>
                const listeners = new Map(); let paused=false, pauses=0, plays=0;
                function emit(e) { listeners.get(e)?.(); }
                class Player {
                  constructor() {
                    const f=document.createElement('iframe');
                    f.src='__CHILD_URL__/child';
                    addEventListener('message',e=>{if(e.source===f.contentWindow && e.data==='resumed-next')document.title=`resumed-next:${pauses}:${plays}`});
                    document.getElementById('player').appendChild(f);
                    setTimeout(()=>{emit('ready');emit('playing')},0);
                  }
                  getChannel(){return 'alpha'} isPaused(){return paused}
                  addEventListener(e,cb){listeners.set(e,cb)}
                  pause(){pauses++;paused=true;document.title=`pause-wait:${pauses}:${plays}`;setTimeout(()=>emit('pause'),300)}
                  play(){plays++;paused=false;document.title=`pause:${pauses}:play:${plays}`;emit('playing');document.querySelector('iframe').contentWindow.postMessage('resume','*')}
                }
                Object.assign(Player,{READY:'ready',ONLINE:'online',OFFLINE:'offline',PAUSE:'pause',PLAYING:'playing',PLAYBACK_BLOCKED:'blocked'});
                window.Twitch={Player};
            </script>"#,
        );
        let fixture=fixture.replace("__CHILD_URL__",&child_origin);
        let origin=crate::chrome_lives_media::EMBED_ORIGIN;
        chat.load_html("<title>chat-stays</title>",Some(origin));
        player.load_html(&fixture,Some(origin));
        until(&|| player.title().as_deref() == Some("ready"));
        let observed = Rc::new(Cell::new(false));
        let done = observed.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(4), move || done.set(true));
        until(&|| observed.get());
        assert_eq!(player.title().as_deref(), Some("ready"), "an unknown program phase cannot start recovery");
        assert!(page.pending_automatic_pause.borrow().is_none());
        let channel = page.selected.borrow().clone().unwrap();
        let state = page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
        let claim = state.borrow_mut().test_claim();
        page.resume_video(&channel, Some((state, claim)));
        until(&|| player.title().as_deref()==Some("resumed-next:1:1"));
        eprintln!("fixture: first recovery completed without ONLINE");
        let check=Rc::new(Cell::new(None)); let result=check.clone();
        player.call_async_javascript_function("emit('offline'); emit('playing'); return window.twitchRecoveryEligible();",None,None,None,gtk::gio::Cancellable::NONE,move|v| result.set(Some(v.is_ok_and(|v|v.is_boolean() && v.to_boolean()))));
        until(&|| check.get().is_some());
        assert_eq!(check.get(),Some(false),"stale PLAYING must not override OFFLINE");
        let check=Rc::new(Cell::new(None)); let result=check.clone();
        player.call_async_javascript_function("emit('online'); return window.twitchRecoveryEligible();",None,None,None,gtk::gio::Cancellable::NONE,move|v| result.set(Some(v.is_ok_and(|v|v.is_boolean() && v.to_boolean()))));
        until(&|| check.get().is_some());
        assert_eq!(check.get(),Some(true),"ONLINE may restore eligibility");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player,player);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat,chat);
        assert_eq!(chat.title().as_deref(),Some("chat-stays"));
        #[cfg(feature = "dev-logs")]
        {
            let contents=std::fs::read_to_string(diagnostic_dir.join("atividade/eventos.jsonl")).unwrap();
            let events: Vec<serde_json::Value>=contents.lines().map(|line|serde_json::from_str(line).unwrap()).collect();
            let messages: Vec<&str>=events.iter().filter(|e|e["event"]=="lives.video.monitor").map(|e|e["message"].as_str().unwrap()).collect();
            for stage in ["installed","top_ready","child_ready","frame_single","sample_authenticated","sample_active","progress_seen","stall_window","buffer_growing","stall_confirmed","program_phase_unknown","pause_sent","pause_confirmed","play_sent","play_event"] {
                assert_eq!(messages.iter().filter(|&&m|m==stage).count(),1,"stage {stage}");
            }
            assert!(!contents.contains("alpha") && !contents.contains("http"));
            assert!(events.iter().filter(|e|e["event"]=="lives.video.monitor").all(|e|e["account"].is_null()));
        }
        assert_eq!(player.uri().as_deref(),Some(origin));
        let channel=page.selected.borrow().clone().unwrap();
        let state=page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
        let message=state.borrow_mut().test_claim();
        let old_generation=message.clone();
        page.resume_video(&channel,Some((state.clone(),message)));
        until(&|| player.title().as_deref()==Some("pause-wait:2:1"));
        eprintln!("fixture: second pause sent");
        player.evaluate_javascript("document.querySelector('iframe').src='http://127.0.0.1:9/new';",None,None,gtk::gio::Cancellable::NONE, |_| {});
        until(&|| !state.borrow().is_current_attempt(&old_generation));
        eprintln!("fixture: navigation revoked generation");
        let completed=Rc::new(Cell::new(false)); let done=completed.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1000),move||done.set(true));
        until(&|| completed.get());
        assert_eq!(player.title().as_deref(),Some("pause-wait:2:1"),"late pause must not play the new frame");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat,chat);
        server.join().unwrap();
        win.close();
        #[cfg(feature = "dev-logs")]
        std::fs::remove_dir_all(&diagnostic_dir).unwrap();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn twitch_auto_pause_hidden_and_unmapped_resumes_automatically() {
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let win = gtk::Window::builder().default_width(1600).default_height(1000).child(&page.root).build();
        win.present();
        let until = |ready: &dyn Fn() -> bool| {
            let deadline=std::time::Instant::now()+std::time::Duration::from_secs(12);
            while !ready() && std::time::Instant::now()<deadline {
                let ctx=gtk::glib::MainContext::default();
                while ctx.pending() {ctx.iteration(false);}
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture did not reach expected state");
        };
        until(&|| page.root.is_mapped());
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let child_origin=format!("http://{}",listener.local_addr().unwrap());
        let server=std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut stream, _)=listener.accept().unwrap();
            let mut bytes=[0u8;4096]; let _=stream.read(&mut bytes);
            let body=r#"<video></video><script>addEventListener('message',e=>{if(e.data==='resume')setTimeout(()=>parent.postMessage('resumed-next','*'),100)})</script>"#;
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        });
        let session=webkit6::NetworkSession::new_ephemeral();
        let media=Media::with_session(&session);
        page.attach_video(&media.player,1);page.chat.root.add_overlay(&media.chat);
        let player=media.player.clone();let chat=media.chat.clone();page.media.replace(Some((1,media)));
        page.set_catalog(&["https://www.twitch.tv/alpha".into()],&[],true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let original=crate::chrome_lives_media::TWITCH_MONITOR;
        let start=original.find("      try {\n        const list=document.querySelectorAll('video')").unwrap();
        let end=original[start..].find("      const sample=").unwrap()+start;
        // Fixture media samples model a progressing segment, then a stall with growing buffer.
        let test_metrics="      const v=document.querySelector('video');\n      if(video!==v){video=v;element=random();}\n      const n=window.__sample=(window.__sample||0)+1;\n      metrics=[Math.min(n,2),Math.min(n,2)*10,n,1];\n";
        let mut script=format!("{}{}{}",&original[..start],test_metrics,&original[end..]);
        script=script.replace("https://player.twitch.tv",&child_origin)
            .replace("setTimeout(issue,1000)","setTimeout(issue,150)")
            .replace("},2500)","},800)").replace(">=12000",">=1500");
        page.twitch_monitor.borrow().as_ref().unwrap().1.borrow_mut().set_test_script(script);
        let fixture=crate::chrome_lives_media::twitch_embed("alpha").replace(
            r#"<script src="https://player.twitch.tv/js/embed/v1.js"></script>"#,
            r#"<title>ready</title><script>
                const listeners = new Map(); let paused=false, pauses=0, plays=0;
                function emit(e) { listeners.get(e)?.(); }
                window.fixtureEmit=emit; window.fixtureManualPause=()=>{paused=true;emit("pause");document.title=`manual-paused:${pauses}:${plays}`};
                class Player {
                  constructor() {
                    const f=document.createElement('iframe');
                    f.src='__CHILD_URL__/child';
                    addEventListener('message',e=>{if(e.source===f.contentWindow && e.data==='resumed-next')document.title=`resumed-next:${pauses}:${plays}`});
                    document.getElementById('player').appendChild(f);
                    setTimeout(()=>{emit('ready');emit('online')},0);
                  }
                  getChannel(){return 'alpha'} isPaused(){return paused}
                  addEventListener(e,cb){listeners.set(e,cb)}
                  pause(){pauses++;paused=true;document.title=`pause-wait:${pauses}:${plays}`;setTimeout(()=>emit('pause'),300)}
                  play(){plays++;paused=false;document.title=`pause:${pauses}:play:${plays}`;emit('playing');document.querySelector('iframe').contentWindow.postMessage('resume','*')}
                }
                Object.assign(Player,{READY:'ready',ONLINE:'online',OFFLINE:'offline',PAUSE:'pause',PLAYING:'playing',PLAYBACK_BLOCKED:'blocked'});
                window.Twitch={Player};
            </script>"#,
        );
        let fixture=fixture.replace("__CHILD_URL__",&child_origin);
        let origin=crate::chrome_lives_media::EMBED_ORIGIN;
        chat.load_html("<title>chat-stays</title>",Some(origin));
        player.load_html(&fixture,Some(origin));
        until(&|| player.title().as_deref() == Some("ready"));
        let observed = Rc::new(Cell::new(false));
        let done = observed.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(4), move || done.set(true));
        until(&|| observed.get());
        assert_eq!(player.title().as_deref(), Some("ready"), "an unknown program phase cannot start recovery");
        assert!(page.pending_automatic_pause.borrow().is_none());
        let channel = page.selected.borrow().clone().unwrap();
        let state = page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
        let claim = state.borrow_mut().test_claim();
        page.resume_video(&channel, Some((state, claim)));
        until(&|| player.title().as_deref()==Some("resumed-next:1:1"));
        eprintln!("fixture: first recovery completed");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player,player);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat,chat);
        assert_eq!(chat.title().as_deref(),Some("chat-stays"));
        assert_eq!(player.uri().as_deref(),Some(origin));
        let channel=page.selected.borrow().clone().unwrap();
        let state=page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
        let claim=state.borrow_mut().test_claim();
        page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:2:1"));
        page.set_video_hidden(true);
        let done=Rc::new(Cell::new(false)); let done2=done.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1000),move||done2.set(true));
        until(&|| done.get());
        assert_eq!(player.title().as_deref(),Some("pause-wait:2:1"),"hide must not play");
        page.set_video_hidden(false);
        until(&|| player.title().as_deref()==Some("resumed-next:2:2"));
        eprintln!("PASS hidden after pause: automatic same-document resume");
        let claim=state.borrow_mut().test_claim();
        eprintln!("fixture: requesting third pause");
        page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:3:2"));
        eprintln!("fixture: third pause observed");
        win.set_visible(false);
        let done=Rc::new(Cell::new(false)); let done2=done.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1000),move||done2.set(true));
        until(&|| done.get());
        assert_eq!(player.title().as_deref(),Some("pause-wait:3:2"),"unmap must not play");
        win.present();
        until(&|| page.root.is_mapped());
        eprintln!("fixture: root remapped; waiting for player");
        until(&|| player.is_mapped());
        let visible=Rc::new(Cell::new(None)); let flag=visible.clone();
        player.call_async_javascript_function("return await new Promise(resolve => { if (!document.hidden) return resolve(true); document.addEventListener('visibilitychange', () => resolve(!document.hidden), {once:true}); setTimeout(() => resolve(false), 3000); });",None,None,None,gtk::gio::Cancellable::NONE,move|result| {flag.set(Some(result.is_ok_and(|v|v.is_boolean() && v.to_boolean())));});
        until(&|| visible.get().is_some());
        assert_eq!(visible.get(),Some(true),"WebKit visibility must be confirmed before manual click");
        eprintln!("fixture: WebKit visibility confirmed");
        until(&|| player.title().as_deref()==Some("resumed-next:3:3"));
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat,chat);
        eprintln!("PASS unmap after pause: automatic same-document resume; chat unchanged");
        let wait_short=|| { let done=Rc::new(Cell::new(false));let flag=done.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(700),move||flag.set(true));until(&||done.get()); };
        player.evaluate_javascript("window.fixtureManualPause()",None,None,gtk::gio::Cancellable::NONE, |_| {});
        until(&|| player.title().as_deref()==Some("manual-paused:3:3"));
        page.set_video_hidden(true); page.set_video_hidden(false); wait_short();
        assert_eq!(player.title().as_deref(),Some("manual-paused:3:3"),"manual pause must not resume");
        page.selection_buttons.borrow()[0].1.emit_clicked(); until(&|| player.title().as_deref()==Some("resumed-next:3:4"));
        let claim=state.borrow_mut().test_claim(); page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:4:4")); page.set_video_hidden(true);
        player.evaluate_javascript("window.fixtureEmit('offline')",None,None,gtk::gio::Cancellable::NONE, |_| {});
        wait_short(); page.set_video_hidden(false); wait_short();
        assert_eq!(player.title().as_deref(),Some("pause-wait:4:4"),"offline must veto automatic play");
        player.evaluate_javascript("window.fixtureEmit('online')",None,None,gtk::gio::Cancellable::NONE, |_| {});
        page.selection_buttons.borrow()[0].1.emit_clicked(); until(&|| player.title().as_deref()==Some("resumed-next:4:5"));
        let claim=state.borrow_mut().test_claim(); page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:5:5")); page.set_video_hidden(true);
        page.account.set(2); page.set_video_hidden(false);
        assert!(page.pending_automatic_pause.borrow().is_none(), "account mismatch revokes ownership");
        page.account.set(1); wait_short();
        assert_eq!(player.title().as_deref(),Some("pause-wait:5:5"),"account mismatch must veto automatic play");
        page.selection_buttons.borrow()[0].1.emit_clicked();
        until(&|| player.title().as_deref()==Some("resumed-next:5:6"));
        let claim=state.borrow_mut().test_claim(); page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:6:6")); page.set_video_hidden(true);
        page.selected.replace(Channel::named(Platform::Twitch,"beta")); page.set_video_hidden(false); wait_short();
        assert_eq!(player.title().as_deref(),Some("pause-wait:6:6"),"channel mismatch must veto automatic play");
        page.selected.replace(Some(channel.clone())); page.selection_buttons.borrow()[0].1.emit_clicked();
        until(&|| player.title().as_deref()==Some("resumed-next:6:7"));
        let claim=state.borrow_mut().test_claim(); page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:7:7")); page.set_video_hidden(true);
        page.set_video_hidden(false); page.selection_buttons.borrow()[0].1.emit_clicked();
        until(&|| player.title().as_deref()==Some("resumed-next:7:8")); wait_short();
        assert_eq!(player.title().as_deref(),Some("resumed-next:7:8"),"manual takeover must not duplicate play");
        let claim=state.borrow_mut().test_claim(); page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:8:8")); page.set_video_hidden(true);
        let expiry_wait=gtk::glib::MainLoop::new(None, false); let quit=expiry_wait.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(34_300),move||quit.quit()); expiry_wait.run();
        page.set_video_hidden(false); wait_short();
        assert_eq!(player.title().as_deref(),Some("pause-wait:8:8"),"expired ownership must not play");
        assert!(page.pending_automatic_pause.borrow().is_none());
        page.selection_buttons.borrow()[0].1.emit_clicked(); until(&|| player.title().as_deref()==Some("resumed-next:8:9"));
        let claim=state.borrow_mut().test_claim(); page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:9:9")); page.set_video_hidden(true);
        let original=page.media.borrow_mut().take().unwrap();
        let replacement=Media::with_session(&webkit6::NetworkSession::new_ephemeral());
        page.media.replace(Some((1,replacement))); page.set_video_hidden(false);
        assert!(page.pending_automatic_pause.borrow().is_none(), "different view revokes ownership");
        page.media.replace(Some(original)); wait_short();
        assert_eq!(player.title().as_deref(),Some("pause-wait:9:9"),"different view must veto play");
        page.selection_buttons.borrow()[0].1.emit_clicked(); until(&|| player.title().as_deref()==Some("resumed-next:9:10"));
        let claim=state.borrow_mut().test_claim(); page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:10:10")); page.set_video_hidden(true);
        let navigation=state.borrow().navigation_generation();
        player.evaluate_javascript("document.querySelector('iframe').src='http://127.0.0.1:9/new'",None,None,gtk::gio::Cancellable::NONE, |_| {});
        until(&|| state.borrow().navigation_generation()!=navigation);
        page.set_video_hidden(false); wait_short();
        assert_eq!(player.title().as_deref(),Some("pause-wait:10:10"),"pending navigation must veto play");
        assert!(page.pending_automatic_pause.borrow().is_none());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat,chat);
        eprintln!("PASS manual pause, offline, account, channel, view, navigation, takeover and expired ownership");
        eprintln!("cleanup: joining server"); server.join().unwrap();
        eprintln!("cleanup: closing window"); win.close();
        eprintln!("cleanup: done");
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    #[ignore = "requires isolated GTK"]
    fn diagnostic_summary_obeys_current_player_scope() {
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let page=build(Rc::new(Cell::new(1)),Rc::new(|_,_,_|{}),None);
        let win=gtk::Window::builder().default_width(1600).default_height(1000).child(&page.root).build();
        win.present();
        let until=|ready:&dyn Fn()->bool| {
            let end=std::time::Instant::now()+std::time::Duration::from_secs(8);
            while !ready() && std::time::Instant::now()<end {while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}std::thread::sleep(std::time::Duration::from_millis(10));}
            assert!(ready(),"fixture did not reach expected state");
        };
        until(&||page.root.is_mapped());
        let session=webkit6::NetworkSession::new_ephemeral();
        let proxy=webkit6::NetworkProxySettings::new(Some("http://127.0.0.1:9"),&[]);
        session.set_proxy_settings(webkit6::NetworkProxyMode::Custom,Some(&proxy));
        let media=Media::with_session(&session);
        page.attach_video(&media.player,1);page.chat.root.add_overlay(&media.chat);
        let player=media.player.clone();let chat=media.chat.clone();page.media.replace(Some((1,media)));
        page.set_catalog(&["https://www.twitch.tv/alpha".into()],&[],true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let origin=crate::chrome_lives_media::EMBED_ORIGIN;
        let fixture="<title>scope-fixture</title><script>window.pauseTwitchForRecovery=()=>{document.title='unexpected-recovery';return 'blocked'}</script>";
        player.load_html(fixture,Some(origin));chat.load_html("<title>chat-fixture</title>",Some(origin));
        until(&|| !player.is_loading() && !chat.is_loading() && player.title().as_deref()==Some("scope-fixture") && chat.title().as_deref()==Some("chat-fixture"));
        player.set_visible(true);chat.set_visible(true);
        until(&||player.is_mapped());
        let navigations=Rc::new(Cell::new(0));
        for view in [&player,&chat] {view.connect_load_changed({let navigations=navigations.clone();move|_,event|if event==webkit6::LoadEvent::Started{navigations.set(navigations.get()+1);}});}
        let dir=std::env::temp_dir().join(format!("pokehub-summary-scope-{}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();page.enable_media(&dir);
        let path=dir.join("atividade/eventos.jsonl");
        let records=|| -> Vec<serde_json::Value> {std::fs::read_to_string(&path).unwrap_or_default().lines().filter_map(|s|serde_json::from_str::<serde_json::Value>(s).ok()).filter(|v|v["event"]=="lives.video.monitor" && v["message"].as_str().is_some_and(|s|s.starts_with("window "))).collect()};
        let generation=|| -> u64 {page.twitch_monitor.borrow().as_ref().unwrap().1.borrow_mut().test_claim().split(':').next().unwrap().parse().unwrap()};
        let manager=player.user_content_manager().unwrap();
        let context=webkit6::javascriptcore::Context::new();
        let signal=|text:&str| {let value=webkit6::javascriptcore::Value::new_string(&context,Some(text));manager.emit_by_name_with_details::<()>("script-message-received",gtk::glib::Quark::from_str("pokehubStall"),&[&value]);};
        let summary=|generation:u64, window:u64, phase:&str| format!("{generation}:summary:{window}:{phase}:0:0:0:0:0:0:0:0:0:{}",if phase=="complete"{30}else{1});
        let current=generation();assert!(current>0);
        signal(&summary(current-1,1,"complete"));
        assert!(records().is_empty(),"stale generation must not log");
        page.account.set(2);signal(&summary(current,1,"complete"));page.account.set(1);
        assert!(records().is_empty(),"stale account must not log");
        let original=page.media.borrow_mut().take().unwrap();
        page.media.replace(Some((1,Media::with_session(&session))));
        signal(&summary(current,1,"complete"));
        page.media.replace(Some(original));
        assert!(records().is_empty(),"stale view must not log");
        let channel=page.selected.borrow().clone();page.selected.replace(Channel::named(Platform::Twitch,"beta"));
        signal(&summary(current,1,"complete"));page.selected.replace(channel);
        assert!(records().is_empty(),"stale generation, account, view and selection must not log");
        signal(&summary(current,1,"complete"));
        assert_eq!(records().len(),1,"current player must log after rejected summaries");
        assert!(records()[0]["account"].is_null());
        page.set_video_hidden(true);
        let hidden_generation=generation();
        signal(&summary(hidden_generation,1,"interrupted"));
        assert_eq!(records().len(),1,"hidden scope cannot claim an interrupted observation");
        page.set_video_hidden(false);
        let shown_generation=generation();assert_ne!(shown_generation,hidden_generation);
        let sent=Rc::new(Cell::new(false));let complete=sent.clone();
        let script=format!("window.webkit.messageHandlers.pokehubStall.postMessage('{}');return true;",summary(shown_generation,1,"complete"));
        player.call_async_javascript_function(&script,None,Some("pokehub-lives-v1"),None,gtk::gio::Cancellable::NONE,move|r|{assert!(r.is_ok());complete.set(true);});
        until(&||sent.get() && records().len()==2);
        let rows=records();
        let first=rows[0]["message"].as_str().unwrap();let second=rows[1]["message"].as_str().unwrap();
        let field=|message:&str, name:&str| message.split_whitespace().find(|s|s.starts_with(name)).unwrap().to_owned();
        assert_eq!(field(first,"run="),field(second,"run="));
        assert_eq!(field(first,"view="),field(second,"view="));
        assert!(second.contains(&format!("generation={shown_generation}")));
        assert!(rows[1]["account"].is_null());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player,player);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat,chat);
        assert_eq!(player.network_session(),Some(session));
        assert_eq!(player.title().as_deref(),Some("scope-fixture"),"diagnostics must not request recovery");
        assert_eq!(chat.title().as_deref(),Some("chat-fixture"));
        assert_eq!(navigations.get(),0,"diagnostics must not navigate player or chat");
        eprintln!("PASS actual handler rejects stale generation/account/view/selection and hidden interruption; valid WebKit message logged after show");
        win.close();std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn twitch_manual_click_preserves_automatic_play_outcome() {
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let win = gtk::Window::builder().default_width(1600).default_height(1000).child(&page.root).build();
        win.present();
        let until = |ready: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(7);
            while !ready() && std::time::Instant::now() < deadline {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture did not reach expected state");
        };
        let wait = |ms| {
            let done = Rc::new(Cell::new(false)); let flag = done.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || flag.set(true));
            until(&|| done.get());
        };
        until(&|| page.root.is_mapped());
        let session = webkit6::NetworkSession::new_ephemeral();
        let proxy = webkit6::NetworkProxySettings::new(Some("http://127.0.0.1:9"), &[]);
        session.set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&proxy));
        let media = Media::with_session(&session);
        page.attach_video(&media.player, 1); page.chat.root.add_overlay(&media.chat);
        let player = media.player.clone(); let chat = media.chat.clone();
        page.media.replace(Some((1, media)));
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        let row = page.selection_buttons.borrow()[0].1.clone(); row.emit_clicked();
        let origin = crate::chrome_lives_media::EMBED_ORIGIN;
        chat.load_html("<title>chat-stays</title>", Some(origin));
        until(&|| !chat.is_loading() && chat.title().as_deref() == Some("chat-stays"));
        let starts = Rc::new(Cell::new(0));
        for view in [&player, &chat] {
            view.connect_load_changed({ let starts = starts.clone(); move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); } });
        }
        let fixture = crate::chrome_lives_media::twitch_embed("alpha").replace(
            r#"<script src="https://player.twitch.tv/js/embed/v1.js"></script>"#,
            r#"<title>fixture</title><script>
                const listeners=new Map(); let paused=false, plays=0;
                window.fixtureEmit=e=>listeners.get(e)?.();
                class Player {
                    constructor(){setTimeout(()=>{fixtureEmit('ready');fixtureEmit('online');document.title='ready'},0)}
                    getChannel(){return 'alpha'} isPaused(){return paused}
                    addEventListener(e,cb){listeners.set(e,cb)}
                    pause(){paused=true;document.title='pause-sent';setTimeout(()=>fixtureEmit('pause'),300)}
                    play(){paused=false;plays++;document.title='play-sent:'+plays}
                }
                Object.assign(Player,{READY:'ready',ONLINE:'online',OFFLINE:'offline',PAUSE:'pause',PLAYING:'playing',PLAYBACK_BLOCKED:'blocked'});
                window.Twitch={Player};
            </script>"#);
        player.load_html(&fixture, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
        starts.set(0);
        let channel = page.selected.borrow().clone().unwrap();
        let monitor = page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
        let claim = monitor.borrow_mut().test_claim();
        page.resume_video(&channel, Some((monitor, claim)));
        until(&|| player.title().as_deref() == Some("pause-sent"));
        page.video_resume.emit_clicked();
        until(&|| player.title().as_deref() == Some("play-sent:1"));
        player.evaluate_javascript("fixtureEmit('playing');document.title='takeover-complete'", None, None, gtk::gio::Cancellable::NONE, |_| {});
        until(&|| player.title().as_deref() == Some("takeover-complete"));
        wait(250);
        assert_eq!(player.title().as_deref(), Some("takeover-complete"), "takeover must not issue a second play");
        assert!(!page.error.root.is_visible());
        assert_eq!(starts.get(), 0, "manual takeover must not navigate");
        eprintln!("PASS manual takeover of automatic pause sends one play");
        #[cfg(feature = "dev-logs")]
        {
            let log_dir = std::env::temp_dir().join(format!("pokehub-pause-takeover-{}", std::process::id()));
            std::fs::create_dir_all(&log_dir).unwrap();
            page.media_dir.replace(Some(log_dir.clone()));
            let stalled = fixture.replace("setTimeout(()=>fixtureEmit('pause'),300)", "void 0");
            assert_ne!(stalled, fixture);
            player.load_html(&stalled, Some(origin));
            until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
            starts.set(0);
            let monitor = page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
            let claim = monitor.borrow_mut().test_claim();
            page.resume_video(&channel, Some((monitor, claim)));
            until(&|| player.title().as_deref() == Some("pause-sent"));
            page.video_resume.emit_clicked();
            until(&|| page.error.root.is_visible());
            wait(300);
            let log = std::fs::read_to_string(log_dir.join("atividade/eventos.jsonl")).unwrap();
            assert_eq!(log.lines().filter(|line| line.contains("Pausa sem confirmação.")).count(), 1,
                "only the owner of the pause must report its timeout");
            assert_eq!(player.title().as_deref(), Some("pause-sent"));
            assert_eq!(starts.get(), 0);
            assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player);
            assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
            assert_eq!(player.network_session(), Some(session.clone()));
            page.error.hide();
            player.load_html(&stalled, Some(origin));
            until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
            starts.set(0);
            let monitor = page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
            let claim = monitor.borrow_mut().test_claim();
            page.resume_video(&channel, Some((monitor, claim)));
            until(&|| page.error.root.is_visible());
            wait(300);
            let log = std::fs::read_to_string(log_dir.join("atividade/eventos.jsonl")).unwrap();
            assert_eq!(log.lines().filter(|line| line.contains("Pausa sem confirmação.")).count(), 2,
                "an unclaimed automatic pause must still report its own timeout");
            assert_eq!(starts.get(), 0);
            page.error.hide(); page.media_dir.borrow_mut().take();
            std::fs::remove_dir_all(log_dir).unwrap();
            eprintln!("PASS automatic pause takeover timeout reported once");
        }
        for (index, outcome) in ["success", "blocked", "timeout", "account", "document", "hidden"].iter().enumerate() {
            player.load_html(&fixture, Some(origin));
            until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
            player.set_visible(true); chat.set_visible(true);
            player.evaluate_javascript("const original=window.playTwitchAfterRecoveryPause; window.playTwitchAfterRecoveryPause=async(...args)=>{const r=await original(...args);document.title='settled:'+r;return r}; document.title='wrapped'", None, None, gtk::gio::Cancellable::NONE, |_| {});
            until(&|| player.title().as_deref() == Some("wrapped"));
            starts.set(0);
            let channel = page.selected.borrow().clone().unwrap();
            let monitor = page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
            let claim = monitor.borrow_mut().test_claim();
            page.resume_video(&channel, Some((monitor.clone(), claim.clone())));
            until(&|| player.title().as_deref() == Some("play-sent:1"));
            let revision = page.video_recovery_revision.get();
            if index % 2 == 0 { page.video_resume.emit_clicked(); } else { row.emit_clicked(); }
            wait(200);
            assert_eq!(page.video_recovery_revision.get(), revision, "{outcome}: busy click must preserve revision");
            assert!(monitor.borrow().is_current_attempt(&claim), "{outcome}: automatic ownership must remain current");
            assert!(!page.error.root.is_visible(), "{outcome}: busy is not a failure");
            match *outcome {
                "account" => page.account.set(2),
                "document" => { player.load_html("<title>new-document</title>", Some(origin)); },
                "hidden" => page.video_toggle.emit_clicked(),
                _ => {},
            }
            if *outcome != "timeout" && *outcome != "document" {
                let event = if *outcome == "success" { "playing" } else { "blocked" };
                player.evaluate_javascript(&format!("fixtureEmit('{event}')"), None, None, gtk::gio::Cancellable::NONE, |_| {});
                until(&|| player.title().as_deref().is_some_and(|title| title.starts_with("settled:")));
            } else if *outcome == "timeout" {
                until(&|| player.title().as_deref() == Some("settled:blocked"));
            } else { until(&|| player.title().as_deref() == Some("new-document")); }
            wait(250);
            match *outcome {
                "success" => { assert_eq!(player.title().as_deref(), Some("settled:requested")); assert!(!page.error.root.is_visible()); },
                "blocked" | "timeout" => { assert_eq!(player.title().as_deref(), Some("settled:blocked")); assert!(page.error.root.is_visible()); },
                _ => assert!(!page.error.root.is_visible(), "{outcome}: stale result must not display"),
            }
            if !matches!(*outcome, "account" | "document") { assert_eq!(starts.get(), 0, "{outcome}: no video or chat navigation"); }
            assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player);
            assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
            assert_eq!(player.network_session(), Some(session.clone()));
            page.error.hide(); page.account.set(1);
            if *outcome == "account" {
                page.loaded_channel.replace(Some(channel));
                chat.load_html("<title>chat-stays</title>", Some(origin));
                until(&|| !chat.is_loading() && chat.title().as_deref() == Some("chat-stays"));
            }
            if *outcome == "hidden" { page.video_toggle.emit_clicked(); }
            eprintln!("PASS automatic outcome after busy manual click: {outcome}");
        }
        win.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn twitch_recovery_resumes_only_the_current_video() {
        use webkit6::prelude::*;

        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let win = gtk::Window::builder().default_width(1600).default_height(1000)
            .child(&page.root).build();
        win.present();
        let until = |ready: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !ready() && std::time::Instant::now() < deadline {
                let ctx = gtk::glib::MainContext::default();
                while ctx.pending() { ctx.iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready());
        };
        until(&|| page.root.is_mapped());
        let session = webkit6::NetworkSession::new_ephemeral();
        let proxy = webkit6::NetworkProxySettings::new(Some("http://127.0.0.1:9"), &[]);
        session.set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&proxy));
        let media = Media::with_session(&session);
        page.attach_video(&media.player, 1);
        page.chat.root.add_overlay(&media.chat);
        let player = media.player.clone();
        let chat = media.chat.clone();
        page.media.replace(Some((1, media)));
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        let row = page.selection_buttons.borrow()[0].1.clone();
        row.emit_clicked();
        chat.load_html("<title>local chat</title>", Some(crate::chrome_lives_media::EMBED_ORIGIN));
        until(&|| !chat.is_loading() && chat.title().as_deref() == Some("local chat"));
        let chat_starts = Rc::new(Cell::new(0));
        chat.connect_load_changed({
            let starts = chat_starts.clone();
            move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); }
        });
        let video_starts = Rc::new(Cell::new(0));
        player.connect_load_changed({
            let starts = video_starts.clone();
            move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); }
        });
        let fixture = crate::chrome_lives_media::twitch_embed("alpha").replace(
            r#"<script src="https://player.twitch.tv/js/embed/v1.js"></script>"#,
            r#"<title>ready</title><script>
                const listeners = new Map();
                const state = { paused: false, pauses: 0, plays: 0 };
                function emit(event) { listeners.get(event)?.(); }
                class Player {
                    constructor() { setTimeout(() => emit("ready"), 0); }
                    getChannel() { return "alpha"; }
                    isPaused() { return state.paused; }
                    addEventListener(event, callback) { listeners.set(event, callback); }
                    pause() {
                        state.pauses += 1;
                        setTimeout(() => emit("pause"), 150);
                        setTimeout(() => { state.paused = true; }, 520);
                    }
                    play() {
                        state.paused = false;
                        state.plays += 1;
                        document.title = state.pauses + ":" + state.plays;
                        emit("playing");
                    }
                }
                Object.assign(Player, {
                    READY: "ready", PAUSE: "pause", PLAYING: "playing", PLAYBACK_BLOCKED: "blocked",
                });
                window.Twitch = {Player};
            </script>"#,
        );
        let origin = crate::chrome_lives_media::EMBED_ORIGIN;
        player.load_html(&fixture, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
        assert!(page.video_resume.is_visible() && page.video_resume.is_mapped());
        assert_eq!(page.video_resume.tooltip_text().as_deref(), Some("Tentar retomar vídeo"));
        let done = Rc::new(Cell::new(false));
        let complete = done.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(700), move || complete.set(true));
        until(&|| done.get());
        assert_eq!(player.title().as_deref(), Some("ready"), "no gesture must cause no new action");
        player.evaluate_javascript("document.title = state.pauses + ':' + state.plays", None, None, gtk::gio::Cancellable::NONE, |_| {});
        until(&|| player.title().as_deref() == Some("0:0"));
        page.video_resume.emit_clicked();
        until(&|| player.title().as_deref() == Some("1:1"));
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        eprintln!("manual control: playing recovery passed");

        player.load_html(&fixture, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
        player.evaluate_javascript("state.paused = true; document.title = 'paused-ready'", None, None, gtk::gio::Cancellable::NONE, |_| {});
        until(&|| player.title().as_deref() == Some("paused-ready"));
        page.video_resume.emit_clicked();
        until(&|| player.title().as_deref() == Some("0:1"));
        eprintln!("manual control: paused recovery passed");

        let delayed_block = fixture.replace(
            "document.title = state.pauses + \":\" + state.plays;\n                        emit(\"playing\");",
            "document.title = 'play-sent'; setTimeout(() => { emit('blocked'); document.title = 'blocked-once'; }, 600);");
        assert_ne!(delayed_block, fixture);
        player.load_html(&delayed_block, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
        video_starts.set(0);
        let notices = Rc::new(Cell::new(0));
        page.error.root.connect_visible_notify({
            let notices = notices.clone();
            move |widget| if widget.is_visible() { notices.set(notices.get() + 1); }
        });
        page.video_resume.emit_clicked();
        until(&|| player.title().as_deref() == Some("play-sent"));
        row.emit_clicked();
        until(&|| player.title().as_deref() == Some("blocked-once"));
        until(&|| page.error.root.is_visible());
        assert_eq!(notices.get(), 1, "one refusal must produce one notice");
        assert_eq!(video_starts.get(), 0);
        player.evaluate_javascript("document.title = state.plays", None, None, gtk::gio::Cancellable::NONE, |_| {});
        until(&|| player.title().as_deref() == Some("1"));
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player, "a late refusal must not reload");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        page.error.hide();
        eprintln!("manual control: shared in-flight refusal reported");

        let rejected = fixture.replace("emit(\"playing\");", "emit(\"blocked\");");
        player.load_html(&rejected, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
        page.video_resume.emit_clicked();
        until(&|| player.title().as_deref() == Some("1:1"));
        until(&|| page.error.root.is_visible());
        let done = Rc::new(Cell::new(false));
        let complete = done.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || complete.set(true));
        until(&|| done.get());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player, "a refusal must not recreate the video");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        page.error.hide();
        eprintln!("manual control: refusal passed");

        for scope in ["channel", "document"] {
            eprintln!("manual control: checking {scope}");
            player.load_html(&fixture, Some(origin));
            until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
            eprintln!("manual control: {scope} fixture ready");
            page.video_resume.emit_clicked();
            match scope {
                "channel" => { page.selected.replace(Channel::named(Platform::Twitch, "other")); },
                _ => player.load_html("<title>new-document</title>", Some(origin)),
            }
            let done = Rc::new(Cell::new(false));
            let complete = done.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || complete.set(true));
            until(&|| done.get());
            eprintln!("manual control: {scope} callback elapsed, title {:?}, uri {:?}, loading {}, visible {}, parent {}", player.title(), player.uri(), player.is_loading(), player.is_visible(), player.parent().is_some());
            if scope == "document" {
                assert_eq!(player.title().as_deref(), Some("new-document"), "old request must not play a new document");
            } else {
                player.evaluate_javascript("document.title = state.pauses + ':' + state.plays", None, None, gtk::gio::Cancellable::NONE, |_| {});
                until(&|| player.title().as_deref().is_some_and(|title| title.ends_with(":0")));
            }
            assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player);
            assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
            page.account.set(1);
            page.selected.replace(Channel::named(Platform::Twitch, "alpha"));
        }

        player.load_html(&fixture, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
        page.video_resume.emit_clicked();
        page.video_toggle.emit_clicked();
        assert!(!page.video_resume.is_sensitive());
        assert!(!page.video_resume.grab_focus(), "hidden action must not accept focus");
        page.video_toggle.emit_clicked();
        assert!(page.video_resume.is_sensitive());
        assert!(page.video_resume.grab_focus(), "current shown action must accept focus");
        let done = Rc::new(Cell::new(false));
        let callback = done.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || callback.set(true));
        until(&|| done.get());
        assert_eq!(player.title().as_deref(), Some("ready"), "hiding cancels the pending play");
        // The interrupted in-page pause expires before the next explicit request.
        let cleanup = Rc::new(Cell::new(false));
        let done = cleanup.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(3900), move || done.set(true));
        until(&|| cleanup.get());
        page.video_resume.emit_clicked();
        until(&|| player.title().as_deref() == Some("1:1"));
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);

        let previous_revision = page.video_recovery_revision.get();
        let missing = crate::chrome_lives_media::twitch_embed("alpha").replace(
            r#"<script src="https://player.twitch.tv/js/embed/v1.js"></script>"#,
            "<title>unavailable</title>");
        player.load_html(&missing, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("unavailable"));
        player.evaluate_javascript("document.title = document.querySelector('iframe') ? 'fallback-iframe' : 'missing-iframe'", None, None, gtk::gio::Cancellable::NONE, |_| {});
        until(&|| player.title().as_deref() == Some("fallback-iframe"));
        video_starts.set(0);
        assert_ne!(page.video_recovery_revision.get(), previous_revision,
            "a new document in the same WebView must invalidate stale recovery callbacks");
        page.video_resume.emit_clicked();
        until(&|| page.error.root.is_visible());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        let replacement = page.media.borrow().as_ref().unwrap().1.player.clone();
        assert_eq!(replacement, player, "missing SDK must preserve the video");
        assert_eq!(replacement.network_session(), Some(session.clone()));
        let done = Rc::new(Cell::new(false));
        let complete = done.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || complete.set(true));
        until(&|| done.get());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, replacement, "missing SDK must not reload");
        assert_eq!(video_starts.get(), 0);
        assert_eq!(chat_starts.get(), 0, "manual recovery must not navigate the chat");
        eprintln!("manual control: unavailable preserved player, session and chat");
        page.error.hide();

        let slow = fixture.replace("setTimeout(() => emit(\"ready\"), 0);", "");
        assert_ne!(slow, fixture);
        player.load_html(&slow, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
        let elapsed = Rc::new(Cell::new(false));
        let complete = elapsed.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(15_300), move || complete.set(true));
        while !elapsed.get() {
            let ctx = gtk::glib::MainContext::default();
            while ctx.pending() { ctx.iteration(false); }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        video_starts.set(0);
        page.video_resume.emit_clicked();
        until(&|| page.error.root.is_visible());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player, "slow readiness must not reload");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        assert_eq!(player.network_session(), Some(session));
        assert_eq!(video_starts.get(), 0);
        assert_eq!(chat_starts.get(), 0);
        page.error.hide();
        eprintln!("manual control: SDK not ready after 15 seconds preserved player, session and chat");

        let account_fixture = fixture.replace("state.pauses += 1;", "state.pauses += 1; document.title = 'pause-sent';");
        replacement.load_html(&account_fixture, Some(origin));
        until(&|| !replacement.is_loading() && replacement.title().as_deref() == Some("ready"));
        let late_play = Rc::new(Cell::new(false));
        replacement.connect_title_notify({
            let late_play = late_play.clone();
            move |view| if view.title().as_deref() == Some("1:1") { late_play.set(true); }
        });
        page.video_resume.emit_clicked();
        until(&|| replacement.title().as_deref() == Some("pause-sent"));
        assert!(page.select_account(2));
        let done = Rc::new(Cell::new(false));
        let complete = done.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || complete.set(true));
        until(&|| done.get());
        assert!(!late_play.get(), "the prior account must not receive a late play");
        assert!(replacement.parent().is_none(), "account switch must detach its prior video");
        assert!(page.media.borrow().is_none());
        eprintln!("manual control: account switch cancelled late play");
        win.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn changing_live_channel_discards_stale_views_and_keeps_the_account_session() {
        gtk::init().unwrap();
        let temp = std::env::temp_dir().join(format!("pokehub-lives-switch-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&temp.join("automacao"));
        let window = gtk::Window::builder().default_width(1920).default_height(1080)
            .child(&page.root).build();
        window.present();
        let loop_ = gtk::glib::MainLoop::new(None, false);
        let quit = loop_.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(350), move || quit.quit());
        loop_.run();
        assert!(page.root.is_mapped());

        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &["https://kick.com/beta".into()], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let (first_player, first_chat, session) = {
            let slot = page.media.borrow();
            let (_, media) = slot.as_ref().unwrap();
            (media.player.clone(), media.chat.clone(), media.player.network_session().unwrap())
        };
        page.selected.replace(Some(Channel::named(Platform::Kick, "beta").unwrap()));
        page.show_selection(true);
        let (player, chat) = {
            let media = page.media.borrow();
            let (_, media) = media.as_ref().unwrap();
            (media.player.clone(), media.chat.clone())
        };
        assert_ne!(player, first_player);
        assert_ne!(chat, first_chat);
        assert!(first_player.parent().is_none() && first_chat.parent().is_none());
        assert_eq!(player.network_session().unwrap(), session);
        assert_eq!(chat.network_session().unwrap(), session);
        assert!(player.is_muted() && chat.is_muted());

        page.show_selection(true);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player);
        page.set_video_hidden(true);
        page.tabs[2].emit_clicked();
        let current_channel_row = page.selection_buttons.borrow()[0].1.clone();
        current_channel_row.emit_clicked();
        let retried_player = page.media.borrow().as_ref().unwrap().1.player.clone();
        assert_ne!(retried_player, player);
        assert!(player.parent().is_none());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        assert_eq!(retried_player.network_session().unwrap(), session);
        assert!(retried_player.is_muted());
        assert!(page.video_cover.is_visible() && !retried_player.can_target());

        page.selected.replace(Some(Channel::named(Platform::Twitch, "gamma").unwrap()));
        page.show_selection(true);
        let media = page.media.borrow();
        let (_, media) = media.as_ref().unwrap();
        assert_ne!(media.player, retried_player);
        assert_ne!(media.chat, chat);
        assert!(retried_player.parent().is_none() && chat.parent().is_none());
        assert_eq!(media.player.network_session().unwrap(), session);
        assert_eq!(page.loaded_channel.borrow().as_ref().unwrap().name, "gamma");
        window.close();
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn cancelled_media_loads_keep_the_current_view_available() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let view = Media::new_view(&webkit6::NetworkSession::new_ephemeral());
        page.attach_video(&view, 1);
        view.load_html("<title>fixture video</title>", Some("http://localhost/"));
        let loop_ = gtk::glib::MainLoop::new(None, false);
        let quit = loop_.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || quit.quit());
        loop_.run();
        let uri = view.uri().unwrap();
        assert_eq!(uri.as_str(), "http://localhost/");
        let cancelled = gtk::glib::Error::new(webkit6::NetworkError::Cancelled, "fixture cancellation");
        assert!(view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &uri, &cancelled]));
        assert!(view.is_visible(), "a cancelled navigation must leave the view available");
        assert!(!page.error.root.is_visible());

        let failed = gtk::glib::Error::new(webkit6::NetworkError::Transport, "fixture transport failure");
        assert!(view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Committed, &uri, &failed]));
        assert!(!view.is_visible(), "a genuine load failure must mark the view unavailable");
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn lives_video_can_recover_after_an_off_page_process_termination() {
        gtk::init().unwrap();
        let temp = std::env::temp_dir().join(format!("pokehub-lives-recover-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&temp.join("automacao"));
        let stack = gtk::Stack::new();
        stack.add_named(&page.root, Some("lives"));
        stack.add_named(&gtk::Box::new(gtk::Orientation::Vertical, 0), Some("jogo"));
        let window = gtk::Window::builder().default_width(1920).default_height(1080)
            .child(&stack).build();
        window.present();
        let paint = || {
            let loop_ = gtk::glib::MainLoop::new(None, false);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || quit.quit());
            loop_.run();
        };
        paint();
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let slot = page.media.borrow();
        let (_, media) = slot.as_ref().unwrap();
        let player = media.player.clone();
        let chat = media.chat.clone();
        player.load_html("<title>fixture video</title>", Some("http://localhost/"));
        chat.load_html("<title>fixture chat</title>", Some("http://localhost/"));
        drop(slot);
        for _ in 0..12 {
            paint();
            if player.title().as_deref() == Some("fixture video") {
                break;
            }
        }
        assert_eq!(player.title().as_deref(), Some("fixture video"));
        stack.set_visible_child_name("jogo");
        paint();
        assert!(!player.is_mapped());
        let stopped = Rc::new(Cell::new(false));
        player.connect_web_process_terminated({
            let stopped = stopped.clone();
            move |_, _| stopped.set(true)
        });
        player.terminate_web_process();
        for _ in 0..12 {
            paint();
            if stopped.get() {
                break;
            }
        }
        assert!(stopped.get());
        assert!(!player.is_visible(), "a failed background view must be marked as unavailable");
        assert!(!page.error.root.is_visible());
        let restarting = Rc::new(Cell::new(false));
        player.connect_load_changed({
            let restarting = restarting.clone();
            move |_, event| {
                if event == webkit6::LoadEvent::Started {
                    restarting.set(true);
                }
            }
        });
        stack.set_visible_child_name("lives");
        for _ in 0..12 {
            paint();
            if restarting.get() {
                break;
            }
        }
        assert!(restarting.get(), "return to Lives must replace the failed document");
        assert!(player.is_visible());
        assert_eq!(chat.title().as_deref(), Some("fixture chat"));
        window.close();
        drop(player);
        drop(chat);
        drop(page);
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    #[ignore = "requires a GTK display"]
    #[cfg(feature = "lives-media")]
    fn visible_video_retries_one_crash_without_reloading_chat() {
        gtk::init().unwrap();
        let temp = std::env::temp_dir().join(format!("pokehub-visible-crash-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&temp.join("automacao"));
        let window = gtk::Window::builder().default_width(1920).default_height(1080)
            .child(&page.root).build();
        let wait = |ms| {
            let loop_ = gtk::glib::MainLoop::new(None, false);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || quit.quit());
            loop_.run();
        };
        window.present();
        wait(200);
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let current_media = || {
            let media = page.media.borrow();
            let (_, media) = media.as_ref().unwrap();
            (media.player.clone(), media.chat.clone())
        };
        let (first, chat) = current_media();
        first.load_html("<title>fixture video</title>", Some("http://localhost/"));
        chat.load_html("<title>fixture chat</title>", Some("http://localhost/"));
        for _ in 0..12 {
            wait(200);
            if first.title().as_deref() == Some("fixture video")
                && chat.title().as_deref() == Some("fixture chat")
            {
                break;
            }
        }
        assert!(first.is_mapped());
        assert_eq!(first.title().as_deref(), Some("fixture video"));
        let crash = webkit6::WebProcessTerminationReason::Crashed;
        first.emit_by_name::<()>("web-process-terminated", &[&crash]);
        for _ in 0..12 {
            wait(200);
            if current_media().0 != first {
                break;
            }
        }
        let (replacement, same_chat) = current_media();
        assert_ne!(replacement, first, "the visible player must be replaced automatically");
        assert_eq!(same_chat, chat);
        assert_eq!(chat.title().as_deref(), Some("fixture chat"));
        assert_eq!(replacement.network_session(), first.network_session());
        assert!(replacement.is_muted());
        assert!(first.parent().is_none());
        replacement.load_html("<title>replacement</title>", Some("http://localhost/"));
        for _ in 0..12 {
            wait(200);
            if replacement.title().as_deref() == Some("replacement") {
                break;
            }
        }
        assert!(replacement.is_mapped());
        replacement.emit_by_name::<()>("web-process-terminated", &[&webkit6::WebProcessTerminationReason::TerminatedByApi]);
        assert!(!page.error.action_button().is_visible(), "an intentional API termination must not expose retry");
        replacement.set_visible(true);
        wait(200);
        replacement.emit_by_name::<()>("web-process-terminated", &[&crash]);
        wait(850);
        assert_eq!(current_media().0, replacement, "no retry loop after a second crash");
        assert!(!replacement.is_visible());
        assert!(page.error.root.is_visible());
        let retry = page.error.action_button();
        assert!(retry.is_visible());
        retry.emit_clicked();
        let (manual, same_chat) = current_media();
        assert_ne!(manual, replacement, "the user can retry after the capped crash attempt");
        assert_eq!(same_chat, chat);
        assert_eq!(manual.network_session(), replacement.network_session());
        window.close();
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    #[ignore = "requires a GTK display"]
    #[cfg(feature = "lives-media")]
    fn kick_video_failed_load_can_be_retried_without_reloading_chat() {
        gtk::init().unwrap();
        let temp = std::env::temp_dir().join(format!("pokehub-kick-failure-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&temp.join("automacao"));
        let window = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        let wait = |name: &str, condition: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while !condition() && std::time::Instant::now() < deadline {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(condition(), "fixture condition timed out: {name}");
            eprintln!("fixture gate: {name}");
        };
        window.present();
        wait("page mapped", &|| page.root.is_mapped());
        page.set_catalog(&[], &["https://kick.com/beta".into()], true);
        page.tabs[2].emit_clicked();
        let channel = Channel::named(Platform::Kick, "beta").unwrap();
        page.selected.replace(Some(channel.clone()));
        page.loaded_channel.replace(Some(channel));
        let session = webkit6::NetworkSession::new_ephemeral();
        let media = Media::with_session(&session);
        let player = media.player.clone();
        let chat = media.chat.clone();
        player.connect_load_changed(|view, event| {
            eprintln!("fixture load {event:?} target={} local_fixture={}", view.uri().as_deref() == Some("http://127.0.0.1:9/kick-video"), view.uri().as_deref() == Some("http://localhost/"));
        });
        let failures = Rc::new(Cell::new(0));
        player.connect_load_failed({ let failures = failures.clone(); move |view, _, uri, error| {
            eprintln!("fixture failure current_present={} matches={} cancelled={}", view.uri().is_some(), view.uri().as_deref() == Some(uri), error.matches(webkit6::NetworkError::Cancelled));
            if uri.starts_with("http://127.0.0.1:9/kick-video") && !error.matches(webkit6::NetworkError::Cancelled) { failures.set(failures.get() + 1); }
            false
        }});
        page.attach_video(&player, 1);
        page.chat.root.add_overlay(&chat);
        page.observe_media_errors(&chat, 1, "chat", "Não foi possível carregar o chat.");
        page.media.replace(Some((1, media)));
        page.show_selection(false);
        player.load_html("<title>fixture video</title><iframe src='http://127.0.0.1:9/subframe'></iframe>", Some("http://localhost/"));
        wait("video local ready", &|| player.title().as_deref() == Some("fixture video") && !player.is_loading());
        assert!(player.is_visible(), "a failed subframe must not hide the main video");
        assert!(!page.error.action_button().is_visible(), "a failed subframe must not expose retry");
        chat.stop_loading();
        chat.load_html("<title>fixture chat</title>", Some("http://localhost/"));
        wait("chat local ready", &|| chat.title().as_deref() == Some("fixture chat"));
        let chat_starts = Rc::new(Cell::new(0));
        chat.connect_load_changed({ let starts = chat_starts.clone(); move |_, event| {
            if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); }
        }});
        let stale_error = gtk::glib::Error::new(webkit6::NetworkError::Transport, "fixture old failure");
        player.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &"http://localhost/old", &stale_error]);
        assert!(player.is_visible(), "old navigation failure must not hide the current video");
        assert!(!page.error.root.is_visible());
        assert!(!page.error.action_button().is_visible(), "stale failures must not expose retry");
        player.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &"about:blank", &stale_error]);
        assert!(player.is_visible(), "about:blank failures must not hide the current video");
        assert!(!page.error.action_button().is_visible(), "about:blank must not expose retry");
        let cancelled = gtk::glib::Error::new(webkit6::NetworkError::Cancelled, "fixture cancellation");
        player.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &"http://localhost/", &cancelled]);
        assert!(player.is_visible());
        assert!(!page.error.action_button().is_visible(), "cancelled navigation must not expose retry");
        let stale_denied = Rc::new(Cell::new(false));
        player.connect_load_changed({ let page = page.clone(); let stale_denied = stale_denied.clone(); move |view, event| {
            if event == webkit6::LoadEvent::Started && view.uri().as_deref() == Some("http://127.0.0.1:9/kick-video") {
                let old = gtk::glib::Error::new(webkit6::NetworkError::Transport, "old request");
                view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &"http://localhost/old", &old]);
                stale_denied.set(view.is_visible() && !page.error.root.is_visible());
            }
        }});
        player.load_uri("http://127.0.0.1:9/kick-video");
        wait("network load failure", &|| failures.get() == 1 && !player.is_loading());
        assert!(stale_denied.get(), "late A failure during B must not hide B");
        assert!(!player.is_visible(), "actual failed navigation must make the video unavailable");
        assert!(page.error.root.is_visible(), "actual failed navigation must show the native error");
        let obsolete_action = page.error.action_button();
        assert!(obsolete_action.is_visible());
        assert!(page.video_toggle.is_visible());
        assert!(page.video_toggle.is_mapped(), "the hide control must be on the displayed page");
        page.video_toggle.emit_clicked();
        assert!(page.video_cover.is_visible());
        assert!(!obsolete_action.is_visible(), "hiding must remove the invalidated retry");
        page.video_toggle.emit_clicked();
        assert!(!page.video_cover.is_visible());
        assert!(!page.error.root.is_visible());
        obsolete_action.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        assert_eq!(chat_starts.get(), 0);

        player.set_visible(true);
        player.load_uri("http://127.0.0.1:9/kick-video?channel-stale");
        wait("channel failure", &|| failures.get() == 2 && !player.is_loading());
        let stale_channel_action = page.error.action_button();
        assert!(stale_channel_action.is_visible());
        assert_eq!(stale_channel_action.label().as_deref(), Some("Tentar novamente o vídeo"));
        page.selected.replace(Some(Channel::named(Platform::Kick, "gamma").unwrap()));
        stale_channel_action.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player,
            "a retry captured for beta must not run after selection changes");
        assert!(!page.error.root.is_visible());
        page.selected.replace(Some(Channel::named(Platform::Kick, "beta").unwrap()));

        player.set_visible(true);
        player.load_uri("http://127.0.0.1:9/kick-video?account-stale");
        wait("account network load failure", &|| failures.get() == 3 && !player.is_loading());
        let stale_account_action = page.error.action_button();
        assert!(stale_account_action.is_visible());
        page.account.set(2);
        stale_account_action.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player,
            "a retry captured for account 1 must not run after account changes");
        assert!(!page.error.root.is_visible());
        page.account.set(1);

        player.set_visible(true);
        player.load_uri("http://127.0.0.1:9/kick-video?revision-stale");
        wait("revision network load failure", &|| failures.get() == 4 && !player.is_loading());
        let stale_revision_action = page.error.action_button();
        assert!(stale_revision_action.is_visible());
        page.invalidate_video_recovery();
        stale_revision_action.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player,
            "a retry from an earlier revision must not replace the player");

        player.set_visible(true);
        player.load_uri("http://127.0.0.1:9/kick-video?navigation-stale");
        wait("navigation network load failure", &|| failures.get() == 5 && !player.is_loading());
        let stale_navigation_action = page.error.action_button();
        assert!(stale_navigation_action.is_visible());
        player.load_html("<title>new document</title>", Some("http://localhost/new"));
        wait("new document", &|| player.title().as_deref() == Some("new document"));
        assert!(!stale_navigation_action.is_visible());
        stale_navigation_action.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player,
            "an old action must not replace a new document");

        player.set_visible(true);
        player.load_uri("http://127.0.0.1:9/kick-video?confirmed-retry");
        wait("retry network load failure", &|| failures.get() == 6 && !player.is_loading());
        let retry = page.error.action_button();
        assert!(retry.is_visible());
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "beta");
        assert_eq!(page.loaded_channel.borrow().as_ref().unwrap().name, "beta");
        retry.emit_clicked();
        let slot = page.media.borrow();
        let (owner, current) = slot.as_ref().unwrap();
        assert_eq!(*owner, 1);
        assert_ne!(current.player, player, "retry replaces only the video");
        assert_eq!(current.chat, chat);
        assert_eq!(chat_starts.get(), 0, "retry must not initiate a chat load");
        assert_eq!(current.player.network_session(), player.network_session());
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "beta");
        assert_eq!(page.loaded_channel.borrow().as_ref().unwrap().name, "beta");
        let replacement = current.player.clone();
        drop(slot);
        retry.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, replacement,
            "the same action cannot start a second retry");
        window.close();
        drop(page);
        let _ = std::fs::remove_dir_all(temp);
    }

    #[test]
    #[ignore = "requires a GTK display"]
    #[cfg(feature = "lives-media")]
    fn crash_retry_does_not_replace_a_new_document() {
        gtk::init().unwrap();
        let temp = std::env::temp_dir().join(format!("pokehub-crash-document-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&temp.join("automacao"));
        let window = gtk::Window::builder().default_width(1600).default_height(1000)
            .child(&page.root).build();
        let wait = |ms| {
            let loop_ = gtk::glib::MainLoop::new(None, false);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || quit.quit());
            loop_.run();
        };
        window.present();
        wait(200);
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let (player, chat) = {
            let slot = page.media.borrow();
            let (_, media) = slot.as_ref().unwrap();
            (media.player.clone(), media.chat.clone())
        };
        player.load_html("<title>original</title>", Some("http://localhost/"));
        for _ in 0..12 {
            wait(100);
            if player.title().as_deref() == Some("original") { break; }
        }
        assert_eq!(player.title().as_deref(), Some("original"));
        player.emit_by_name::<()>("web-process-terminated", &[&webkit6::WebProcessTerminationReason::Crashed]);
        player.load_html("<title>new document</title>", Some("http://localhost/"));
        wait(900);
        let slot = page.media.borrow();
        let (_, current) = slot.as_ref().unwrap();
        assert_eq!(current.player, player, "stale crash retry must not replace the new document");
        assert_eq!(current.chat, chat);
        assert_eq!(player.title().as_deref(), Some("new document"));
        drop(slot);

        player.set_visible(true);
        wait(100);
        assert!(player.is_mapped());
        page.set_catalog(&["https://www.twitch.tv/alpha".into(), "https://www.twitch.tv/gamma".into()], &[], true);
        player.emit_by_name::<()>("web-process-terminated", &[&webkit6::WebProcessTerminationReason::Crashed]);
        let row = page.selection_buttons.borrow().iter()
            .find(|(channel, _)| channel.name == "gamma").unwrap().1.clone();
        row.emit_clicked();
        let (selected_player, selected_chat) = {
            let slot = page.media.borrow();
            let (_, media) = slot.as_ref().unwrap();
            (media.player.clone(), media.chat.clone())
        };
        assert_ne!(selected_player, player);
        wait(900);
        let slot = page.media.borrow();
        let (_, current) = slot.as_ref().unwrap();
        assert_eq!(current.player, selected_player, "old retry must not replace a later selection");
        assert_eq!(current.chat, selected_chat);
        drop(slot);
        window.close();
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn detached_channel_rows_cannot_select_or_open() {
        gtk::init().unwrap();
        let opened = Rc::new(RefCell::new(Vec::new()));
        let page = build(
            Rc::new(Cell::new(1)),
            Rc::new({
                let opened = opened.clone();
                move |account, url, _| opened.borrow_mut().push((account, url))
            }),
            None,
        );
        let controls = || {
            let select = page.selection_buttons.borrow()[0].1.clone();
            let official = select
                .parent()
                .unwrap()
                .last_child()
                .unwrap()
                .last_child()
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap();
            (select, official)
        };
        let twitch = ["https://www.twitch.tv/alpha".to_owned()];
        page.set_catalog(&twitch, &[], true);
        let (original_select, original_official) = controls();

        page.refresh();
        let (previous_select, previous_official) = controls();
        original_select.emit_clicked();
        original_official.emit_clicked();
        assert!(page.selected.borrow().is_none(), "a refreshed row was detached");
        assert!(opened.borrow().is_empty());

        assert!(page.select_account(2));
        page.set_catalog(&twitch, &[], true);
        previous_select.emit_clicked();
        previous_official.emit_clicked();
        assert!(
            page.selected.borrow().is_none(),
            "the previous account's row was detached"
        );
        assert!(opened.borrow().is_empty());

        let (current_select, current_official) = controls();
        current_select.emit_clicked();
        current_official.emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "alpha");
        assert_eq!(*opened.borrow(), [(2, twitch[0].clone())]);
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn lives_layout_uses_the_selected_catalog_and_keeps_actions_independent() {
        gtk::init().unwrap();
        let css = gtk::CssProvider::new();
        css.load_from_data(&format!("{STYLE}\n{}", crate::chrome_pages::TOAST_STYLE));
        gtk::style_context_add_provider_for_display(
            &gtk::gdk::Display::default().unwrap(),
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let account = Rc::new(Cell::new(1));
        let click = Rc::new(RefCell::new(None));
        let page = build(
            account.clone(),
            Rc::new({
                let click = click.clone();
                move |account, url, _| {
                    click.replace(Some((account, url)));
                }
            }),
            None,
        );
        let window = gtk::Window::builder()
            .default_width(1024)
            .default_height(675)
            .child(&page.root)
            .build();
        window.present();
        let paint = || {
            let loop_ = gtk::glib::MainLoop::new(None, false);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(130), move || {
                quit.quit()
            });
            loop_.run();
        };
        let twitch = (1..=8)
            .map(|i| format!("https://www.twitch.tv/twitch{i}"))
            .collect::<Vec<_>>();
        let kick = (1..=6)
            .map(|i| format!("https://kick.com/kick-{i}"))
            .collect::<Vec<_>>();
        let viewer_counts = BTreeMap::from([
            (kick[0].clone(), 1_205),
            (kick[1].clone(), 84),
            (kick[2].clone(), 863),
        ]);
        page.update_catalog(&twitch, &kick, &viewer_counts, true);
        paint();
        assert_eq!(page.counts[0].text(), "14");
        assert_eq!(page.counts[1].text(), "8");
        assert_eq!(page.counts[2].text(), "6");
        page.update_catalog(&twitch, &kick, &viewer_counts, false);
        assert_eq!(page.counts[0].text(), "14", "an aggregated partial refresh preserves still-fresh channels");
        assert_eq!(page.selection_buttons.borrow().len(), 8);
        page.tabs[2].emit_clicked();
        assert_eq!(page.selection_buttons.borrow().len(), 6);
        let first = page.selection_buttons.borrow()[0].1.clone();
        first.emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "kick-1");
        assert!(click.borrow().is_none());
        assert!(page.video_toggle.is_visible());
        assert!(!page.chest.is_visible());
        #[cfg(feature = "lives-media")]
        assert!(!page.video_resume.is_visible(), "the manual Twitch action must not appear for Kick");
        let item = page.list.first_child().unwrap();
        let strip = item.last_child().unwrap();
        let reading = |strip: gtk::Widget| {
            strip.last_child().unwrap().last_child().unwrap().last_child().unwrap()
                .downcast::<gtk::Label>().unwrap().text()
        };
        assert_eq!(reading(strip.clone()), "Indisponível");
        assert_eq!(reading(balance_strip(Some(0)).upcast()), "0 pts");
        assert_eq!(reading(balance_strip(Some(1240)).upcast()), "1.240 pts");
        let row = item.first_child().unwrap();
        let official = row.last_child().unwrap().last_child().unwrap().downcast::<gtk::Button>().unwrap();
        assert!(official.has_css_class("lives-official"));
        let metric = official.prev_sibling().unwrap();
        let audience = metric.last_child().unwrap()
            .downcast::<gtk::Label>().unwrap();
        assert_eq!(audience.text(), "1.205");
        paint();
        let frame = official.compute_bounds(&row).unwrap();
        assert_eq!((frame.width(), frame.height()), (24.0, 24.0));
        assert_eq!(strip.height(), 17);
        let gap = |item: gtk::Widget| {
            let row = item.first_child().unwrap();
            let arrow = row.last_child().unwrap().last_child().unwrap();
            let viewers = arrow.prev_sibling().unwrap().last_child().unwrap();
            let arrow = arrow.compute_bounds(&row).unwrap();
            let viewers = viewers.compute_bounds(&row).unwrap();
            arrow.x() - viewers.x() - viewers.width()
        };
        let two_digits = item.next_sibling().unwrap();
        let three_digits = two_digits.next_sibling().unwrap();
        assert_eq!(gap(two_digits), gap(three_digits));
        assert_eq!(gap(item), 4.0);
        official.emit_clicked();
        assert_eq!(*click.borrow(), Some((1, "https://kick.com/kick-1".into())));
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "kick-1");
        page.tabs[1].emit_clicked();
        let twitch_button = page.selection_buttons.borrow()[0].1.clone();
        twitch_button.emit_clicked();
        paint();
        assert!(page.chest.is_visible());
        #[cfg(feature = "lives-media")]
        assert!(page.video_resume.is_visible() && page.video_resume.is_mapped());
        for action in [&page.video_toggle, &page.chest] {
            let rect = action.compute_bounds(&page.root).unwrap();
            assert_eq!((rect.width(), rect.height()), (32.0, 32.0));
        }
        let chat_before = page.chat.title.text();
        page.video_toggle.emit_clicked();
        assert!(page.video_cover.is_visible());
        assert_eq!(page.video_toggle.tooltip_text().as_deref(), Some("Mostrar vídeo"));
        assert_eq!(page.chat.title.text(), chat_before);
        page.video_toggle.emit_clicked();
        assert!(!page.video_cover.is_visible());
        click.replace(None);
        page.chest.emit_clicked();
        assert!(click.borrow().is_none(), "the chest must not open an external browser");
        assert!(page.error.root.is_visible());
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "twitch1");
        page.error.hide();

        page.input
            .set_text("https://kick.com/added, https://www.twitch.tv/manual");
        page.input.emit_activate();
        assert_eq!(page.manual.borrow()[0].len(), 2);
        assert_eq!(page.counts[0].text(), "14");
        assert_eq!(page.counts[1].text(), "8");
        assert!(page.error.root.has_css_class("neutral"));
        page.error.hide();
        account.set(2);
        first.emit_clicked();
        page.chest.emit_clicked();
        assert!(click.borrow().is_none());
        assert!(!page.error.root.is_visible());
        page.reset(2);
        assert!(!page.video_cover.is_visible());
        assert!(!page.video_toggle.is_visible());
        assert!(!page.chest.is_visible());
        #[cfg(feature = "lives-media")]
        assert!(!page.video_resume.is_visible());
        assert!(!page.counts[0].is_visible());
        assert!(page.manual.borrow()[1].is_empty());
        assert!(page.selected.borrow().is_none());
        assert_eq!(page.player.title.text(), "Nenhuma live selecionada");
        assert_eq!(page.chat.title.text(), "Chat em espera");
        assert!(!page.empty.root.is_visible());
        account.set(1);
        page.reset(1);
        assert_eq!(page.selection_buttons.borrow().len(), 2);
        page.set_catalog(&[], &[], true);
        assert_eq!(page.counts[0].text(), "0");
        account.set(2);
        page.reset(2);
        page.set_catalog(&[], &[], true);
        assert!(page.empty.root.is_visible());
        page.catalog_waiting();
        assert!(!page.empty.root.is_visible());
        page.set_catalog(&[], &[], true);
        assert!(page.empty.root.is_visible());
        page.set_catalog(&twitch, &kick, true);
        assert!(!page.empty.root.is_visible());
        page.input.set_text("https://invalid.example/channel");
        page.input.emit_activate();
        assert!(page.error.root.is_visible());
        paint();
        let plate = page.error.root.first_child().unwrap();
        let toast = plate.compute_bounds(&page.root).unwrap();
        assert_eq!(toast.x(), 12.0, "{toast:?}");
        assert_eq!(page.root.height() as f32 - toast.y() - toast.height(), 12.0, "{toast:?}");
        let close = page.error.root.last_child().unwrap().last_child().unwrap();
        close.downcast::<gtk::Button>().unwrap().emit_clicked();
        assert!(!page.error.root.is_visible());
        let compact = gtk::Overlay::new();
        compact.set_child(Some(&gtk::Box::new(gtk::Orientation::Vertical, 0)));
        let compact_toast = ErrorToast::new();
        compact.add_overlay(&compact_toast.root);
        let compact_window = gtk::Window::builder()
            .default_width(320)
            .default_height(240)
            .child(&compact)
            .build();
        compact_window.present();
        paint();
        compact_toast.show_action("Não foi possível carregar o vídeo.", "Tentar novamente o vídeo", || {});
        paint();
        let title = compact_toast.root.last_child().unwrap().first_child().unwrap()
            .next_sibling().unwrap().first_child().unwrap().downcast::<gtk::Label>().unwrap();
        let action = compact_toast.action_button();
        assert_eq!(compact.width(), 320);
        assert_eq!(title.layout().line_count(), 1);
        assert!(!title.layout().is_ellipsized());
        assert!(action.is_visible());
        assert_eq!(action.label().as_deref(), Some("Tentar novamente o vídeo"));
        let action_label = action.child().unwrap().downcast::<gtk::Label>().unwrap();
        for (name, state) in [("normal", gtk::StateFlags::NORMAL), ("hover", gtk::StateFlags::PRELIGHT),
            ("focus", gtk::StateFlags::FOCUSED | gtk::StateFlags::FOCUS_VISIBLE)] {
            action.set_state_flags(state, true);
            paint();
            let color = action_label.color();
            eprintln!("retry label {name}: {color:?}");
            assert!(color.red() > 0.98 && color.green() > 0.98 && color.blue() > 0.98 && color.alpha() > 0.98,
                "retry label must be white in {name}: {color:?}");
        }
        action.unset_state_flags(gtk::StateFlags::PRELIGHT | gtk::StateFlags::FOCUSED | gtk::StateFlags::FOCUS_VISIBLE);
        assert!(compact_toast.root.width() < 300);
        let toast_bounds = compact_toast.root.compute_bounds(&compact).unwrap();
        let action_bounds = action.compute_bounds(&compact).unwrap();
        assert!(action_bounds.x() >= toast_bounds.x());
        assert!(action_bounds.x() + action_bounds.width() <= toast_bounds.x() + toast_bounds.width());
        compact_toast.hide();
        compact_window.close();
        page.tabs[1].emit_clicked();
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let content = page
            .root
            .first_child()
            .unwrap()
            .first_child()
            .unwrap()
            .first_child()
            .unwrap();
        let checklist = content.last_child().unwrap();
        window.set_child(gtk::Widget::NONE);
        window.close();
        let mut previous_toast_width = 0;
        for width in [1024, 1440, 1920] {
            let window = gtk::Window::builder()
                .default_width(width)
                .default_height(760)
                .child(&page.root)
                .build();
            window.present();
            paint();
            assert_eq!(page.root.width(), width);
            #[cfg(feature = "lives-media")]
            {
                let resume = page.video_resume.compute_bounds(&page.root).unwrap();
                let hide = page.video_toggle.compute_bounds(&page.root).unwrap();
                let chest = page.chest.compute_bounds(&page.root).unwrap();
                assert!(page.video_resume.is_mapped());
                assert!(resume.x() + resume.width() <= hide.x(), "{width}: {resume:?} {hide:?}");
                assert!(hide.x() + hide.width() <= chest.x(), "{width}: {hide:?} {chest:?}");
                eprintln!("resume control {width}: {resume:?}");
            }
            if width == 1024 {
                page.error.show_action("Não foi possível carregar o vídeo.", "Tentar novamente o vídeo", || {});
            } else {
                page.error.show("Não foi possível ler os canais.", "Vamos tentar de novo.");
            }
            paint();
            let title = page.error.root.last_child().unwrap().first_child().unwrap()
                .next_sibling().unwrap().first_child().unwrap().downcast::<gtk::Label>().unwrap();
            assert_eq!(title.layout().line_count(), 1);
            assert!(!title.layout().is_ellipsized(), "{width}: {}", title.text());
            assert!(page.error.root.width() <= width - 24);
            assert!(page.error.root.width() >= previous_toast_width);
            if width == 1024 {
                let action = page.error.action_button();
                assert!(action.is_visible());
                let toast = page.error.root.compute_bounds(&page.root).unwrap();
                let bounds = action.compute_bounds(&page.root).unwrap();
                assert!(bounds.x() >= toast.x());
                assert!(bounds.x() + bounds.width() <= toast.x() + toast.width());
            }
            previous_toast_width = page.error.root.width();
            page.error.hide();
            let content_bounds = content.compute_bounds(&page.root).unwrap();
            let inset = crate::chrome_pages::content_inset(width).max(width / 20);
            assert_eq!(content_bounds.x(), inset as f32);
            assert_eq!(content_bounds.width(), width as f32 - 2.0 * content_bounds.x());
            let video = page.player.root.compute_bounds(&page.root).unwrap();
            assert!((video.height() - video.width() * 9.0 / 16.0).abs() <= 1.0, "{video:?}");
            #[cfg(feature = "lives-media")]
            page.composer.set_visible(false);
            paint();
            let chat_body = page.chat.root.parent().unwrap();
            let chat = page.chat.root.compute_bounds(&chat_body).unwrap();
            assert_eq!((chat.x(), chat.y()), (0.0, 0.0), "{chat:?}");
            assert_eq!(
                (chat.width(), chat.height()),
                (chat_body.width() as f32, chat_body.height() as f32),
                "{chat:?}"
            );
            #[cfg(feature = "lives-media")]
            page.composer.set_visible(true);
            let mut cards = Vec::new();
            let mut baselines = Vec::new();
            let mut child = checklist.first_child();
            while let Some(card) = child {
                cards.push(card.compute_bounds(&page.root).unwrap());
                let mut part = card.first_child();
                while let Some(widget) = part {
                    if widget.has_css_class("lives-caption") {
                        let label = widget.downcast::<gtk::Label>().unwrap();
                        let y = label.compute_bounds(&page.root).unwrap().y();
                        baselines.push(y + label.layout().baseline() as f32 / gtk::pango::SCALE as f32);
                        break;
                    }
                    part = widget.next_sibling();
                }
                child = card.next_sibling();
            }
            assert_eq!(cards.len(), 4);
            assert_eq!(baselines.len(), 4);
            assert!(baselines.iter().all(|y| (*y - baselines[0]).abs() <= 1.0), "{baselines:?}");
            for pair in cards.windows(2) {
                assert!((pair[0].width() - pair[1].width()).abs() <= 1.0);
                assert_eq!(pair[1].x() - pair[0].x() - pair[0].width(), 5.0);
            }
            eprintln!("Lives GTK {width}: checklist {cards:?}");
            if width <= 1440 && let Some(dir) = std::env::var_os("POKEAFK_LIVES_CAPTURE_DIR") {
                paint();
                let snapshot = gtk::Snapshot::new();
                window.snapshot_child(&page.root, &snapshot);
                let node = snapshot.to_node().unwrap();
                window.renderer().unwrap().render_texture(&node, None)
                    .save_to_png(std::path::Path::new(&dir).join(format!("lives-{width}.png")))
                    .unwrap();
            }
            window.set_child(gtk::Widget::NONE);
            window.close();
        }
    }

    #[test]
    fn manual_batch_is_atomic_canonical_and_bounded_per_platform() {
        let batch = manual_batch(
            "https://www.twitch.tv/One, twitch.tv/two, kick.com/ONE, kick.com/kick-two",
            None,
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(batch.len(), 4);
        assert_eq!(batch[0].url(), "https://www.twitch.tv/one");
        assert_eq!(batch[2].url(), "https://kick.com/one");
        assert!(manual_batch("one, @ONE", Some(Platform::Twitch), &[], &[]).is_err());
        assert!(manual_batch("one,two,three", Some(Platform::Twitch), &[], &[]).is_err());
        assert!(
            manual_batch(
                "https://twitch.tv/one, kick.com/new",
                None,
                &batch[..1],
                &[]
            )
            .is_err()
        );
        for invalid in [
            "https://kick.com@foreign.test/faked",
            "https://kick.com/one?target=2",
            "unscoped",
            "kick.com/one/new",
        ] {
            assert!(manual_batch(invalid, None, &[], &[]).is_err());
        }
    }
}

#[cfg(test)]
mod guard_phase_comparison {
    use super::*;
    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn synthetic_phase_full_decision() {
        use webkit6::prelude::*;
        let phase=std::env::var("PK_SYNTHETIC_PHASE").unwrap();
        assert!(matches!(phase.as_str(), "program" | "commercial"));
        eprintln!("SYNTHETIC_PHASE {phase}");
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        #[cfg(feature = "dev-logs")]
        let diagnostic_dir = std::env::temp_dir().join(format!("pokehub-stage-test-{}",std::process::id()));
        #[cfg(feature = "dev-logs")]
        page.enable_media(&diagnostic_dir);
        let win = gtk::Window::builder().default_width(1600).default_height(1000).child(&page.root).build();
        win.present();
        let until = |ready: &dyn Fn() -> bool| {
            let deadline=std::time::Instant::now()+std::time::Duration::from_secs(30);
            while !ready() && std::time::Instant::now()<deadline {
                let ctx=gtk::glib::MainContext::default();
                while ctx.pending() {ctx.iteration(false);}
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture did not reach expected state");
        };
        until(&|| page.root.is_mapped());
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let child_origin=format!("http://{}",listener.local_addr().unwrap());
        let server=std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut stream, _)=listener.accept().unwrap();
            let mut bytes=[0u8;4096]; let _=stream.read(&mut bytes);
            let body=r#"<video></video><script>addEventListener('message',e=>{if(e.data==='resume')setTimeout(()=>parent.postMessage('resumed-next','*'),100)})</script>"#;
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        });
        let session=webkit6::NetworkSession::new_ephemeral();
        let media=Media::with_session(&session);
        page.attach_video(&media.player,1);page.chat.root.add_overlay(&media.chat);
        let player=media.player.clone();let chat=media.chat.clone();page.media.replace(Some((1,media)));
        page.set_catalog(&["https://www.twitch.tv/alpha".into()],&[],true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let original=crate::chrome_lives_media::TWITCH_MONITOR;
        // Supply synthetic media values inside the existing isolated world; all production guards remain.
        let inject=r#"      const v=document.querySelector('video');
      const n=window.__sample=(window.__sample||0)+1;
      if(v) {
        Object.defineProperties(v, {
          paused: {configurable:true,get:()=>false}, ended:{configurable:true,get:()=>false},
          seeking:{configurable:true,get:()=>false}, readyState:{configurable:true,get:()=>4},
          currentTime:{configurable:true,get:()=>Math.min(n,2)},
          buffered:{configurable:true,get:()=>({length:1,end:()=>n})}
        });
        v.getVideoPlaybackQuality=()=>({totalVideoFrames:Math.min(n,2)*10});
      }
      let metrics=[0,0,0,0];"#;
        assert!(original.contains("      let metrics=[0,0,0,0];"));
        let script=original.replace("      let metrics=[0,0,0,0];",inject)
            .replace("https://player.twitch.tv",&child_origin);
        page.twitch_monitor.borrow().as_ref().unwrap().1.borrow_mut().set_test_script(script);
        let fixture=crate::chrome_lives_media::twitch_embed("alpha").replace(
            r#"<script src="https://player.twitch.tv/js/embed/v1.js"></script>"#,
            r#"<title>ready</title><script>
                const listeners = new Map(); let paused=false, pauses=0, plays=0;
                function emit(e) { listeners.get(e)?.(); }
                class Player {
                  constructor() {
                    const f=document.createElement('iframe');
                    f.src='__CHILD_URL__/child';
                    addEventListener('message',e=>{if(e.source===f.contentWindow && e.data==='resumed-next')document.title=`resumed-next:${pauses}:${plays}`});
                    document.getElementById('player').appendChild(f);
                    setTimeout(()=>{emit('ready');emit('playing')},0);
                  }
                  getChannel(){return 'alpha'} isPaused(){return paused}
                  addEventListener(e,cb){listeners.set(e,cb)}
                  pause(){pauses++;paused=true;document.title=`pause-wait:${pauses}:${plays}`;setTimeout(()=>emit('pause'),300)}
                  play(){plays++;paused=false;document.title=`pause:${pauses}:play:${plays}`;emit('playing');document.querySelector('iframe').contentWindow.postMessage('resume','*')}
                }
                Object.assign(Player,{READY:'ready',ONLINE:'online',OFFLINE:'offline',PAUSE:'pause',PLAYING:'playing',PLAYBACK_BLOCKED:'blocked'});
                window.Twitch={Player};
            </script>"#,
        );
        let fixture=fixture.replace("__CHILD_URL__",&child_origin);
        let origin=crate::chrome_lives_media::EMBED_ORIGIN;
        chat.load_html("<title>chat-stays</title>",Some(origin));
        player.load_html(&fixture,Some(origin));
        let elapsed = std::time::Instant::now();
        while elapsed.elapsed() < std::time::Duration::from_secs(33) {
            let ctx = gtk::glib::MainContext::default();
            while ctx.pending() { ctx.iteration(false); }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(player.title().as_deref(), Some("ready"), "unknown phase must not pause or play");
        #[cfg(feature = "dev-logs")]
        {
            let contents = std::fs::read_to_string(diagnostic_dir.join("atividade/eventos.jsonl")).unwrap();
            assert!(contents.contains("stall_confirmed"), "must exercise the authentic stall");
            assert!(contents.contains("program_phase_unknown"), "must reach the native eligibility decision");
            assert!(contents.contains("status=complete"), "monitor must deliver its next summary");
            assert!(!contents.contains("pause_sent"), "the monitor must not send pause");
        }
        assert!(page.pending_automatic_pause.borrow().is_none());
        page.video_resume.emit_clicked();
        until(&|| player.title().as_deref() == Some("resumed-next:1:1"));
        eprintln!("RESULT phase={phase} monitor_detected=true automatic_pause=0 manual_pause=1 manual_play=1");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player,player);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat,chat);
        assert_eq!(chat.title().as_deref(),Some("chat-stays"));
        assert_eq!(player.uri().as_deref(),Some(origin));
        server.join().unwrap();
        assert_eq!(player.uri().as_deref(),Some(origin));
        // Private test process; earlier fixtures can stall while tearing WebKit down.
        std::process::exit(0);
    }
}

#[cfg(all(test, feature = "lives-media"))]
mod vertical_native_baseline_test {
    use super::*;
    #[test]
    #[ignore = "requires private GTK compositor"]
    fn native_page_resize_without_webview() {
        gtk::init().unwrap();
        let css=gtk::CssProvider::new();
        css.load_from_data(&format!("{STYLE}\n{}",crate::chrome_pages::TOAST_STYLE));
        gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(),&css,gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let page=build(Rc::new(Cell::new(1)),Rc::new(|_,_,_|{}),None);
        let window=gtk::Window::builder().default_width(700).default_height(900).child(&page.root).build();
        window.fullscreen();window.present();
        let paint=||{let t=std::time::Instant::now()+std::time::Duration::from_millis(650);while std::time::Instant::now()<t {
            while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}
            std::thread::sleep(std::time::Duration::from_millis(5));
        }};
        let mut observed=Vec::new();
        for (width,height) in [(700,900),(1024,760),(700,900)] {
            let out=std::process::Command::new(std::env::var("FIXTURE_SWAYMSG").unwrap())
                .args(["output","HEADLESS-1","resolution",&format!("{width}x{height}")]).output().unwrap();
            assert!(out.status.success());paint();
            let actual=page.root.width();
            observed.push(actual);
            let scroll = page.root.child().unwrap().downcast::<gtk::ScrolledWindow>().unwrap();
            let (min, page_width) = (scroll.hadjustment().upper(), scroll.hadjustment().page_size());
            eprintln!("SCROLL_HORIZONTAL width={actual} upper={min} page={page_width} value={}", scroll.hadjustment().value());
            assert!((min - page_width).abs() <= 1.0, "content should fit without horizontal scrolling");
            eprintln!("NATIVE_RESIZE requested={width} root={}x{} window={}x{} measure={:?} webviews=0",actual,page.root.height(),window.width(),window.height(),page.root.measure(gtk::Orientation::Horizontal,-1));
        }
        let path=format!("{}/native-back-700.png",std::env::var("FIXTURE_CAPTURE_DIR").unwrap());
        assert!(std::process::Command::new("/usr/bin/grim").arg(path).status().unwrap().success());
        eprintln!("NATIVE_RESULTS {observed:?}");
        assert_eq!(observed,[700,1024,700],"native page did not return to requested width");
        window.close();
    }
}
