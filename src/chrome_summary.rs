#[path = "chrome_summary_fonts.rs"]
pub(crate) mod fonts;

use crate::{
    chrome_dashboard::{self, DashboardData, HuntTarget, OrderEntry},
    chrome_restock::{self, Control, Status},
};
use gtk::prelude::*;
use gtk4 as gtk;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const SUMMARY_CSS: &str = include_str!("chrome_summary.css");
const SPECIES: &str = include_str!("../runtime/dashboard-icons/species.tsv");
const HOURS: [u64; 4] = [1, 8, 12, 24];
const ROW_HEIGHT: i32 = 24;
// Leave room for the one-minute publisher cadence while expiring panel-only reads promptly.
const EFFECTS_FRESH_SECONDS: u64 = 90;

const GAME_BADGES: [(&str, &str); 5] = [
    ("XP treinador", "xp"),
    ("XP Pokémon", "xpmon"),
    ("Drop", "drop"),
    ("Captura", "capture"),
    ("Shiny", "shiny"),
];

fn current_effects(data: &DashboardData, now: u64) -> Option<&[chrome_dashboard::Effect]> {
    let at = data.effects_at?;
    (data.effects.len() == GAME_BADGES.len()
        && now
            .checked_sub(at)
            .is_some_and(|age| data.parked_offline || age < EFFECTS_FRESH_SECONDS))
    .then(|| data.effects.as_slice())
}

const ICONS: [(&str, &[u8]); 6] = [
    ("xp", include_bytes!("../runtime/dashboard-icons/xp.png")),
    (
        "xpmon",
        include_bytes!("../runtime/dashboard-icons/xpmon.png"),
    ),
    (
        "drop",
        include_bytes!("../runtime/dashboard-icons/drop.png"),
    ),
    (
        "capture",
        include_bytes!("../runtime/dashboard-icons/capture.png"),
    ),
    (
        "shiny",
        include_bytes!("../runtime/dashboard-icons/shiny.png"),
    ),
    (
        "topidle",
        include_bytes!("../runtime/dashboard-icons/topidle.png"),
    ),
];

thread_local! {
    static SUMMARY_CSS_INSTALLED: Cell<bool> = const { Cell::new(false) };
}

fn install_css(widget: &impl IsA<gtk::Widget>) {
    SUMMARY_CSS_INSTALLED.with(|installed| {
        if installed.replace(true) {
            return;
        }
        let display = widget.display();
        let css = gtk::CssProvider::new();
        css.connect_parsing_error(|_, _, error| eprintln!("Estilo do resumo do Hub: {error}"));
        css.load_from_data(&format!("{SUMMARY_CSS}\n{}", crate::chrome_pages::skeleton::STYLE));
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    });
}

fn icon(name: &str, size: i32) -> gtk::Image {
    let bytes = ICONS
        .iter()
        .find_map(|(icon_name, bytes)| (*icon_name == name).then_some(*bytes))
        .unwrap_or_default();
    let picture = gtk::Image::new();
    picture.set_widget_name(name);
    picture.set_pixel_size(size);
    if let Ok(texture) = gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from(bytes)) {
        picture.set_paintable(Some(&texture));
    }
    picture
}

fn clear_box(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn countdown(due: u64, now: u64) -> String {
    let seconds = due.saturating_sub(now);
    if due <= now {
        return "AGORA".into();
    }
    if seconds >= 86_400 {
        format!(
            "{}d {:02}:{:02}",
            seconds / 86_400,
            (seconds / 3600) % 24,
            (seconds / 60) % 60
        )
    } else if seconds >= 3600 {
        format!(
            "{:02}:{:02}:{:02}",
            seconds / 3600,
            (seconds / 60) % 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn apply_layout_scale(widget: &gtk::Widget, layout_width: i32, compact: bool, wide: bool) {
    for (style, enabled) in [("resumo-narrow", compact), ("resumo-wide", wide)] {
        if enabled {
            widget.add_css_class(style);
        } else {
            widget.remove_css_class(style);
        }
    }
    if let Some(label) = widget.downcast_ref::<gtk::Label>() {
        let sizes = [
            ("resumo-title", [32, 53, 64]),
            ("resumo-heading", [17, 23, 26]),
            ("resumo-hunt-label", [8, 10, 12]),
            ("resumo-hunt-name", [12, 16, 20]),
            ("resumo-account-tag", [7, 8, 10]),
            ("resumo-account-name", [11, 15, 17]),
            ("resumo-timer-value", [10, 14, 14]),
            ("resumo-money", [18, 30, 35]),
            ("resumo-rate", [13, 17, 19]),
            ("resumo-ledger-title", [15, 18, 20]),
        ];
        let mode = if compact {
            0
        } else if wide {
            2
        } else {
            1
        };
        let width = f64::from(layout_width);
        let multiplier = (width * 0.025).clamp(17.0, 32.0);
        let size = if label.has_css_class("resumo-bonus-name") {
            Some((width * 0.0123).clamp(8.0, 14.0))
        } else if label.has_css_class("resumo-mult") {
            Some(multiplier)
        } else if label.has_css_class("resumo-times") {
            Some(multiplier * 0.63)
        } else {
            sizes
                .iter()
                .find(|(class, _)| label.has_css_class(class))
                .map(|(_, sizes)| f64::from(sizes[mode]))
        };
        if let Some(size) = size {
            let attrs = gtk::pango::AttrList::new();
            attrs.insert(gtk::pango::AttrSize::new_size_absolute(
                (size * f64::from(gtk::pango::SCALE)).round() as i32,
            ));
            label.set_attributes(Some(&attrs));
        }
    } else if let Some(image) = widget.downcast_ref::<gtk::Image>() {
        if image.has_css_class("resumo-bonus-icon")
            && let Some(sprite) = image.paintable()
        {
            // Use the approved HTML's image box and contain the sprite at its source ratio.
            let pixel_sprite = ICONS
                .iter()
                .find(|(key, _)| matches!(*key, "xpmon" | "drop") && *key == image.widget_name())
                .and_then(|(_, bytes)| {
                    gtk::gdk_pixbuf::Pixbuf::from_read(std::io::Cursor::new(*bytes)).ok()
                });
            let width = f64::from(layout_width);
            let box_width = if layout_width <= 600 {
                23.0
            } else {
                (width * 0.0415).clamp(25.0, 49.0)
            };
            let box_height = if layout_width <= 530 {
                23.0
            } else {
                (width * 0.043).clamp(34.0, 52.0)
            };
            let (source_width, source_height) = pixel_sprite.as_ref().map_or_else(
                || (sprite.intrinsic_width(), sprite.intrinsic_height()),
                |pixels| (pixels.width(), pixels.height()),
            );
            let scale =
                (box_width / f64::from(source_width)).min(box_height / f64::from(source_height));
            let pixel_width = (f64::from(source_width) * scale).round() as i32;
            let pixel_height = (f64::from(source_height) * scale).round() as i32;
            if let Some(pixels) = pixel_sprite
                && (sprite.intrinsic_width(), sprite.intrinsic_height())
                    != (pixel_width, pixel_height)
                && let Some(scaled) = pixels.scale_simple(
                    pixel_width,
                    pixel_height,
                    gtk::gdk_pixbuf::InterpType::Nearest,
                )
            {
                image.set_paintable(Some(&gtk::gdk::Texture::for_pixbuf(&scaled)));
            }
            image.set_pixel_size(pixel_width.max(pixel_height));
        } else if image.has_css_class("resumo-hunt-pokemon") {
            image.set_pixel_size(if compact {
                31
            } else if wide {
                60
            } else {
                47
            });
        }
    }
    let mut child = widget.first_child();
    while let Some(widget) = child {
        child = widget.next_sibling();
        apply_layout_scale(&widget, layout_width, compact, wide);
    }
}

fn row(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, spacing)
}

fn column(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label.set_xalign(0.0);
    label
}

fn clipped(label: &gtk::Label) {
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
}

fn heading(text: &str) -> gtk::Box {
    let wrapper = row(8);
    let marker = row(0);
    marker.add_css_class("resumo-marker");
    marker.set_valign(gtk::Align::Fill);
    wrapper.append(&marker);
    let text = label(text, "resumo-heading");
    text.update_property(&[gtk::accessible::Property::RoleDescription("Título")]);
    wrapper.append(&text);
    wrapper
}

fn flow(max: u32, spacing: u32) -> gtk::FlowBox {
    let flow = gtk::FlowBox::new();
    flow.set_selection_mode(gtk::SelectionMode::None);
    flow.set_min_children_per_line(1);
    flow.set_max_children_per_line(max);
    flow.set_row_spacing(spacing);
    flow.set_column_spacing(spacing);
    flow.set_homogeneous(true);
    flow.set_can_focus(false);
    flow
}

fn scroller(child: &impl IsA<gtk::Widget>, rows: i32) -> gtk::ScrolledWindow {
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::External);
    scroll.set_propagate_natural_height(false);
    scroll.set_size_request(-1, ROW_HEIGHT * rows);
    scroll.set_child(Some(child));
    scroll
}

fn date(timestamp: u64, format: &str) -> String {
    i64::try_from(timestamp)
        .ok()
        .and_then(|seconds| gtk::glib::DateTime::from_unix_local(seconds).ok())
        .and_then(|date| date.format(format).ok())
        .map(|date| date.to_string())
        .unwrap_or_else(|| "—".into())
}

fn money(amount: i128) -> String {
    let mut digits = amount.unsigned_abs().to_string();
    for pos in (1..digits.len()).rev().skip(2).step_by(3) {
        digits.insert(pos, '.');
    }
    format!("{}₽{digits}", if amount < 0 { "−" } else { "" })
}

fn species_sprite(name: &str) -> Option<String> {
    let shiny = name.ends_with('★');
    let name = name.trim_end_matches('★').trim().to_lowercase();
    SPECIES.lines().find_map(|line| {
        let (dex, species) = line.split_once('\t')?;
        species.to_lowercase().eq(&name).then(|| {
            format!(
                "/v/85eb17e428/assets/mon/front/{dex}{}.png",
                if shiny { "s" } else { "" }
            )
        })
    })
}

fn trim_sprite(texture: gtk::gdk::Texture) -> gtk::gdk::Texture {
    let Some(pixels) = gtk::gdk::pixbuf_get_from_texture(&texture) else {
        return texture;
    };
    if !pixels.has_alpha() {
        return texture;
    }
    let bytes = pixels.read_pixel_bytes();
    let stride = pixels.rowstride() as usize;
    let channels = pixels.n_channels() as usize;
    let (width, height) = (pixels.width(), pixels.height());
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for y in 0..height {
        for x in 0..width {
            if bytes[y as usize * stride + x as usize * channels + channels - 1] != 0 {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x + 1);
                bottom = bottom.max(y + 1);
            }
        }
    }
    if right > left && bottom > top {
        gtk::gdk::Texture::for_pixbuf(&pixels.new_subpixbuf(left, top, right - left, bottom - top))
    } else {
        texture
    }
}

enum SpriteLoad {
    Loading(Vec<gtk::glib::WeakRef<gtk::Image>>),
    Ready(gtk::gdk::Texture),
    Missing,
}

thread_local! {
    static SPRITES: RefCell<HashMap<String, SpriteLoad>> = RefCell::new(HashMap::new());
}

fn set_sprite(image: &gtk::Image, path: Option<String>) {
    image.clear();
    let Some(path) = path.filter(|path| chrome_dashboard::sprite_path(path)) else {
        return;
    };
    let wait = SPRITES.with_borrow_mut(|cache| match cache.get_mut(&path) {
        Some(SpriteLoad::Ready(texture)) => {
            image.set_paintable(Some(texture));
            false
        }
        Some(SpriteLoad::Loading(widgets)) => {
            image.add_css_class("hub-avatar");
            widgets.push(image.downgrade());
            false
        }
        Some(SpriteLoad::Missing) => false,
        None => {
            image.add_css_class("hub-avatar");
            cache.insert(path.clone(), SpriteLoad::Loading(vec![image.downgrade()]));
            true
        }
    });
    if !wait {
        return;
    }
    gtk::glib::MainContext::default().spawn_local(async move {
        let url = format!("https://pokeafk.io{path}");
        let payload = gtk::gio::spawn_blocking(move || {
            Command::new("curl")
                .args([
                    "--disable",
                    "--fail",
                    "--silent",
                    "--max-time",
                    "7",
                    "--max-filesize",
                    "65536",
                    "--",
                    &url,
                ])
                .output()
                .ok()
                .filter(|output| {
                    output.status.success() && output.stdout.starts_with(b"\x89PNG\r\n\x1a\n")
                })
                .map(|output| output.stdout)
        })
        .await
        .ok()
        .flatten();
        let texture = payload.and_then(|data| {
            gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from_owned(data))
                .ok()
                .map(trim_sprite)
        });
        SPRITES.with_borrow_mut(|cache| {
            let next = texture.as_ref().map_or(SpriteLoad::Missing, |texture| {
                SpriteLoad::Ready(texture.clone())
            });
            if let Some(SpriteLoad::Loading(widgets)) = cache.insert(path, next) {
                for widget in widgets.into_iter().filter_map(|w| w.upgrade()) {
                    widget.remove_css_class("hub-avatar");
                    widget.add_css_class("hub-avatar-ready");
                    widget.set_paintable(texture.as_ref());
                }
            }
        });
    });
}

fn info_icon() -> gtk::Image {
    let icon = gtk::Image::from_icon_name("help-about-symbolic");
    icon.set_pixel_size(16);
    icon
}

fn info_tip(title: &str, content: &impl IsA<gtk::Widget>) -> gtk::MenuButton {
    let popover = gtk::Popover::new();
    popover.set_position(gtk::PositionType::Bottom);
    popover.set_child(Some(content));
    let tip = gtk::MenuButton::new();
    tip.add_css_class("resumo-tip");
    tip.set_valign(gtk::Align::Center);
    tip.set_child(Some(&info_icon()));
    tip.set_has_frame(false);
    tip.set_popover(Some(&popover));
    tip.update_property(&[gtk::accessible::Property::Label(title)]);
    let hover = gtk::EventControllerMotion::new();
    let weak = tip.downgrade();
    hover.connect_enter(move |_, _, _| {
        if let Some(tip) = weak.upgrade() {
            tip.popup();
        }
    });
    tip.add_controller(hover);
    tip
}

fn timer_cell(name: &str, help: &str, tips: &gtk::Fixed) -> (gtk::Box, gtk::Label) {
    let cell = column(2);
    cell.add_css_class("resumo-timer");
    let line = row(4);
    let title = label(name, "resumo-micro");
    title.set_hexpand(true);
    line.append(&title);
    let copy = label(help, "resumo-timer-help-copy");
    copy.set_wrap(true);
    copy.set_wrap_mode(gtk::pango::WrapMode::Word);
    copy.set_size_request(210, -1);
    copy.set_margin_start(9);
    copy.set_margin_end(9);
    copy.set_margin_top(8);
    copy.set_margin_bottom(15);
    copy.set_can_target(false);

    let tip = gtk::Button::new();
    tip.add_css_class("resumo-tip");
    tip.set_valign(gtk::Align::Center);
    let icon = info_icon();
    icon.set_halign(gtk::Align::End);
    tip.set_child(Some(&icon));
    tip.update_property(&[
        gtk::accessible::Property::Label(name),
        gtk::accessible::Property::Description(help),
    ]);

    let popup = gtk::Overlay::new();
    popup.add_css_class("resumo-timer-help");
    popup.set_can_target(false);
    let canvas = gtk::DrawingArea::new();
    canvas.set_can_target(false);
    popup.set_child(Some(&canvas));
    popup.add_overlay(&copy);
    popup.set_measure_overlay(&copy, true);
    popup.set_visible(false);
    tips.put(&popup, 0.0, 0.0);
    let arrow = Rc::new(Cell::new(0.0_f64));
    canvas.set_draw_func({
        let arrow = arrow.clone();
        move |_, cr, width, height| {
            let right = f64::from(width) - 0.5;
            let base = f64::from(height) - 7.5;
            let x = arrow.get();
            cr.move_to(0.5, 0.5);
            cr.line_to(right, 0.5);
            cr.line_to(right, base);
            cr.line_to(x + 6.0, base);
            cr.line_to(x, base + 7.0);
            cr.line_to(x - 6.0, base);
            cr.line_to(0.5, base);
            cr.close_path();
            cr.set_source_rgb(0.071, 0.082, 0.094);
            let _ = cr.fill_preserve();
            cr.set_source_rgb(0.494, 0.584, 0.439);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        }
    });
    // In-page placement keeps the timer tip above the trigger even on a layer-shell surface.
    let show = Rc::new({
        let tips = tips.downgrade();
        let popup = popup.downgrade();
        let icon = icon.downgrade();
        let copy = copy.downgrade();
        move || {
            let (Some(tips), Some(popup), Some(icon), Some(copy)) = (
                tips.upgrade(),
                popup.upgrade(),
                icon.upgrade(),
                copy.upgrade(),
            ) else {
                return;
            };
            let Some(anchor) = icon.compute_bounds(&tips) else {
                return;
            };
            let mut child = tips.first_child();
            while let Some(other) = child {
                child = other.next_sibling();
                if other != popup {
                    other.set_visible(false);
                }
            }
            popup.set_visible(true);
            let width = copy.width_request() + copy.margin_start() + copy.margin_end();
            let text = copy.create_pango_layout(Some(&copy.text()));
            text.set_wrap(gtk::pango::WrapMode::Word);
            text.set_width(copy.width_request() * gtk::pango::SCALE);
            let height = text.pixel_size().1 + copy.margin_top() + copy.margin_bottom();
            let center = f64::from(anchor.x() + anchor.width() / 2.0);
            let x = (center - f64::from(width) / 2.0)
                .clamp(0.0, f64::from((tips.width() - width).max(0)));
            let y = f64::from(anchor.y()) - f64::from(height) - 4.0;
            if y < 0.0 {
                popup.set_visible(false);
                return;
            }
            arrow.set((center - x).clamp(8.0, f64::from(width) - 8.0));
            tips.move_(&popup, x, y);
            popup.queue_draw();
        }
    });
    tip.connect_clicked({
        let show = show.clone();
        move |_| show()
    });
    let hover = gtk::EventControllerMotion::new();
    hover.connect_enter(move |_, _, _| show());
    hover.connect_leave({
        let popup = popup.clone();
        move |_| popup.set_visible(false)
    });
    tip.add_controller(hover);
    let focus = gtk::EventControllerFocus::new();
    focus.connect_leave({
        let popup = popup.clone();
        move |_| popup.set_visible(false)
    });
    tip.add_controller(focus);
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape && popup.is_visible() {
            popup.set_visible(false);
            gtk::glib::Propagation::Stop
        } else {
            gtk::glib::Propagation::Proceed
        }
    });
    tip.add_controller(keys);
    line.append(&tip);
    cell.append(&line);
    let value = label("—", "resumo-subheading");
    cell.append(&value);
    (cell, value)
}

fn render_timer(label: &gtk::Label, enabled: bool, paused: bool, next: Option<u64>, now: u64) {
    let (text, class) = if !enabled {
        ("Desligada".into(), "resumo-timer-off")
    } else if paused {
        ("Pausada".into(), "resumo-paused")
    } else if let Some(next) = next {
        let remaining = next.saturating_sub(now);
        let text = if remaining < 3600 {
            format!("{} min", remaining.div_ceil(60))
        } else {
            countdown(next, now)
        };
        (text, "resumo-timer-running")
    } else {
        ("—".into(), "resumo-minor")
    };
    label.set_text(&text);
    label.set_css_classes(&["resumo-timer-value", class]);
}

struct AccountCard {
    button: gtk::Button,
    name: gtk::Label,
    hunt_label: gtk::Label,
    hunt: gtk::Label,
    hunt_level: gtk::Label,
    sprite_holder: gtk::Box,
    sprite_path: RefCell<Option<String>>,
    purchase: gtk::Label,
    sale: gtk::Label,
    timers: Cell<(bool, bool, bool, Option<u64>, Option<u64>)>,
    canvas: gtk::DrawingArea,
}

fn account_corner_cut(width: i32) -> i32 {
    if width > 295 { 12 } else { 10 }
}

impl AccountCard {
    fn new(slot: u8, tips: &gtk::Fixed) -> Self {
        let content = column(0);
        content.add_css_class("resumo-account-content");
        let head = row(5);
        head.add_css_class("resumo-account-head");
        let sprite_holder = row(0);
        sprite_holder.add_css_class("resumo-hunt-sprite");
        sprite_holder.set_valign(gtk::Align::Start);
        head.append(&sprite_holder);
        let target = column(1);
        target.set_hexpand(true);
        target.set_valign(gtk::Align::Start);
        let hunt_label = label("HUNT", "resumo-hunt-label");
        target.append(&hunt_label);
        let hunt = label("—", "resumo-hunt-name");
        clipped(&hunt);
        target.append(&hunt);
        let hunt_level = label("", "resumo-hunt-label");
        target.append(&hunt_level);
        head.append(&target);

        let identity = column(1);
        identity.set_valign(gtk::Align::Start);
        identity.set_margin_end(account_corner_cut(0));
        let account_tag = label("CONTA", "resumo-account-tag");
        account_tag.set_xalign(1.0);
        identity.append(&account_tag);
        let name = label("", "resumo-account-name");
        name.set_xalign(1.0);
        name.set_max_width_chars(14);
        clipped(&name);
        identity.append(&name);
        head.append(&identity);
        content.append(&head);

        let delays = row(1);
        delays.add_css_class("resumo-delays");
        delays.set_homogeneous(true);
        let (purchase_box, purchase) = timer_cell(
            "COMPRA",
            "Tempo até a próxima verificação automática de reposição.",
            tips,
        );
        let (sale_box, sale) = timer_cell(
            "VENDA",
            "Tempo até a próxima execução da venda automática.",
            tips,
        );
        delays.append(&purchase_box);
        delays.append(&sale_box);
        content.append(&delays);

        let button = gtk::Button::new();
        button.add_css_class("resumo-account");
        button.set_cursor_from_name(Some("pointer"));
        button.update_property(&[gtk::accessible::Property::Label(&format!(
            "Selecionar conta {slot}"
        ))]);
        let canvas = gtk::DrawingArea::new();
        let cut = gtk::Overlay::new();
        cut.set_child(Some(&canvas));
        cut.add_overlay(&content);
        cut.set_measure_overlay(&content, true);
        button.set_child(Some(&cut));
        let weak_identity = identity.downgrade();
        canvas.connect_resize(move |_, width, _| {
            if let Some(identity) = weak_identity.upgrade() {
                identity.set_margin_end(account_corner_cut(width));
            }
        });
        let weak = button.downgrade();
        canvas.set_draw_func(move |_, cr, width, height| {
            let Some(button) = weak.upgrade() else { return };
            let selected = button.has_css_class("selected");
            let hovered = button.state_flags().contains(gtk::StateFlags::PRELIGHT);
            let (w, h) = (f64::from(width) - 0.5, f64::from(height) - 0.5);
            let cut = f64::from(account_corner_cut(width));
            cr.move_to(0.5, 0.5);
            cr.line_to(w - cut, 0.5);
            cr.line_to(w, cut + 0.5);
            cr.line_to(w, h);
            cr.line_to(0.5, h);
            cr.close_path();
            if selected {
                cr.set_source_rgb(0.18, 0.22, 0.15);
            } else if hovered {
                cr.set_source_rgb(0.16, 0.19, 0.13);
            } else {
                cr.set_source_rgb(0.114, 0.122, 0.141);
            }
            let _ = cr.fill_preserve();
            if selected {
                cr.set_source_rgb(0.788, 1.0, 0.278);
            } else {
                cr.set_source_rgb(0.345, 0.388, 0.357);
            }
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        });
        let weak = canvas.downgrade();
        button.connect_state_flags_changed(move |_, _| {
            if let Some(canvas) = weak.upgrade() {
                canvas.queue_draw();
            }
        });
        Self {
            button,
            name,
            hunt_label,
            hunt,
            hunt_level,
            sprite_holder,
            sprite_path: RefCell::new(None),
            purchase,
            sale,
            timers: Cell::new((false, false, false, None, None)),
            canvas,
        }
    }

    fn update(
        &self,
        slot: u8,
        control: Control,
        status: &Status,
        timer_status: &Status,
        target: Option<HuntTarget>,
        parked_offline: bool,
        selected: bool,
    ) {
        let fallback = format!("Conta {slot}");
        self.name.set_text(
            status
                .character
                .as_deref()
                .or(status.email.as_deref())
                .unwrap_or(&fallback),
        );
        self.hunt
            .set_text(target.as_ref().map_or("—", |target| target.name.as_str()));
        self.hunt_label.set_text(if parked_offline && target.is_some() {
            "ÚLTIMA HUNT"
        } else {
            "HUNT"
        });
        self.hunt_level.set_text(
            &target
                .as_ref()
                .and_then(|target| target.level)
                .map_or_else(|| "—".into(), |level| format!("Nível {level}")),
        );
        let sprite =
            target.and_then(|target| target.sprite.or_else(|| species_sprite(&target.name)));
        if *self.sprite_path.borrow() != sprite {
            clear_box(&self.sprite_holder);
            let image = gtk::Image::new();
            image.add_css_class("resumo-hunt-pokemon");
            self.sprite_holder.append(&image);
            set_sprite(&image, sprite.clone());
            self.sprite_path.replace(sprite);
        }
        self.timers.set((
            control.enabled,
            control.runs_sales(),
            timer_status.paused,
            timer_status.purchase_next,
            timer_status.sale_next,
        ));
        if selected != self.button.has_css_class("selected") {
            if selected {
                self.button.add_css_class("selected");
            } else {
                self.button.remove_css_class("selected");
            }
            self.button
                .update_state(&[gtk::accessible::State::Selected(Some(selected))]);
            self.canvas.queue_draw();
        }
    }

    fn tick(&self, now: u64) {
        let (buy, sell, paused, buy_next, sell_next) = self.timers.get();
        render_timer(&self.purchase, buy, paused, buy_next, now);
        render_timer(&self.sale, sell, paused, sell_next, now);
    }
}

// Paletas da gaveta Proteção e das classes de IV do jogo.
const PROTECTION_FILLS: [&[(f64, u32)]; 6] = [
    &[
        (0.12, 0xffe887),
        (0.39, 0xffbc55),
        (0.76, 0xffa6ae),
        (1.0, 0xf494df),
    ],
    &[
        (0.0, 0xfff8d6),
        (0.40, 0xffe07a),
        (0.70, 0xffc53a),
        (1.0, 0xffe9a0),
    ],
    &[(0.0, 0xc8a3ff), (0.54, 0xae81e8), (1.0, 0x9d72d2)],
    &[(0.0, 0xeef5ff), (1.0, 0xd3e4fc)],
    &[(0.0, 0xecfaf0), (1.0, 0xccefd9)],
    &[(0.0, 0xf2f4f7), (1.0, 0xeceef2)],
];

fn badge_rgb(color: u32) -> (f64, f64, f64) {
    let channel = |shift: u32| f64::from((color >> shift) & 255_u32) / 255.0;
    (channel(16), channel(8), channel(0))
}

fn protection_badge(tier: u8, wide: bool, filter: Option<&gtk::ToggleButton>) -> gtk::Overlay {
    let name = ["Shiny", "T1", "T2", "T3", "T4", "T5"][usize::from(tier)];
    let (width, height) = if filter.is_some() {
        (47, 24)
    } else if wide {
        (57, 22)
    } else {
        (31, 16)
    };
    let canvas = gtk::DrawingArea::new();
    canvas.set_content_width(width);
    canvas.set_content_height(height);
    let badge = gtk::Overlay::new();
    badge.add_css_class("resumo-protection-badge");
    badge.add_css_class(if tier == 0 {
        "resumo-protection-shiny"
    } else {
        "resumo-protection-tier"
    });
    badge.add_css_class(&format!("resumo-tag-{}", name.to_ascii_lowercase()));
    badge.set_halign(gtk::Align::Start);
    badge.set_valign(gtk::Align::Center);
    badge.set_child(Some(&canvas));

    let text = row(2);
    text.set_halign(gtk::Align::Center);
    text.set_valign(gtk::Align::Center);
    if tier == 0 {
        let sparkle = gtk::DrawingArea::new();
        sparkle.set_content_width(11);
        sparkle.set_content_height(12);
        sparkle.set_valign(gtk::Align::Center);
        sparkle.set_draw_func(|_, cr, _, _| {
            for (x, y, radius, color) in [
                (5.0, 6.0, 4.1, 0xffc126),
                (8.8, 2.3, 1.5, 0xfff2a0),
                (9.0, 9.8, 1.4, 0xffd84a),
            ] {
                let (r, g, b) = badge_rgb(color);
                cr.move_to(x, y - radius);
                cr.line_to(x + radius * 0.30, y - radius * 0.30);
                cr.line_to(x + radius * 0.73, y);
                cr.line_to(x + radius * 0.30, y + radius * 0.30);
                cr.line_to(x, y + radius);
                cr.line_to(x - radius * 0.30, y + radius * 0.30);
                cr.line_to(x - radius * 0.73, y);
                cr.line_to(x - radius * 0.30, y - radius * 0.30);
                cr.close_path();
                cr.set_source_rgb(r, g, b);
                let _ = cr.fill_preserve();
                cr.set_source_rgb(0.30, 0.17, 0.05);
                cr.set_line_width(0.65);
                let _ = cr.stroke();
            }
        });
        text.append(&sparkle);
    }
    text.append(&label(name, "resumo-protection-text"));
    badge.add_overlay(&text);
    badge.set_measure_overlay(&text, true);

    if let Some(filter) = filter {
        let canvas = canvas.downgrade();
        filter.connect_toggled(move |_| {
            if let Some(canvas) = canvas.upgrade() {
                canvas.queue_draw();
            }
        });
    }
    let filter = filter.map(gtk::ToggleButton::downgrade);
    let is_colored = move || {
        filter
            .as_ref()
            .is_none_or(|filter| filter.upgrade().is_some_and(|toggle| toggle.is_active()))
    };
    let shine = Rc::new(Cell::new(0.0));
    let draw_shine = shine.clone();
    let colored = is_colored.clone();
    canvas.set_draw_func(move |_, cr, width, height| {
        let (w, h) = (f64::from(width), f64::from(height));
        cr.move_to(0.5, 0.5);
        cr.line_to(w - 5.5, 0.5);
        cr.line_to(w - 0.5, 5.5);
        cr.line_to(w - 0.5, h - 0.5);
        cr.line_to(0.5, h - 0.5);
        cr.close_path();

        let colored = colored();
        let fill = gtk::cairo::LinearGradient::new(0.0, 0.0, w * 0.85, h * 0.65);
        let palette = if colored {
            PROTECTION_FILLS[usize::from(tier)]
        } else {
            &[(0.0, 0xdedede), (1.0, 0xb6b6b6)]
        };
        for &(offset, color) in palette {
            let (r, g, b) = badge_rgb(color);
            fill.add_color_stop_rgb(offset, r, g, b);
        }
        let _ = cr.save();
        cr.clip_preserve();
        let _ = cr.set_source(&fill);
        let _ = cr.paint();
        if tier == 0 {
            let flare =
                gtk::cairo::RadialGradient::new(w * 0.18, 0.0, 0.0, w * 0.18, 0.0, w * 0.58);
            flare.add_color_stop_rgba(0.0, 1.0, 0.98, 0.76, 0.95);
            flare.add_color_stop_rgba(1.0, 1.0, 0.98, 0.76, 0.0);
            let _ = cr.set_source(&flare);
            let _ = cr.paint();
        }
        let phase = draw_shine.get();
        if colored && phase > 0.0 && phase < 1.0 {
            let x = w * (-0.45 + 1.90 * phase);
            let light = gtk::cairo::LinearGradient::new(x - w * 0.16, 0.0, x + w * 0.16, h * 0.30);
            light.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.0);
            let alpha = match tier {
                0 => 0.88,
                2 => 0.16,
                _ => 0.45,
            };
            light.add_color_stop_rgba(0.5, 1.0, 1.0, 1.0, alpha);
            light.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);
            let _ = cr.set_source(&light);
            let _ = cr.paint();
        }
        let _ = cr.restore();
        cr.set_source_rgb(0.039, 0.039, 0.039);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
    });

    let started = Cell::new(None);
    canvas.add_tick_callback(move |canvas, clock| {
        let progress = if is_colored() && canvas.settings().is_gtk_enable_animations() {
            let now = clock.frame_time();
            let start = started.get().unwrap_or_else(|| {
                started.set(Some(now));
                now
            });
            let duration = if tier == 0 { 3_000_000 } else { 4_000_000 };
            let phase = (now - start).rem_euclid(duration) as f64 / duration as f64;
            let progress = ((phase - 0.15) / 0.4).clamp(0.0, 1.0);
            if progress == 1.0 {
                0.0
            } else {
                progress * progress * (3.0 - 2.0 * progress)
            }
        } else {
            started.set(None);
            0.0
        };
        if (shine.replace(progress) - progress).abs() > f64::EPSILON {
            canvas.queue_draw();
        }
        gtk::glib::ControlFlow::Continue
    });
    badge
}

#[derive(PartialEq, Eq)]
struct SpeciesSales {
    name: String,
    sprite: Option<String>,
    orders: Vec<OrderEntry>,
}

fn tier_selected(tier: u8, tiers: u8) -> bool {
    tiers == 0 || tiers & (1 << (tier - 1)) != 0
}

#[derive(Default)]
struct SaleSelection {
    tiers: u8,
    selected: Option<String>,
    first: usize,
    visible: Vec<usize>,
}

struct SoldPanel {
    root: gtk::Box,
    title: gtk::Box,
    filters: gtk::Box,
    strip: gtk::Box,
    cards: gtk::Box,
    previous: gtk::Button,
    next: gtk::Button,
    records: gtk::ListView,
    record_model: gtk::gio::ListStore,
    scroll: gtk::ScrolledWindow,
    empty: gtk::Label,
    record_header: gtk::Box,
    header_cells: [gtk::Box; 6],
    groups: RefCell<Vec<SpeciesSales>>,
    tier_counts: RefCell<Vec<OrderEntry>>,
    selection: RefCell<SaleSelection>,
    capacity: Cell<usize>,
}

struct SoldRecord {
    cells: [String; 6],
    hint: String,
}

impl SoldPanel {
    fn new() -> Rc<Self> {
        let root = column(6);
        root.set_hexpand(true);
        let title = column(8);
        let section = heading("Pokémons Vendidos");
        section.set_hexpand(true);
        title.append(&section);
        let filters = row(3);
        filters.add_css_class("resumo-filters");
        filters.set_halign(gtk::Align::End);
        filters.set_valign(gtk::Align::End);
        title.append(&filters);
        root.append(&title);

        let panel = column(4);
        panel.add_css_class("resumo-sales");
        panel.set_vexpand(true);
        let strip = row(4);
        let previous = gtk::Button::with_label("‹");
        let next = gtk::Button::with_label("›");
        for (button, hint) in [(&previous, "Espécie anterior"), (&next, "Próxima espécie")] {
            button.add_css_class("resumo-arrow");
            button.set_tooltip_text(Some(hint));
            button.update_property(&[gtk::accessible::Property::Label(hint)]);
        }
        let cards = row(4);
        cards.set_homogeneous(true);
        cards.set_hexpand(true);
        strip.append(&previous);
        strip.append(&cards);
        strip.append(&next);
        panel.append(&strip);

        let widths = std::array::from_fn(|_| gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal));
        let header = row(0);
        header.add_css_class("resumo-record-header");
        let mut index = 0;
        let header_cells = ["Pokémon", "Data", "Hora", "IV", "Natureza", "Preço"].map(|text| {
            let cell = Self::record_cell(&widths, index, &label(text, "resumo-record-title"));
            header.append(&cell);
            index += 1;
            cell
        });
        panel.append(&header);
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let entry = row(0);
            entry.add_css_class("resumo-record");
            for index in 0..6 {
                let class = if index == 3 { "resumo-iv-percent" } else { "resumo-record-value" };
                entry.append(&Self::record_cell(&widths, index, &label("", class)));
            }
            item.set_child(Some(&entry));
        });
        factory.connect_bind(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let data = item.item().and_downcast::<gtk::glib::BoxedAnyObject>().unwrap();
            let record = data.borrow::<SoldRecord>();
            let entry = item.child().unwrap();
            let mut cell = entry.first_child();
            for text in &record.cells {
                let widget = cell.unwrap();
                widget.last_child().and_downcast::<gtk::Label>().unwrap().set_text(text);
                cell = widget.next_sibling();
            }
            entry.set_tooltip_text(Some(&record.hint));
        });
        let record_model = gtk::gio::ListStore::new::<gtk::glib::BoxedAnyObject>();
        let records = gtk::ListView::new(
            Some(gtk::NoSelection::new(Some(record_model.clone()))),
            Some(factory),
        );
        records.add_css_class("resumo-record-list");
        let empty = label(
            "Nenhum registro por espécie ou tier neste recorte.",
            "resumo-minor",
        );
        empty.set_wrap(true);
        let scroll = scroller(&records, 3);
        scroll.set_vexpand(true);
        scroll.add_css_class("resumo-record-scroll");
        scroll.update_property(&[gtk::accessible::Property::Label("Vendas individuais")]);
        let table = gtk::Overlay::new();
        table.set_child(Some(&scroll));
        empty.set_valign(gtk::Align::Start);
        table.add_overlay(&empty);
        panel.append(&table);
        root.append(&panel);

        let sold = Rc::new(Self {
            root,
            title,
            filters: filters.clone(),
            strip,
            cards,
            previous,
            next,
            records,
            record_model,
            scroll,
            empty,
            record_header: header,
            header_cells,
            groups: RefCell::new(Vec::new()),
            tier_counts: RefCell::new(Vec::new()),
            selection: RefCell::new(SaleSelection::default()),
            capacity: Cell::new(3),
        });
        for tier in 1..=5 {
            let toggle = gtk::ToggleButton::new();
            toggle.add_css_class("resumo-tier");
            toggle.set_cursor_from_name(Some("pointer"));
            toggle.set_valign(gtk::Align::Center);
            toggle.set_child(Some(&protection_badge(tier, false, Some(&toggle))));
            toggle.update_property(&[gtk::accessible::Property::Label(&format!(
                "Classe de IV T{tier}"
            ))]);
            let weak = Rc::downgrade(&sold);
            toggle.connect_toggled(move |toggle| {
                if let Some(sold) = weak.upgrade() {
                    let bit = 1 << (tier - 1);
                    let mut selection = sold.selection.borrow_mut();
                    if toggle.is_active() {
                        selection.tiers |= bit;
                    } else {
                        selection.tiers &= !bit;
                    }
                    selection.first = 0;
                    selection.selected = None;
                    drop(selection);
                    sold.apply_filter();
                }
            });
            filters.append(&toggle);
        }
        for (button, is_next) in [(&sold.previous, false), (&sold.next, true)] {
            let weak = Rc::downgrade(&sold);
            button.connect_clicked(move |_| {
                if let Some(sold) = weak.upgrade() {
                    let mut selection = sold.selection.borrow_mut();
                    selection.first = if is_next {
                        selection.first + 1
                    } else {
                        selection.first.saturating_sub(1)
                    };
                    drop(selection);
                    sold.render_cards();
                }
            });
        }
        sold.apply_filter();
        sold
    }

    fn record_cell(
        widths: &[gtk::SizeGroup; 6],
        index: usize,
        child: &impl IsA<gtk::Widget>,
    ) -> gtk::Box {
        let cell = row(0);
        cell.add_css_class("resumo-record-cell");
        if matches!(index, 0 | 4 | 5) {
            cell.set_hexpand(true);
            child.set_hexpand(index != 5);
            if index == 5 {
                child.set_halign(gtk::Align::End);
                child.set_margin_end(8);
                let space = row(0);
                space.set_hexpand(true);
                cell.append(&space);
            }
        }
        cell.set_size_request([57, 34, 34, 46, 45, 53][index], -1);
        if let Some(text) = child.as_ref().downcast_ref::<gtk::Label>() {
            clipped(text);
        }
        cell.append(child);
        widths[index].add_widget(&cell);
        cell
    }

    fn render(self: &Rc<Self>, orders: &[OrderEntry], account_changed: bool) {
        let mut groups: Vec<SpeciesSales> = Vec::new();
        let mut indices = HashMap::new();
        for order in orders.iter().filter(|order| order.sold_tier().is_some()) {
            let sprite = order
                .pokemon
                .as_ref()
                .and_then(|pokemon| pokemon.sprite.clone());
            let dex = sprite
                .as_deref()
                .and_then(|path| path.rsplit('/').next())
                .and_then(|file| file.strip_suffix(".png"));
            let species = dex
                .and_then(|dex| {
                    SPECIES
                        .lines()
                        .filter_map(|line| line.split_once('\t'))
                        .find(|(id, _)| *id == dex)
                        .map(|(_, name)| name)
                })
                .unwrap_or(&order.name);
            let key = species.to_lowercase();
            let index = *indices.entry(key).or_insert_with(|| {
                groups.push(SpeciesSales {
                    name: species.to_owned(),
                    sprite: sprite.clone().or_else(|| species_sprite(species)),
                    orders: Vec::new(),
                });
                groups.len() - 1
            });
            groups[index].orders.push(order.clone());
        }
        if account_changed {
            let mut selection = self.selection.borrow_mut();
            selection.first = 0;
            selection.selected = None;
        }
        let tier_counts = orders.iter().filter(|order| {
            order.kind == "venda_tier" && order.quantity > 0
                && order.pokemon.as_ref().is_some_and(|pokemon| (1..=5).contains(&pokemon.tier))
        }).cloned().collect::<Vec<_>>();
        if !account_changed && *self.groups.borrow() == groups && *self.tier_counts.borrow() == tier_counts {
            return;
        }
        self.groups.replace(groups);
        self.tier_counts.replace(tier_counts);
        self.apply_filter();
    }

    fn accepts(order: &OrderEntry, tiers: u8) -> bool {
        order
            .sold_tier()
            .is_some_and(|tier| tier_selected(tier, tiers))
    }

    fn apply_filter(self: &Rc<Self>) {
        let groups = self.groups.borrow();
        let mut selection = self.selection.borrow_mut();
        selection.visible = groups
            .iter()
            .enumerate()
            .filter(|(_, group)| {
                group
                    .orders
                    .iter()
                    .any(|order| Self::accepts(order, selection.tiers))
            })
            .map(|(index, _)| index)
            .collect();
        if !selection
            .visible
            .iter()
            .any(|&index| Some(&groups[index].name) == selection.selected.as_ref())
        {
            selection.selected = None;
        }
        drop(selection);
        drop(groups);
        self.render_cards();
        self.render_records();
    }

    fn render_cards(self: &Rc<Self>) {
        clear_box(&self.cards);
        let groups = self.groups.borrow();
        let mut selection = self.selection.borrow_mut();
        let capacity = self.capacity.get();
        let len = selection.visible.len();
        selection.first = selection.first.min(len.saturating_sub(capacity));
        let first = selection.first;
        let last = (first + capacity).min(len);
        self.strip.set_visible(len > 0);
        self.previous.set_visible(first > 0);
        self.next.set_visible(last < len);
        for &index in &selection.visible[first..last] {
            let group = &groups[index];
            let card = gtk::ToggleButton::new();
            card.add_css_class("resumo-species");
            card.set_active(selection.selected.as_ref() == Some(&group.name));
            let body = row(4);
            let sprite = gtk::Image::new();
            sprite.set_pixel_size(19);
            sprite.set_size_request(19, -1);
            set_sprite(&sprite, group.sprite.clone());
            body.append(&sprite);
            let name = label(&group.name, "resumo-species-name");
            name.set_hexpand(true);
            clipped(&name);
            body.append(&name);
            let count: u64 = group
                .orders
                .iter()
                .filter(|order| Self::accepts(order, selection.tiers))
                .map(|order| u64::from(order.quantity))
                .sum();
            body.append(&label(&format!("×{count}"), "resumo-minor"));
            card.set_child(Some(&body));
            card.set_tooltip_text(Some(&group.name));
            let weak = Rc::downgrade(self);
            let group_name = group.name.clone();
            card.connect_clicked(move |button| {
                let Some(sold) = weak.upgrade() else { return };
                let selected = sold.selection.borrow().selected.as_ref() != Some(&group_name);
                sold.select_species(selected.then(|| group_name.clone()), selected.then_some(button));
            });
            self.cards.append(&card);
        }
    }

    fn select_species(&self, species: Option<String>, active: Option<&gtk::ToggleButton>) {
        if self.selection.borrow().selected == species {
            return;
        }
        self.selection.borrow_mut().selected = species;
        let mut cursor = self.cards.first_child();
        while let Some(widget) = cursor {
            cursor = widget.next_sibling();
            if let Ok(card) = widget.downcast::<gtk::ToggleButton>() {
                card.set_active(Some(&card) == active);
            }
        }
        self.render_records();
    }

    fn render_records(&self) {
        let groups = self.groups.borrow();
        let tier_counts = self.tier_counts.borrow();
        let selection = self.selection.borrow();
        self.scroll.vadjustment().set_value(0.0);
        let mut rows = groups.iter()
            .filter(|group| selection.selected.as_ref().is_none_or(|name| *name == group.name))
            .flat_map(|group| group.orders.iter().map(move |order| (Some(group.name.as_str()), order)))
            .filter(|(_, order)| Self::accepts(order, selection.tiers))
            .collect::<Vec<_>>();
        if selection.selected.is_none() {
            rows.extend(tier_counts.iter().filter(|order| {
                order.pokemon.as_ref().is_some_and(|pokemon| tier_selected(pokemon.tier, selection.tiers))
            }).map(|order| (None, order)));
        }
        self.record_header.set_visible(!rows.is_empty());
        self.empty.set_visible(rows.is_empty());
        self.records.set_visible(!rows.is_empty());
        rows.sort_by_key(|(_, order)| std::cmp::Reverse(order.ts));
        let records = rows.into_iter().map(|(species, order)| {
            let pokemon = order.pokemon.as_ref();
            let texts = [
                species.unwrap_or("Sem ficha").to_owned(),
                date(order.ts, "%d/%m"),
                date(order.ts, "%H:%M"),
                if let (None, Some(pokemon)) = (species, pokemon) {
                    format!("T{} ×{}", pokemon.tier, order.quantity)
                } else {
                    order.iv.map_or_else(|| "—".into(), |iv| format!("{iv}%"))
                },
                pokemon
                    .and_then(|pokemon| pokemon.nature.clone())
                    .unwrap_or_else(|| "—".into()),
                pokemon
                    .and_then(|pokemon| pokemon.price)
                    .map_or_else(|| "—".into(), |price| money(i128::from(price))),
            ];
            let hint = match (species, pokemon.and_then(|pokemon| pokemon.level)) {
                (Some(name), Some(level)) => format!("{name} · Nível {level}"),
                (Some(name), None) => name.to_owned(),
                (None, _) => "Quantidade confirmada por tier, sem ficha individual".to_owned(),
            };
            gtk::glib::BoxedAnyObject::new(SoldRecord { cells: texts, hint })
        }).collect::<Vec<_>>();
        self.record_model.splice(0, self.record_model.n_items(), &records);
    }
}

struct Collection {
    root: gtk::Box,
    title: gtk::Box,
    reading: gtk::Label,
    shiny: [gtk::Label; 2],
    calculator: gtk::MenuButton,
    stock: [[gtk::Label; 3]; 2],
}

impl Collection {
    fn new() -> Self {
        let root = column(6);
        let title = heading("Caça e Coleção");
        root.append(&title);
        let reading = label("", "resumo-minor");
        reading.set_visible(false);
        root.append(&reading);
        root.set_size_request(255, -1);
        root.set_hexpand(false);
        let cards = column(4);
        cards.add_css_class("resumo-collection-cards");
        cards.set_vexpand(true);
        cards.set_homogeneous(true);
        let help = label(
            "A Calculadora Simples libera o histórico detalhado de cada espécie em Mecânicas → Captura → Gerenciar captura.",
            "resumo-timer-help-copy",
        );
        help.set_wrap(true);
        help.set_max_width_chars(32);
        let calculator = info_tip("Calculadora ausente", &help);
        calculator.add_css_class("resumo-calculator");
        calculator.set_halign(gtk::Align::Start);
        let caption = label("Calculadora ausente", "resumo-calculator-text");
        caption.set_wrap(true);
        caption.set_max_width_chars(11);
        calculator.set_child(Some(&caption));
        calculator.set_visible(false);
        let make_stat = |class, tier, columns: [&str; 2], percent| {
            let card = row(8);
            card.add_css_class("resumo-stat");
            card.add_css_class(class);
            card.set_homogeneous(true);
            let values = std::array::from_fn::<_, 3, _>(|_| label("—", "resumo-stat-value"));
            let left = column(5);
            left.set_valign(gtk::Align::Start);
            left.append(&protection_badge(tier, true, None));
            if percent {
                values[2].set_css_classes(&["resumo-minor"]);
                values[2].set_ellipsize(gtk::pango::EllipsizeMode::End);
                left.append(&values[2]);
            } else {
                left.set_spacing(1);
                left.append(&calculator);
            }
            card.append(&left);
            for (index, name) in columns.into_iter().enumerate() {
                let counter = column(0);
                counter.set_valign(gtk::Align::Start);
                counter.append(&label(name, "resumo-stat-label"));
                counter.append(&values[index]);
                card.append(&counter);
            }
            cards.append(&card);
            values
        };
        let [seen, caught, _] = make_stat("resumo-stat-shiny", 0, ["Vistos", "Capturados"], false);
        let columns = ["No PC", "Vendidos"];
        let t1 = make_stat("resumo-stat-t1", 1, columns, true);
        let t2 = make_stat("resumo-stat-t2", 2, columns, true);
        root.append(&cards);
        Self {
            root,
            title,
            reading,
            shiny: [seen, caught],
            calculator,
            stock: [t1, t2],
        }
    }

    fn render(&self, data: &DashboardData, orders: &[OrderEntry], calculator_missing: bool) {
        self.calculator.set_visible(calculator_missing);
        let has_game_reading = data.species_history.is_some() || data.in_pc.is_some();
        let read_at = [
            data.species_history.is_some().then_some(data.species_history_at).flatten(),
            data.pc_counts.is_some().then_some(data.pc_counts_at).flatten(),
        ]
            .into_iter()
            .flatten()
            .max();
        self.reading.set_visible(data.parked_offline && has_game_reading);
        self.reading.set_text(&read_at.map_or_else(
            || "Última leitura offline".into(),
            |at| format!("Última leitura offline · {}", date(at, "%d/%m às %H:%M")),
        ));
        let counts = data
            .species_history
            .as_ref()
            .map(|history| [Some(history.seen), Some(history.caught)])
            .unwrap_or_default();
        for (label, count) in self.shiny.iter().zip(counts) {
            label.set_text(&count.map_or_else(|| "—".into(), |count| count.to_string()));
        }
        for (index, fields) in self.stock.iter().enumerate() {
            let tier = index as u8 + 1;
            let sold: u64 = orders
                .iter()
                .filter(|order| {
                    order.sold_tier() == Some(tier)
                        || (order.kind == "venda_tier"
                            && order.pokemon.as_ref().is_some_and(|entry| entry.tier == tier))
                })
                .map(|order| u64::from(order.quantity))
                .sum();
            let in_pc = data.in_pc.map(|counts| counts[index]);
            fields[0].set_text(&in_pc.map_or_else(|| "—".into(), |stock| stock.to_string()));
            fields[1].set_text(&sold.to_string());
            let favorites: Vec<_> = orders
                .iter()
                .filter(|order| {
                    order.kind == "favorito"
                        && order.pokemon.as_ref().map_or(1, |entry| entry.tier) == tier
                })
                .collect();
            let favorite_count: u64 = favorites.iter().map(|order| u64::from(order.quantity)).sum();
            let caption = if favorite_count == 1 { "favoritado" } else { "favoritados" };
            let share = in_pc.and_then(|stock| {
                let total = u128::from(stock) + u128::from(sold);
                (total != 0).then(|| (u128::from(sold) * 100 + total / 2) / total)
            });
            let share_label = share.map_or_else(|| "—".into(), |share| format!("{share}%"));
            fields[2].set_text(&format!("{share_label} · {favorite_count} fav."));
            let sold_label = share.map_or_else(
                || "Percentual de vendidos indisponível".into(),
                |share| format!("{share}% vendidos"),
            );
            let caption = format!("{sold_label} · {favorite_count} {caption}");
            fields[2].update_property(&[gtk::accessible::Property::Label(&caption)]);
            let mut details = vec![caption];
            details.extend(favorites.iter().take(10).map(|order| {
                order.iv.map_or_else(
                    || order.name.clone(),
                    |iv| format!("{} · {iv}% IV", order.name),
                )
            }));
            let details = details.join("\n");
            if fields[2].tooltip_text().as_deref() != Some(details.as_str()) {
                fields[2].set_tooltip_text(Some(&details));
            }
        }
    }
}

struct Metrics {
    totals: [gtk::Label; 3],
    hourly: [gtk::Label; 3],
}

impl Metrics {
    fn new() -> (gtk::FlowBox, Self) {
        let strip = flow(3, 7);
        let mut hourly = Vec::new();
        let totals = [
            ("Ganhos", ""),
            ("Despesas", "resumo-expense"),
            ("Receita", "resumo-net"),
        ]
        .map(|(title, style)| {
            let card = column(1);
            card.add_css_class("resumo-metric");
            if !style.is_empty() {
                card.add_css_class(style);
            }
            card.set_size_request(215, -1);
            card.append(&label(&title.to_uppercase(), "resumo-money-label"));
            let bottom = row(6);
            bottom.set_valign(gtk::Align::End);
            let total = label("—", "resumo-money");
            clipped(&total);
            let rate = label("—/h", "resumo-rate");
            rate.set_xalign(1.0);
            rate.set_valign(gtk::Align::Baseline);
            total.set_valign(gtk::Align::Baseline);
            total.set_hexpand(true);
            bottom.append(&total);
            bottom.append(&rate);
            card.append(&bottom);
            strip.append(&card);
            hourly.push(rate);
            total
        });
        let [first, second, third] = hourly.try_into().unwrap();
        (
            strip,
            Self {
                totals,
                hourly: [first, second, third],
            },
        )
    }

    fn render(&self, orders: &[OrderEntry], elapsed: u64, available: bool) {
        let mut totals = [Some(0_i128); 2];
        for order in orders {
            let index = match order.kind.as_str() {
                "venda" if order.iv.is_none() => 0,
                "compra" => 1,
                _ => continue,
            };
            totals[index] = totals[index]
                .zip(order.amount)
                .map(|(total, amount)| total.saturating_add(i128::from(amount)));
        }
        let [gains, expenses] = totals;
        let revenue = gains
            .zip(expenses)
            .map(|(gains, expenses)| gains - expenses);
        for (index, value) in [gains, expenses, revenue].into_iter().enumerate() {
            let value = value.filter(|_| available);
            let (total, rate) = (&self.totals[index], &self.hourly[index]);
            total.set_text(&value.map_or_else(|| "—".into(), money));
            let per_hour = value
                .filter(|_| elapsed > 0)
                .map(|value| value.saturating_mul(3600) / i128::from(elapsed));
            rate.set_text(
                &per_hour.map_or_else(|| "—/h".into(), |rate| format!("{}/h", money(rate))),
            );
            let color = match (index, value) {
                (1, Some(amount)) if amount > 0 => "resumo-red",
                (_, Some(amount)) if amount < 0 => "resumo-red",
                (_, Some(amount)) if amount > 0 => "resumo-green",
                _ => "resumo-minor",
            };
            total.set_css_classes(&["resumo-money", color]);
            rate.set_css_classes(&["resumo-rate", color]);
        }
    }
}

fn ledger_rows(entry: &OrderEntry) -> Vec<(String, Option<u64>)> {
    let loot_lines = entry
        .receipt
        .as_ref()
        .map(|receipt| &receipt.lines)
        .filter(|lines| {
            entry.kind == "venda"
                && entry.name == "Loot"
                && !lines.is_empty()
                && lines.len() <= 512
                && lines.iter().all(|line| {
                    line.quantity > 0
                        && !line.name.trim().is_empty()
                        && line.name.len() <= 96
                        && !line.name.chars().any(char::is_control)
                })
                && lines
                    .iter()
                    .map(|line| u64::from(line.quantity))
                    .sum::<u64>()
                    == u64::from(entry.quantity)
        });
    if let Some(lines) = loot_lines {
        let mut grouped: Vec<(String, u64)> = Vec::new();
        for line in lines {
            if let Some((_, quantity)) = grouped
                .iter_mut()
                .find(|(name, _)| name.as_str() == line.name.as_str())
            {
                *quantity += u64::from(line.quantity);
            } else {
                grouped.push((line.name.clone(), u64::from(line.quantity)));
            }
        }
        let mut rows = grouped
            .into_iter()
            .map(|(name, quantity)| (format!("{name} ×{quantity}"), None))
            .collect::<Vec<_>>();
        rows.push(("Total da venda".into(), entry.amount));
        rows
    } else {
        let item_name = if entry.quantity > 1 {
            format!("{} ×{}", entry.name, entry.quantity)
        } else {
            entry.name.clone()
        };
        vec![(item_name, entry.amount)]
    }
}

struct Ledger {
    root: gtk::Box,
    entries: gtk::Box,
}

impl Ledger {
    fn new(title: &str) -> Self {
        let root = column(4);
        root.set_hexpand(true);
        root.add_css_class("resumo-ledger");
        root.append(&label(title, "resumo-ledger-title"));
        let entries = column(0);
        let scroll = scroller(&entries, 5);
        scroll.set_size_request(-1, 26 * 5);
        root.append(&scroll);
        Self { root, entries }
    }

    fn render(&self, orders: &[OrderEntry], purchase: bool) {
        clear_box(&self.entries);
        let entries = orders.iter().filter(|order| {
            if purchase {
                order.kind == "compra"
            } else {
                order.kind == "venda" && order.iv.is_none()
            }
        });
        for entry in entries {
            let rows = ledger_rows(entry);
            let verified_loot = entry.name == "Loot" && rows.len() > 1;
            for (item_name, amount) in &rows {
                let item = row(6);
                item.add_css_class("resumo-ledger-row");
                item.append(&label(
                    &date(
                        entry.ts,
                        if purchase { "%H:%M" } else { "%d/%m %H:%M" },
                    ),
                    "resumo-ledger-time",
                ));
                let name = label(item_name, "resumo-ledger-name");
                name.set_hexpand(true);
                clipped(&name);
                if let Some(receipt) = &entry.receipt {
                    let mut details = Vec::new();
                    if receipt.partial {
                        details.push("Venda parcial confirmada".to_owned());
                    }
                    if entry.name == "Loot" {
                        if verified_loot {
                            let item_count = rows.len() - 1;
                            details.extend(
                                rows.iter()
                                    .take(10)
                                    .map(|(name, _)| name.as_str().to_owned()),
                            );
                            if item_count > 10 {
                                details.push(format!("Mais {} tipos registrados", item_count - 10));
                            }
                        }
                    } else {
                        if let Some(stock) = receipt.stock_after {
                            details.push(format!("Estoque após a compra  {stock}"));
                        }
                        for line in receipt.lines.iter().take(10) {
                            let mut text = format!("{} ×{}", line.name, line.quantity);
                            if let Some(level) = line.level {
                                text.push_str(&format!(" · Nv. {level}"));
                            }
                            if let Some(price) = line.price {
                                text.push_str(&format!(" · {}", money(i128::from(price))));
                            }
                            details.push(text);
                        }
                        if receipt.lines.len() > 10 {
                            details.push(format!(
                                "Mais {} tipos registrados",
                                receipt.lines.len() - 10
                            ));
                        }
                    }
                    if !details.is_empty() {
                        item.set_tooltip_text(Some(&details.join("\n")));
                    }
                }
                item.append(&name);
                let amount = (*amount).map(|amount| {
                    if amount == 0 {
                        money(0)
                    } else {
                        format!(
                            "{}{}",
                            if purchase { "−" } else { "+" },
                            money(i128::from(amount))
                        )
                    }
                });
                let class = match amount {
                    Some(ref value) if value.starts_with('+') => "resumo-green",
                    Some(ref value) if value.starts_with('−') => "resumo-red",
                    _ => "resumo-minor",
                };
                let total = label(amount.as_deref().unwrap_or("—"), class);
                total.add_css_class("resumo-ledger-amount");
                total.set_margin_end(10);
                item.append(&total);
                self.entries.append(&item);
            }
        }
        if self.entries.first_child().is_none() {
            self.entries
                .append(&label("Nenhum registro no período.", "resumo-minor"));
        }
    }
}

struct BonusStrip {
    values: [gtk::Label; 5],
    origins: gtk::Box,
    topics: [gtk::Label; 5],
    reading: gtk::Label,
    vote: gtk::Button,
}

fn positive_bonus_percent(text: &str) -> Option<&str> {
    text.split_whitespace().find(|word| {
        word.strip_prefix('+')
            .and_then(|amount| amount.strip_suffix('%'))
            .is_some_and(|amount| amount.replace(',', ".").parse::<f64>().is_ok())
    })
}

fn bonus_origin_items(key: &str, source: &str, boosts: &[chrome_dashboard::Boost]) -> Vec<String> {
    let source = source
        .trim()
        .replace("Buff de mundo", "Buff global")
        .replace("Buff do mundo", "Buff global");
    if key == "shiny" && source.starts_with("Buff global ×") {
        let mut event_lines = vec!["Buff global".to_owned()];
        for boost in boosts {
            let description = boost.description.to_lowercase();
            if description.contains("shiny")
                && description.contains("todos os jogadores")
                && let Some(percent) = positive_bonus_percent(&boost.description)
            {
                let name = boost
                    .label
                    .trim()
                    .trim_end_matches('!')
                    .replace(" - ", " · ");
                if !name.is_empty() {
                    event_lines.push(name);
                }
                event_lines.push(format!("{percent} de Shiny"));
            }
        }
        if event_lines.len() > 1 {
            return event_lines;
        }
    }
    source
        .split(" + ")
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(|item| if item == "100%" { "100% Base" } else { item }.to_owned())
        .collect()
}

impl BonusStrip {
    fn new() -> (gtk::Box, Self) {
        let root = row(0);
        root.set_halign(gtk::Align::End);
        root.set_valign(gtk::Align::Center);
        let tracks = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
        let popup = column(8);
        popup.append(&label("Origem dos bônus", "resumo-subheading"));
        let origins = column(8);
        origins.add_css_class("resumo-bonus-topics");
        origins.set_size_request(276, -1);
        let topics = [
            "XP de treinador",
            "XP de Pokémon",
            "Drop",
            "Captura",
            "Shiny",
        ]
        .map(|name| {
            let topic = column(2);
            topic.append(&label(name, "resumo-bonus-topic"));
            let details = label("", "resumo-bonus-origins");
            details.set_wrap(true);
            details.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            details.set_max_width_chars(42);
            topic.append(&details);
            origins.append(&topic);
            details
        });
        let reading = label("", "resumo-bonus-origins");
        reading.set_size_request(276, -1);
        origins.set_visible(false);
        popup.append(&reading);
        popup.append(&origins);
        let vote = gtk::Button::with_label("Abrir votação TopIdle");
        vote.add_css_class("resumo-control");
        vote.set_visible(false);
        popup.append(&vote);
        let info = info_tip("Origem dos bônus", &popup);
        info.add_css_class("resumo-bonus-tip");

        let captions = gtk::SizeGroup::new(gtk::SizeGroupMode::Vertical);
        let values = GAME_BADGES.map(|(name, key)| {
            let badge = column(1);
            badge.add_css_class("resumo-effect");
            if key == "shiny" {
                badge.add_css_class("resumo-effect-last");
            } else {
                badge.set_hexpand(true);
                tracks.add_widget(&badge);
            }
            if key != "xp" {
                badge.add_css_class("resumo-effect-divider");
            }
            let picture = icon(key, -1);
            picture.add_css_class("resumo-bonus-icon");
            picture.set_valign(gtk::Align::Center);
            badge.append(&picture);
            let labels = column(2);
            labels.set_valign(gtk::Align::Center);
            let caption = row(2);
            captions.add_widget(&caption);
            let title = label(&name.to_uppercase(), "resumo-bonus-name");
            clipped(&title);
            caption.append(&title);
            if key == "shiny" {
                caption.set_spacing(6);
                caption.set_halign(gtk::Align::End);
                caption.append(&info);
            }
            labels.append(&caption);
            let numbers = row(2);
            let value = label("—", "resumo-mult");
            let sign = label("×", "resumo-times");
            sign.set_valign(gtk::Align::Baseline);
            value.set_valign(gtk::Align::Baseline);
            numbers.append(&value);
            numbers.append(&sign);
            labels.append(&numbers);
            badge.append(&labels);
            root.append(&badge);
            value
        });
        (
            root,
            Self {
                values,
                origins,
                topics,
                reading,
                vote,
            },
        )
    }

    fn render(&self, data: &DashboardData, now: u64) {
        let effects = current_effects(data, now);
        self.origins.set_visible(effects.is_some());
        self.reading.set_text(&match (data.effects_at, effects.is_some(), data.parked_offline) {
            (Some(at), true, true) => format!("Última leitura offline · {}", date(at, "%d/%m às %H:%M")),
            (Some(at), true, false) => format!("Leitura atual · {}", date(at, "%d/%m às %H:%M")),
            (Some(_), false, _) => "Aguardando nova leitura do jogo.".into(),
            (None, _, _) => "Aguardando leitura do jogo.".into(),
        });
        for (index, ((_, key), value)) in GAME_BADGES.iter().zip(&self.values).enumerate() {
            // The game renders these five effects in GAME_BADGES order.
            let effect = effects.and_then(|items| items.get(index));
            let observed = effect
                .map(|effect| {
                    effect
                        .value
                        .trim()
                        .trim_start_matches('×')
                        .trim_end_matches('×')
                        .trim()
                })
                .filter(|value| !value.is_empty());
            value.set_text(observed.unwrap_or("—"));
            let highlight = observed
                .and_then(|value| value.replace(',', ".").parse::<f64>().ok())
                .is_some_and(|value| value > 1.0);
            value.set_css_classes(&["resumo-mult"]);
            if highlight {
                value.add_css_class("resumo-green");
            }
            let topic = &self.topics[index];
            let source = effect.map_or("", |effect| effect.source.trim());
            if source.is_empty() || source.eq_ignore_ascii_case("Sem bônus") {
                topic.add_css_class("resumo-bonus-empty");
                topic.set_text(if source.is_empty() {
                    "Origem indisponível"
                } else {
                    "Sem bônus"
                });
                continue;
            }
            topic.remove_css_class("resumo-bonus-empty");
            let items = bonus_origin_items(key, source, &data.boosts);
            let escape = gtk::glib::markup_escape_text;
            let lines = items
                .iter()
                .map(|item| {
                    let content = match positive_bonus_percent(item) {
                        Some(percent) => {
                            let index = item.find(percent).unwrap();
                            format!(
                                "{}<span foreground=\"#c9ff47\" weight=\"semibold\">{}</span>",
                                escape(&item[..index]),
                                escape(&item[index..]),
                            )
                        }
                        None => escape(item).to_string(),
                    };
                    format!("<span foreground=\"#aeb8ae\">▪</span>  {content}")
                })
                .collect::<Vec<_>>();
            topic.set_markup(&lines.join("\n"));
        }
        self.vote.set_visible(
            effects.is_some()
                && !data
                    .boosts
                    .iter()
                    .any(|boost| boost.label.to_lowercase().contains("topidle")),
        );
    }
}

struct SummaryState {
    dir: PathBuf,
    current: Rc<Cell<u8>>,
    hours: Cell<u64>,
    loaded_account: Cell<u8>,
    last_refresh: Cell<u64>,
    cards: Vec<AccountCard>,
    bonuses: BonusStrip,
    metrics: Metrics,
    sales: Ledger,
    purchases: Ledger,
    collection: Collection,
    sold: Rc<SoldPanel>,
    last_orders: RefCell<Vec<OrderEntry>>,
    failed_reads: RefCell<[Option<std::io::ErrorKind>; 4]>,
    shown_control_error: Cell<Option<(u8, std::io::ErrorKind)>>,
    error: crate::chrome_pages::ErrorToast,
}

impl SummaryState {
    fn refresh(&self, now: u64, force: bool) {
        let account = self.current.get().clamp(1, 4);
        let account_changed = self.loaded_account.get() != account;
        if force || account_changed || now.saturating_sub(self.last_refresh.get()) >= 3 {
            self.loaded_account.set(account);
            self.last_refresh.set(now);
            let mut control_error = None;
            #[cfg(feature = "lives-media")]
            let mut selected_status = None;
            for (index, card) in self.cards.iter().enumerate() {
                let slot = index as u8 + 1;
                let status = chrome_restock::load_lives_status(&self.dir, slot);
                let control = match chrome_restock::load_control(&self.dir, slot, &status) {
                    Ok(control) => control,
                    Err(error) => {
                        control_error = Some((slot, error));
                        continue;
                    }
                };
                let (control, timer_status) = chrome_restock::load_parked_schedule(
                    &self.dir,
                    slot,
                    &status,
                )
                .unwrap_or((control, status.clone()));
                let parked_character = (!status.connected)
                    .then(|| chrome_restock::parked_summary_character(&self.dir, slot))
                    .flatten();
                let hunt = chrome_dashboard::read_telemetry(&self.dir, slot)
                    .ok()
                    .flatten()
                    .filter(|data| {
                        let identity_matches = data.observation.as_ref().is_some_and(|observation| {
                            if status.connected {
                                status.character.as_ref() == Some(&observation.character)
                                    && status.document_token.as_ref() == Some(&observation.document_token)
                            } else {
                                parked_character.as_deref() == Some(observation.character.as_str())
                            }
                        });
                        identity_matches
                            && data.hunt_target_at.and_then(|time| now.checked_sub(time)).is_some_and(
                                |age| parked_character.is_some() || age < EFFECTS_FRESH_SECONDS,
                            )
                    })
                    .and_then(|data| data.hunt_target);
                let mut display_status = status.clone();
                if let Some(character) = parked_character.as_ref() {
                    display_status.character = Some(character.clone());
                }
                card.update(
                    slot,
                    control,
                    &display_status,
                    &timer_status,
                    hunt,
                    parked_character.is_some(),
                    account == slot,
                );
                #[cfg(feature = "lives-media")]
                if slot == account {
                    selected_status = Some(status);
                }
            }
            let period = self.hours.get() * 3600;
            let result = chrome_dashboard::read_period(
                &self.dir,
                account,
                now.saturating_sub(period),
            );
            let occurrence = crate::chrome_activity::error_episode(
                &mut self.failed_reads.borrow_mut()[usize::from(account - 1)],
                result.as_ref().err().map(std::io::Error::kind),
            );
            let (mut data, available) = match result {
                Ok(data) => {
                    if let Some((slot, error)) = control_error {
                        let current = Some((slot, error.kind()));
                        self.show_error(
                            slot,
                            "resumo.auto.leitura",
                            "Falha ao ler o Auto",
                            &error,
                            self.shown_control_error.replace(current) != current,
                        );
                    } else {
                        self.shown_control_error.set(None);
                    }
                    (data, true)
                }
                Err(error) => {
                    self.shown_control_error.set(None);
                    if occurrence {
                        crate::chrome_telemetry::report_failure(
                            self.dir.parent().unwrap_or(&self.dir),
                            crate::chrome_telemetry::Diagnostic::SummaryReadFailed,
                        );
                    }
                    self.show_error(
                        account,
                        "resumo.leitura",
                        "Falha ao ler o Resumo",
                        &error,
                        occurrence,
                    );
                    (DashboardData::default(), false)
                }
            };
            self.bonuses.render(&data, now);
            let orders = std::mem::take(&mut data.orders);
            self.metrics
                .render(&orders, period.min(data.elapsed), available);
            #[cfg(feature = "lives-media")]
            let calculator_missing = selected_status.as_ref().is_some_and(|status| {
                data.calculator_missing_for(&self.dir, account, status, now)
            });
            // shortcut: keep the notice neutral until document authority is available without media.
            #[cfg(not(feature = "lives-media"))]
            let calculator_missing = false;
            self.collection.render(&data, &orders, calculator_missing);
            if account_changed || orders != *self.last_orders.borrow() {
                self.sales.render(&orders, false);
                self.purchases.render(&orders, true);
                self.sold.render(&orders, account_changed);
                self.last_orders.replace(orders);
            }
        }
        for card in &self.cards {
            card.tick(now);
        }
    }

    fn show_error(
        &self,
        account: u8,
        code: &str,
        message: &str,
        detail: &std::io::Error,
        occurrence: bool,
    ) {
        if occurrence {
            crate::chrome_activity::emit(
                &self.dir,
                Some(account),
                "erro",
                code,
                &format!("{message}. {:?}", detail.kind()),
            );
            self.error.show(message, "");
        }
    }
}

pub(crate) struct TwitchOverview {
    pub(crate) button: gtk::Button,
    pub(crate) playing: gtk::Label,
    pub(crate) total: gtk::Label,
    pub(crate) balance: gtk::Label,
    pub(crate) gain: gtk::Label,
}

impl TwitchOverview {
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    pub(crate) fn new() -> Self {
        Self {
            button: gtk::Button::builder().visible(false).hexpand(true).build(),
            playing: label("", "resumo-twitch-playing"),
            total: label("", "resumo-twitch-total"),
            balance: label("", "resumo-twitch-balance"),
            gain: label("", "resumo-twitch-gain"),
        }
    }

    fn attach(&self, lives: &gtk::Button) -> gtk::Box {
        use gtk::gdk::prelude::GdkCairoContextExt;

        let band = row(0);
        let decoration = |width, height| {
            gtk::DrawingArea::builder()
                .accessible_role(gtk::AccessibleRole::Presentation)
                .can_target(false)
                .content_width(width)
                .content_height(height)
                .build()
        };
        let flag = decoration(0, 46);
        flag.add_css_class("resumo-twitch-flag");
        flag.set_draw_func(|area, cr, width, height| {
            let (w, h) = (f64::from(width), f64::from(height));
            cr.set_source_color(&area.color());
            cr.move_to(0.0, 0.0);
            cr.line_to(w, 0.0);
            cr.line_to(w - 13.0, h);
            cr.line_to(0.0, h);
            cr.close_path();
            let _ = cr.fill();
            cr.set_source_rgb(48.0 / 255.0, 35.0 / 255.0, 65.0 / 255.0);
            let start = (w - 34.0) / 2.0;
            for (i, bar) in [8.0, 16.0, 6.0, 22.0, 12.0, 4.0].into_iter().enumerate() {
                let width = if i == 5 { 2.0 } else { 3.0 };
                cr.rectangle(start + i as f64 * 5.0, (h - bar) / 2.0, width, bar);
            }
            let _ = cr.fill();
        });
        band.append(&flag);

        let lines = row(0);
        let playback = row(0);
        let points = row(0);
        points.set_halign(gtk::Align::End);
        lines.append(&playback);
        lines.append(&points);
        band.append(&lines);
        let brand = row(9);
        brand.set_margin_start(11);
        let svg = include_str!("../runtime/lives/twitch.svg").replace("#9146FF", "#d0b3ff");
        match gtk::gdk_pixbuf::Pixbuf::from_read(std::io::Cursor::new(svg.into_bytes())) {
            Ok(pixels) => {
                let mark = gtk::Image::new();
                mark.set_paintable(Some(&gtk::gdk::Texture::for_pixbuf(&pixels)));
                mark.set_pixel_size(21);
                brand.append(&mark);
            }
            Err(error) => eprintln!("Marca da Twitch no Resumo: {error}"),
        }
        brand.append(&label("Twitch", "resumo-twitch-brand"));
        playback.append(&brand);
        playback.append(&self.playing);
        playback.append(&self.total);
        playback.append(&label("em reprodução", "resumo-twitch-caption"));

        let crosses = decoration(0, 9);
        crosses.set_hexpand(true);
        crosses.set_valign(gtk::Align::Center);
        crosses.set_draw_func(|_, cr, width, _| {
            cr.set_line_width(1.6);
            for (i, x) in (0..width - 8).step_by(18).enumerate() {
                let x = f64::from(x);
                let alpha = 0.72 * [1.0, 0.72, 0.46][i % 3];
                cr.set_source_rgba(120.0 / 255.0, 128.0 / 255.0, 138.0 / 255.0, alpha);
                cr.move_to(x + 1.0, 1.0);
                cr.line_to(x + 8.0, 8.0);
                cr.move_to(x + 8.0, 1.0);
                cr.line_to(x + 1.0, 8.0);
                let _ = cr.stroke();
            }
        });
        playback.append(&crosses);
        clipped(&self.balance);
        clipped(&self.gain);
        points.append(&self.balance);
        points.append(&self.gain);

        let action = row(10);
        action.set_valign(gtk::Align::Center);
        action.add_css_class("resumo-twitch-action");
        action.append(&label("Lives", "resumo-twitch-lives"));
        let arrow = decoration(19, 18);
        arrow.set_valign(gtk::Align::Center);
        arrow.set_draw_func(|area, cr, _, _| {
            cr.set_source_color(&area.color());
            cr.set_line_width(2.0);
            cr.move_to(1.0, 9.0);
            cr.line_to(16.0, 9.0);
            cr.move_to(10.0, 2.0);
            cr.line_to(17.0, 9.0);
            cr.line_to(10.0, 16.0);
            let _ = cr.stroke();
        });
        action.append(&arrow);
        points.append(&action);
        for item in [
            self.playing.upcast_ref::<gtk::Widget>(),
            crosses.upcast_ref(),
            self.balance.upcast_ref(),
            self.gain.upcast_ref(),
            action.upcast_ref(),
        ] {
            item.add_css_class("resumo-twitch-gap");
        }

        self.button.set_child(Some(&band));
        self.button.add_css_class("resumo-twitch");
        self.button.set_margin_top(3);
        self.button.set_cursor_from_name(Some("pointer"));
        self.button
            .bind_property("tooltip-text", lives, "tooltip-text")
            .sync_create()
            .build();
        let lives = lives.downgrade();
        self.button.connect_clicked(move |_| {
            if let Some(button) = lives.upgrade().filter(|b| b.is_sensitive()) {
                button.emit_clicked();
            }
        });
        lines
    }
}

#[cfg(test)]
pub(crate) fn build(
    dir: &Path,
    current: Rc<Cell<u8>>,
    select: Rc<dyn Fn(u8)>,
    show_game: Rc<dyn Fn()>,
    twitch: Option<(&TwitchOverview, &gtk::Button)>,
) -> gtk::Box {
    build_with_picker(dir, current, select, show_game, twitch, None)
}

pub(crate) fn build_with_picker(
    dir: &Path,
    current: Rc<Cell<u8>>,
    select: Rc<dyn Fn(u8)>,
    show_game: Rc<dyn Fn()>,
    twitch: Option<(&TwitchOverview, &gtk::Button)>,
    picker: Option<&gtk::ListBox>,
) -> gtk::Box {
    let root = column(0);
    root.add_css_class("hub-summary");
    root.set_hexpand(true);
    root.set_vexpand(true);
    install_css(&root);
    fonts::install(&root);

    let content = column(18);
    content.set_valign(gtk::Align::Start);
    content.set_margin_top(18);
    content.set_margin_bottom(20);
    content.set_margin_start(10);
    content.set_margin_end(10);
    let page_scroll = gtk::ScrolledWindow::new();
    page_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::External);
    page_scroll.set_vexpand(true);
    page_scroll.set_child(Some(&content));
    page_scroll.add_css_class("resumo-page-scroll");
    let surface = gtk::Overlay::new();
    let viewport = gtk::DrawingArea::new();
    viewport.set_can_target(false);
    viewport.set_hexpand(true);
    viewport.set_vexpand(true);
    // The main child receives the real viewport width before GTK allocates the scroll layer.
    surface.set_child(Some(&viewport));
    surface.add_overlay(&page_scroll);
    let tips = gtk::Fixed::new();
    tips.add_css_class("resumo-timer-tips");
    tips.set_hexpand(true);
    tips.set_vexpand(true);
    tips.set_can_target(false);
    surface.add_overlay(&tips);
    page_scroll.vadjustment().connect_value_changed({
        let tips = tips.downgrade();
        move |_| {
            if let Some(tips) = tips.upgrade() {
                let mut child = tips.first_child();
                while let Some(popup) = child {
                    child = popup.next_sibling();
                    popup.set_visible(false);
                }
            }
        }
    });
    root.append(&surface);

    let top = column(10);
    let title = label("RESUMO", "resumo-title");
    let title_track = gtk::Fixed::new();
    title_track.set_hexpand(true);
    title_track.set_valign(gtk::Align::Center);
    title_track.put(&title, 0.0, 0.0);
    top.append(&title_track);
    let (badges, bonuses) = BonusStrip::new();
    top.append(&badges);
    content.append(&top);

    let automation = column(5);
    automation.append(&heading("Automações"));
    let account_flow = flow(4, 6);
    let mut cards = Vec::new();
    for slot in 1..=4 {
        let card = AccountCard::new(slot, &tips);
        card.button.set_size_request(164, -1);
        account_flow.append(&card.button);
        cards.push(card);
    }
    automation.append(&account_flow);
    content.append(&automation);

    let finances = column(5);
    let finance_heading = column(6);
    let financial_title = heading("Ganhos e Gastos");
    financial_title.set_hexpand(true);
    finance_heading.append(&financial_title);
    let selectors = row(4);
    selectors.set_halign(gtk::Align::End);
    let mut periods: Vec<gtk::ToggleButton> = Vec::new();
    for hours in HOURS {
        let period = gtk::ToggleButton::with_label(&format!("{hours}h"));
        period.add_css_class("resumo-control");
        period.add_css_class("resumo-period");
        period.set_cursor_from_name(Some("pointer"));
        if let Some(first) = periods.first() {
            period.set_group(Some(first));
        }
        period.set_active(hours == 8);
        selectors.append(&period);
        periods.push(period);
    }
    let reset = gtk::MenuButton::new();
    reset.add_css_class("resumo-reset");
    reset.set_child(Some(&gtk::Label::new(Some("Zerar"))));
    reset.update_property(&[gtk::accessible::Property::Label("Zerar")]);
    reset.set_tooltip_text(Some("Zerar o período da conta selecionada"));
    selectors.append(&reset);
    finance_heading.append(&selectors);
    finances.append(&finance_heading);
    let (metrics_view, metrics) = Metrics::new();
    finances.append(&metrics_view);
    content.append(&finances);

    let ledgers = column(8);
    ledgers.set_homogeneous(true);
    let sales = Ledger::new("Vendas");
    let purchases = Ledger::new("Compras");
    ledgers.append(&sales.root);
    ledgers.append(&purchases.root);
    ledgers.set_margin_top(6);
    content.append(&ledgers);
    let collections = column(10);
    collections.set_valign(gtk::Align::Start);
    collections.set_vexpand(false);
    let collection = Collection::new();
    let sold = SoldPanel::new();
    let outside_species = gtk::GestureClick::new();
    outside_species.set_button(1);
    outside_species.set_propagation_phase(gtk::PropagationPhase::Capture);
    let sold_weak = Rc::downgrade(&sold);
    outside_species.connect_pressed(move |gesture, _, x, y| {
        let Some(sold) = sold_weak.upgrade() else { return };
        if let Some(target) = gesture.widget().and_then(|widget| widget.pick(x, y, gtk::PickFlags::DEFAULT))
            && target != sold.strip.clone().upcast::<gtk::Widget>()
            && !target.is_ancestor(&sold.strip)
        {
            sold.select_species(None, None);
        }
    });
    root.add_controller(outside_species);
    let collection_titles = gtk::SizeGroup::new(gtk::SizeGroupMode::None);
    collection_titles.add_widget(&collection.title);
    collection_titles.add_widget(&sold.title);
    collections.append(&collection.root);
    collections.append(&sold.root);
    collections.set_margin_top(6);
    content.append(&collections);
    let twitch_lines = twitch.map(|(overview, lives)| {
        let lines = overview.attach(lives);
        content.append(&overview.button);
        lines
    });

    let error = crate::chrome_pages::ErrorToast::new();
    surface.add_overlay(&error.root);
    let hide_error = error.clone();
    root.connect_unmap(move |_| hide_error.hide());
    let state = Rc::new(SummaryState {
        dir: dir.to_path_buf(),
        current,
        hours: Cell::new(8),
        loaded_account: Cell::new(0),
        last_refresh: Cell::new(0),
        cards,
        bonuses,
        metrics,
        sales,
        purchases,
        collection,
        sold,
        error,
        failed_reads: RefCell::new([None; 4]),
        shown_control_error: Cell::new(None),
        last_orders: RefCell::new(Vec::new()),
    });
    for (index, card) in state.cards.iter().enumerate() {
        let select = select.clone();
        let weak = Rc::downgrade(&state);
        card.button.connect_clicked(move |_| {
            if let Some(state) = weak.upgrade() {
                let slot = index as u8 + 1;
                state.current.set(slot);
                select(slot);
                state.refresh(unix_now(), true);
            }
        });
    }

    for (button, hours) in periods.into_iter().zip(HOURS) {
        let weak = Rc::downgrade(&state);
        button.connect_toggled(move |button| {
            if button.is_active()
                && let Some(state) = weak.upgrade()
            {
                state.hours.set(hours);
                state.refresh(unix_now(), true);
            }
        });
    }
    {
        let popover = gtk::Popover::new();
        popover.set_position(gtk::PositionType::Bottom);
        let content = column(8);
        let title = label("", "resumo-ledger-title");
        content.append(&title);
        let detail = label(
            "O histórico de auditoria e as configurações são preservados.",
            "resumo-bonus-origins",
        );
        detail.set_wrap(true);
        detail.set_max_width_chars(34);
        content.append(&detail);
        let actions = row(6);
        actions.add_css_class("resumo-reset-actions");
        actions.set_halign(gtk::Align::End);
        let cancel = gtk::Button::with_label("Cancelar");
        cancel.add_css_class("resumo-control");
        let confirm = gtk::Button::with_label("Zerar");
        confirm.add_css_class("resumo-control");
        actions.append(&cancel);
        actions.append(&confirm);
        content.append(&actions);
        popover.set_child(Some(&content));
        reset.set_popover(Some(&popover));

        let slot = Rc::new(Cell::new(0));
        let opened_slot = slot.clone();
        let current = state.current.clone();
        let initial_focus = cancel.downgrade();
        popover.connect_map(move |_| {
            let account = current.get().clamp(1, 4);
            opened_slot.set(account);
            title.set_text(&format!("Zerar o período da conta {account}?"));
            if let Some(cancel) = initial_focus.upgrade() {
                cancel.grab_focus();
            }
        });
        let popup = popover.downgrade();
        cancel.connect_clicked(move |_| {
            if let Some(popover) = popup.upgrade() {
                popover.popdown();
            }
        });
        let popup = popover.downgrade();
        let weak = Rc::downgrade(&state);
        confirm.connect_clicked(move |_| {
            let Some(state) = weak.upgrade() else { return };
            let account = slot.replace(0);
            if account == 0 {
                return;
            }
            if let Some(popover) = popup.upgrade() {
                popover.popdown();
            }
            match chrome_dashboard::reset(&state.dir, account) {
                Ok(()) => state.refresh(unix_now(), true),
                Err(error) => {
                    crate::chrome_telemetry::report_failure(
                        state.dir.parent().unwrap_or(&state.dir),
                        crate::chrome_telemetry::Diagnostic::SummaryResetFailed,
                    );
                    state.show_error(account, "resumo.zerar", "Falha ao zerar", &error, true)
                }
            }
        });
    }
    {
        let weak = Rc::downgrade(&state);
        state.bonuses.vote.connect_clicked(move |_| {
            if let Some(state) = weak.upgrade() {
                let account = state.current.get().clamp(1, 4);
                match chrome_restock::open_topidle(&state.dir, account) {
                    Ok(()) => show_game(),
                    Err(error) => state.show_error(
                        account,
                        "resumo.abrir_topidle",
                        "Falha ao abrir votação",
                        &error,
                        true,
                    ),
                }
            }
        });
    }
    state.refresh(unix_now(), true);
    let sold_layout = Rc::downgrade(&state.sold);
    let collection_root = state.collection.root.clone();
    if let Some(picker) = picker {
        let weak = Rc::downgrade(&state);
        let page = root.downgrade();
        picker.connect_row_activated(move |_, _| {
            if page.upgrade().is_some_and(|root| root.is_mapped())
                && let Some(state) = weak.upgrade()
                && state.loaded_account.get() != state.current.get()
            {
                state.refresh(unix_now(), false);
            }
        });
    }
    let weak = Rc::downgrade(&state);
    let weak_root = root.downgrade();
    gtk::glib::timeout_add_local(Duration::from_secs(1), move || {
        let Some(root) = weak_root.upgrade() else {
            return gtk::glib::ControlFlow::Break;
        };
        if root.is_mapped() {
            state.refresh(unix_now(), false);
        }
        gtk::glib::ControlFlow::Continue
    });

    crate::chrome_pages::skeleton::first_layout(&root);
    root.connect_map(move |_| {
        if let Some(state) = weak.upgrade() {
            // Jogo can receive a new sample between two visible refreshes.
            state.refresh(unix_now(), true);
        }
    });
    let page = root.downgrade();
    let last_width = Cell::new(0);
    viewport.connect_resize(move |_, width, _| {
        if width < 1 || last_width.replace(width) == width {
            return;
        }
        let Some(page) = page.upgrade() else { return };
        let compact = width < 620;
        let wide = width >= 1200;
        let inset = crate::chrome_pages::content_inset(width);
        let layout_width = (width - 2 * inset).max(0);
        apply_layout_scale(page.upcast_ref(), layout_width, compact, wide);
        let (ink, _) = title.layout().pixel_extents();
        title_track.move_(&title, -f64::from(ink.x()), 0.0);
        content.set_margin_start(inset);
        content.set_margin_end(inset);
        content.set_margin_top(inset.min(22));
        content.set_margin_bottom(inset.min(22));
        account_flow.set_max_children_per_line(if width < 370 {
            1
        } else if width < 805 {
            2
        } else {
            4
        });
        let orientation = |threshold| {
            if width < threshold {
                gtk::Orientation::Vertical
            } else {
                gtk::Orientation::Horizontal
            }
        };
        let badge_width = (layout_width * 76 / 100).min(1010);
        let header_gap = 22;
        let stacked_header = layout_width <= 680
            || title_track.measure(gtk::Orientation::Horizontal, -1).0 + header_gap + badge_width
                > layout_width;
        top.set_spacing(if stacked_header { 7 } else { header_gap });
        top.set_orientation(if stacked_header {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        });
        badges.set_size_request(
            if stacked_header {
                layout_width
            } else {
                badge_width
            },
            -1,
        );
        let mut sibling = badges.first_child();
        while let Some(child) = sibling {
            sibling = child.next_sibling();
            if let Ok(tile) = child.downcast::<gtk::Box>() {
                let vertical = layout_width <= 530;
                tile.set_orientation(if vertical {
                    gtk::Orientation::Vertical
                } else {
                    gtk::Orientation::Horizontal
                });
                tile.set_spacing(if vertical { 2 } else { 7 });
            }
        }
        finance_heading.set_orientation(orientation(535));
        if let Some(lines) = &twitch_lines {
            // Allow room for the partial-balance suffix, including the page insets.
            lines.set_orientation(if layout_width < 720 {
                gtk::Orientation::Vertical
            } else {
                gtk::Orientation::Horizontal
            });
        }
        ledgers.set_orientation(orientation(580));
        collections.set_orientation(orientation(690));
        collection_titles.set_mode(if width < 690 {
            gtk::SizeGroupMode::None
        } else {
            gtk::SizeGroupMode::Vertical
        });
        let collection_width = if width < 690 {
            0
        } else {
            (layout_width * 31 / 100).max(230)
        };
        collection_root.set_size_request(collection_width, -1);
        if let Some(sold) = sold_layout.upgrade() {
            let width = layout_width - collection_width - if width < 690 { 0 } else { 10 };
            let section = sold.title.first_child().unwrap();
            let horizontal_width =
                |widget: &gtk::Widget| widget.measure(gtk::Orientation::Horizontal, -1).1;
            let title_width = horizontal_width(&section)
                + horizontal_width(sold.filters.upcast_ref())
                + sold.title.spacing();
            let direction = if width < title_width {
                gtk::Orientation::Vertical
            } else {
                gtk::Orientation::Horizontal
            };
            sold.title.set_orientation(direction);
            if let Some(title) = sold
                .title
                .first_child()
                .and_then(|section| section.last_child())
                && let Ok(title) = title.downcast::<gtk::Label>()
            {
                let layout = title.layout();
                let (ink, _) = layout.pixel_extents();
                let margin = if direction == gtk::Orientation::Horizontal {
                    // The enlarged tag artwork's bottom stroke occupies the last three pixels.
                    (layout.pixel_size().1 - ink.y() - ink.height() - 3).max(0)
                } else {
                    0
                };
                sold.filters.set_margin_bottom(margin);
            }
            let usable = (width - 24).max(0);
            for (cell, share) in sold.header_cells.iter().zip([21, 13, 12, 15, 20, 19]) {
                cell.set_size_request(usable * share / 100, -1);
            }
            let capacity = ((width - 54) / 122).clamp(1, 8) as usize;
            if sold.capacity.replace(capacity) != capacity {
                sold.render_cards();
            }
        }
    });
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_effects_expire_without_clearing_the_saved_telemetry() {
        let data = DashboardData {
            effects: GAME_BADGES
                .iter()
                .map(|(label, _)| chrome_dashboard::Effect {
                    label: (*label).into(),
                    value: "×1,2".into(),
                    source: "Bônus ativo".into(),
                })
                .collect(),
            effects_at: Some(1_000),
            ..Default::default()
        };

        assert_eq!(current_effects(&data, 1_089).unwrap().len(), 5);
        assert!(current_effects(&data, 1_090).is_none());
        assert!(current_effects(&data, 999).is_none());
        let parked = DashboardData {
            parked_offline: true,
            ..data
        };
        assert_eq!(current_effects(&parked, 10_000).unwrap().len(), 5);
        assert_eq!(parked.effects.len(), 5);
        assert_eq!(parked.effects_at, Some(1_000));
    }

    #[test]
    fn sale_classes_keep_legacy_t1_and_exclude_shiny() {
        let legacy: OrderEntry = serde_json::from_str(
            r#"{"ts":1,"kind":"venda","name":"Pikachu","quantity":1,"amount":null,"iv":93,"minimum_iv":90}"#
        ).unwrap();
        let mut modern = legacy.clone();
        modern.pokemon = Some(crate::chrome_dashboard::PokemonSale {
            tier: 3,
            shiny: false,
            nature: Some("Calma".into()),
            sprite: None,
            price: Some(1_025),
            level: None,
        });
        assert!(SoldPanel::accepts(&legacy, 0));
        assert!(SoldPanel::accepts(&legacy, 0b00001));
        assert!(!SoldPanel::accepts(&legacy, 0b00100));
        assert!(SoldPanel::accepts(&modern, 0));
        assert!(SoldPanel::accepts(&modern, 0b00101));
        assert!(!SoldPanel::accepts(&modern, 0b00001));
        modern.pokemon.as_mut().unwrap().shiny = true;
        assert!(!SoldPanel::accepts(&modern, 0));
        assert_eq!(money(15_041_025), "₽15.041.025");
    }

    #[test]
    fn ledger_expands_only_complete_loot_and_keeps_the_batch_total_once() {
        let loot = |quantity, amount, lines: Vec<chrome_dashboard::ReceiptLine>| OrderEntry {
            ts: 1,
            kind: "venda".into(),
            name: "Loot".into(),
            quantity,
            amount: Some(amount),
            iv: None,
            minimum_iv: None,
            pokemon: None,
            receipt: Some(chrome_dashboard::ReceiptDetails {
                lines,
                ..Default::default()
            }),
        };
        let line = |name: &str, quantity| chrome_dashboard::ReceiptLine {
            name: name.into(),
            quantity,
            level: None,
            price: None,
        };

        let mut individual = loot(20, 6_000, vec![line("Pedra do trovão", 20)]);
        individual.receipt.as_mut().unwrap().lines[0].price = Some(999);
        assert_eq!(
            ledger_rows(&individual),
            vec![
                ("Pedra do trovão ×20".into(), None),
                ("Total da venda".into(), Some(6_000)),
            ]
        );
        let duplicate = loot(
            20,
            7_000,
            vec![line("Pedra do trovão", 10), line("Pedra do trovão", 10)],
        );
        assert_eq!(
            ledger_rows(&duplicate),
            vec![
                ("Pedra do trovão ×20".into(), None),
                ("Total da venda".into(), Some(7_000)),
            ]
        );
        let mixed = loot(
            20,
            8_800,
            vec![line("Pedra do trovão", 19), line("Pepita", 1)],
        );
        assert_eq!(
            ledger_rows(&mixed),
            vec![
                ("Pedra do trovão ×19".into(), None),
                ("Pepita ×1".into(), None),
                ("Total da venda".into(), Some(8_800)),
            ]
        );
        let incomplete = loot(20, 8_800, vec![line("Pedra do trovão", 19)]);
        assert_eq!(
            ledger_rows(&incomplete),
            vec![("Loot ×20".into(), Some(8_800))]
        );
        let legacy = OrderEntry {
            ts: 1,
            kind: "venda".into(),
            name: "Loot".into(),
            quantity: 165,
            amount: Some(12_345),
            iv: None,
            minimum_iv: None,
            pokemon: None,
            receipt: None,
        };
        assert_eq!(
            ledger_rows(&legacy),
            vec![("Loot ×165".into(), Some(12_345))]
        );
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn sold_panel_large_history_stays_responsive() {
        gtk::init().unwrap();
        let orders: Vec<OrderEntry> = (0..713)
            .map(|index| serde_json::from_value(serde_json::json!({
                "ts": 2000 - index, "kind": "venda", "name": "Voltorb", "quantity": 1,
                "iv": 81, "pokemon": {"tier": index % 5 + 1, "shiny": false,
                    "nature": "Calma", "price": 450 + index, "level": 13}
            })).unwrap())
            .collect();
        let panel = SoldPanel::new();
        super::install_css(&panel.root);
        let paint = || while gtk::glib::MainContext::default().iteration(false) {};
        let window = gtk::Window::builder().default_width(780).default_height(360)
            .child(&panel.root).build();
        window.present();
        paint();
        let started = std::time::Instant::now();
        panel.render(&orders, true);
        paint();
        let opening = started.elapsed();
        let tier = panel.filters.first_child().unwrap().downcast::<gtk::ToggleButton>().unwrap();
        tier.set_active(true);
        paint();
        let started = std::time::Instant::now();
        tier.set_active(false);
        paint();
        let clearing = started.elapsed();
        let row_count = panel.records.observe_children().n_items();
        eprintln!("713 sales: open={opening:?}, clear={clearing:?}, mounted rows={row_count}");
        assert!(row_count <= 256, "the general view mounted {row_count} rows at once");
        assert_eq!(panel.record_model.n_items(), 713);
        assert!(!panel.scroll.vscrollbar().is_mapped());
        assert_eq!(panel.scroll.vscrollbar_policy(), gtk::PolicyType::External);
        let scroll = panel.scroll.vadjustment();
        scroll.set_value(scroll.upper() - scroll.page_size());
        let frames = gtk::glib::MainLoop::new(None, false);
        let quit = frames.clone();
        gtk::glib::timeout_add_local_once(Duration::from_millis(100), move || quit.quit());
        frames.run();
        assert!(has_visible_label(panel.records.upcast_ref(), "₽1.162"));
        assert!(panel.scroll.vadjustment().value() > 0.0);
        window.close();
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn sold_panel_distinguishes_verified_fields_and_tier_only_sales_from_receipt_samples() {
        gtk::init().unwrap();
        let mut orders: Vec<OrderEntry> = serde_json::from_value(serde_json::json!([
            {"ts":0,"kind":"venda","name":"DIGLETT","quantity":1,"amount":null,"iv":89},
            {"ts":1,"kind":"venda","name":"Psyduck","quantity":1,"amount":null,"iv":94,
                "pokemon":{"tier":2,"shiny":false,"nature":"Calma","price":16000}},
            {"ts":1,"kind":"venda","name":"Pokémon","quantity":420,"amount":187520,"receipt":{"lines":
                (1..=6).map(|i| serde_json::json!({"name":"Voltorb","quantity":1,"level":30+i,"price":440+i})).collect::<Vec<_>>()}},
            {"ts":2,"kind":"venda_tier","name":"T2","quantity":23,"pokemon":{"tier":2,"shiny":false}},
            {"ts":3,"kind":"venda","name":"Loot","quantity":1721,"amount":103992,
                "receipt":{"lines":[{"name":"Loot descartável","quantity":1721,"price":103992}]}}
        ])).unwrap();
        fn labels(widget: &gtk::Widget, texts: &mut Vec<String>) {
            if let Some(label) = widget.downcast_ref::<gtk::Label>()
                && label.is_visible()
            {
                texts.push(label.text().to_string());
            }
            let mut child = widget.first_child();
            while let Some(widget) = child {
                labels(&widget, texts);
                child = widget.next_sibling();
            }
        }
        let panel = SoldPanel::new();
        let window = gtk::Window::builder().default_width(780).default_height(360)
            .child(&panel.root).build();
        window.present();
        panel.render(&orders, true);
        let displayed = || {
            while gtk::glib::MainContext::default().iteration(false) {}
            let mut texts = Vec::new();
            labels(panel.root.upcast_ref(), &mut texts);
            texts.join("\n")
        };
        let all = displayed();
        assert!(all.contains("DIGLETT") && all.contains("Psyduck"), "{all}");
        assert!(all.contains("Sem ficha") && all.contains("T2 ×23"), "{all}");
        assert!(!all.contains("Voltorb"), "{all}");
        assert_eq!(
            panel
                .groups
                .borrow()
                .iter()
                .map(|group| group.name.as_str())
                .collect::<Vec<_>>(),
            ["DIGLETT", "Psyduck"]
        );
        let mut legacy_values = Vec::new();
        labels(panel.records.upcast_ref(), &mut legacy_values);
        assert!(legacy_values.iter().any(|text| text.contains("89%")));
        assert_eq!(visible_label_count(panel.records.upcast_ref(), "—"), 4);

        panel
            .cards
            .last_child()
            .unwrap()
            .downcast::<gtk::ToggleButton>()
            .unwrap()
            .emit_clicked();
        let verified = displayed();
        assert!(
            verified.contains("94%") && verified.contains("Calma") && verified.contains("₽16.000"),
            "{verified}"
        );
        assert!(!verified.contains("Sem ficha"));

        let t1_filter = panel.filters.first_child().unwrap().downcast::<gtk::ToggleButton>().unwrap();
        let t2_filter = t1_filter.next_sibling().unwrap().downcast::<gtk::ToggleButton>().unwrap();
        t2_filter.set_active(true);
        let t2 = displayed();
        assert!(t2.contains("Psyduck") && t2.contains("94%") && t2.contains("T2 ×23"), "{t2}");
        assert!(
            !t2.contains("DIGLETT")
                && !t2.contains("Voltorb")
                && !t2.contains("Nenhum registro"),
            "{t2}"
        );
        t2_filter.set_active(false);
        t1_filter.set_active(true);
        let t1 = displayed();
        assert!(t1.contains("DIGLETT") && t1.contains("89%"), "{t1}");
        assert!(!t1.contains("Psyduck") && !t1.contains("Voltorb"), "{t1}");
        let partial: OrderEntry = serde_json::from_value(serde_json::json!({
            "ts":4,"kind":"venda","name":"Pokémon","quantity":1,"amount":40,
            "receipt":{"partial":true,"lines":[]}
        }))
        .unwrap();
        orders.push(partial);
        panel.selection.borrow_mut().tiers = 0;
        panel.render(&orders, false);
        let updated = displayed();
        assert!(!updated.contains("Voltorb"), "{updated}");

        let (_strip, metrics) = Metrics::new();
        metrics.render(&orders, 3600, true);
        assert_eq!(metrics.totals[0].text(), "₽291.552");
        window.close();
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn sold_panel_selector_tracks_clicks_filters_and_replacements() {
        gtk::init().unwrap();
        let order = |name: &str, tier: u8| OrderEntry {
            ts: 1,
            kind: "venda".into(),
            name: name.into(),
            quantity: 1,
            amount: None,
            iv: Some(90),
            minimum_iv: None,
            pokemon: Some(crate::chrome_dashboard::PokemonSale {
                tier,
                shiny: false,
                nature: Some("Calma".into()),
                sprite: None,
                price: Some(1_000),
                level: None,
            }),
            receipt: None,
        };
        let panel = SoldPanel::new();
        panel.render(&[order("Diglett", 1), order("Pikachu", 2)], true);
        assert_eq!(panel.groups.borrow().len(), 2);
        assert!(panel.selection.borrow().selected.is_none());
        assert_eq!(panel.record_model.n_items(), 2);

        let diglett = panel
            .cards
            .first_child()
            .unwrap()
            .downcast::<gtk::ToggleButton>()
            .unwrap();
        let pikachu = diglett
            .next_sibling()
            .unwrap()
            .downcast::<gtk::ToggleButton>()
            .unwrap();
        pikachu.emit_clicked();
        assert!(pikachu.is_active());
        assert_eq!(
            panel.selection.borrow().selected.as_deref(),
            Some("Pikachu")
        );
        assert_eq!(panel.record_model.n_items(), 1);
        pikachu.emit_clicked();
        assert!(!pikachu.is_active() && !diglett.is_active());
        assert_eq!(panel.record_model.n_items(), 2);
        diglett.emit_clicked();
        assert!(diglett.is_active());
        panel.select_species(None, None);
        assert!(!diglett.is_active());
        assert_eq!(panel.record_model.n_items(), 2);

        panel
            .filters
            .first_child()
            .unwrap()
            .downcast::<gtk::ToggleButton>()
            .unwrap()
            .set_active(true);
        assert!(panel.selection.borrow().selected.is_none());
        assert_eq!(panel.selection.borrow().visible.len(), 1);

        panel.render(&[order("Psyduck", 1)], true);
        assert!(panel.selection.borrow().selected.is_none());
        panel.render(&[order("Eevee", 1)], false);
        assert!(panel.selection.borrow().selected.is_none());
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn sold_panel_shows_an_empty_state_without_sales() {
        gtk::init().unwrap();
        let panel = SoldPanel::new();
        panel.render(&[], true);
        assert!(panel.empty.is_visible());
        assert_eq!(
            panel.empty.text(),
            "Nenhum registro por espécie ou tier neste recorte."
        );
        assert!(!panel.strip.is_visible());
        assert!(!panel.record_header.is_visible());

        let batch = OrderEntry {
            ts: 1,
            kind: "venda".into(),
            name: "Pokémon".into(),
            quantity: 420,
            amount: Some(187_520),
            iv: None,
            minimum_iv: None,
            pokemon: None,
            receipt: None,
        };
        panel.render(&[batch], true);
        assert!(panel.empty.is_visible());
        assert!(!panel.strip.is_visible());
        assert!(!panel.record_header.is_visible());
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn sold_header_stays_fixed_when_the_rows_scroll() {
        gtk::init().unwrap();
        let fixture =
            std::env::temp_dir().join(format!("pokeafk-resumo-visual-{}", std::process::id()));
        std::fs::create_dir(&fixture).unwrap();
        let now = unix_now();
        let psyduck = serde_json::to_string(&OrderEntry {
            ts: now - 2 * 3600,
            kind: "venda".into(),
            name: "Psyduck".into(),
            quantity: 1,
            amount: None,
            iv: Some(92),
            minimum_iv: None,
            pokemon: Some(crate::chrome_dashboard::PokemonSale {
                tier: 2,
                shiny: false,
                nature: Some("Calma".into()),
                sprite: species_sprite("Psyduck"),
                price: Some(16_000),
                level: None,
            }),
            receipt: None,
        })
        .unwrap();
        std::fs::write(
            fixture.join("resumo-2-historico.jsonl"),
            format!("{psyduck}\n"),
        )
        .unwrap();
        for (index, (name, level, hunt)) in [
            ("Iara", 81, "Electrode"),
            ("Caio", 64, "Dratini"),
            ("Lia", 53, "Machop"),
            ("Rui", 38, "Pikachu"),
        ]
        .into_iter()
        .enumerate()
        {
            let slot = index as u8 + 1;
            std::fs::write(
                fixture.join(format!("resumo-{slot}-inicio.json")),
                format!(r#"{{"since":{},"offset":0}}"#, now - 8 * 3600),
            )
            .unwrap();
            chrome_dashboard::begin(&fixture, slot).unwrap();
            let mut control = serde_json::to_value(Control::default()).unwrap();
            control["enabled"] = serde_json::json!(true);
            control["sales_enabled"] = serde_json::json!(true);
            control["sales"]["loot"] = serde_json::json!(true);
            std::fs::write(
                fixture.join(format!("conta-{slot}.json")),
                serde_json::to_vec(&control).unwrap(),
            )
            .unwrap();
            std::fs::write(fixture.join(format!("conta-{slot}-status.json")), serde_json::to_vec(&serde_json::json!({
                "connected": true, "character": name, "level": level, "purchase_next": now + 1080, "sale_next": now + 2520
            })).unwrap()).unwrap();
            chrome_dashboard::telemetry(
                &fixture,
                slot,
                chrome_dashboard::Telemetry {
                    effects: GAME_BADGES
                        .iter()
                        .zip([
                            ("×1,35", "100% + VIP +25% + Buff de mundo +10%"),
                            ("×1,35", "100% + VIP +25% + Buff de mundo +10%"),
                            ("×1", "Sem bônus"),
                            ("×1", "Sem bônus"),
                            ("×1,05", "Buff de mundo ×1,05"),
                        ])
                        .map(|((name, _), (value, source))| chrome_dashboard::Effect {
                            label: (*name).into(),
                            value: value.into(),
                            source: source.into(),
                        })
                        .collect(),
                    boosts: [
                        "+10% de XP de treinador e de Pokémon, para todos os jogadores",
                        "+5% na chance de aparecer shiny, para todos os jogadores",
                    ]
                    .map(|description| chrome_dashboard::Boost {
                        label: "Evento 10k Players - Outland!".into(),
                        description: description.into(),
                        time: String::new(),
                    })
                    .into(),
                    hunt: Some(chrome_dashboard::Hunt {
                        shiny_seen: Some(7),
                        shiny_caught: Some(3),
                        details: vec![],
                    }),
                    hunt_target: Some(HuntTarget {
                        name: hunt.into(),
                        level: Some(35),
                        sprite: None,
                    }),
                    ..Default::default()
                },
            )
            .unwrap();
        }
        let mut orders = Vec::new();
        for (name, tier, count) in [
            ("Electrode", 1, 6),
            ("Diglett", 1, 1),
            ("Machop", 2, 2),
            ("Dratini", 3, 2),
            ("Pikachu", 4, 1),
            ("Doduo", 5, 1),
            ("Abra", 3, 1),
            ("Geodude", 4, 1),
            ("Drowzee", 3, 1),
            ("Krabby", 2, 1),
            ("Gastly", 3, 1),
            ("Cubone", 2, 1),
            ("Eevee", 1, 1),
        ] {
            for index in 0..count {
                let legacy = name == "Diglett";
                orders.push(OrderEntry {
                    ts: now,
                    kind: "venda".into(),
                    name: name.into(),
                    quantity: 1,
                    amount: None,
                    iv: Some(if legacy { 89 } else { 92 - index }),
                    minimum_iv: None,
                    pokemon: (!legacy).then(|| crate::chrome_dashboard::PokemonSale {
                        tier: if name == "Electrode" {
                            [1, 1, 3, 4, 5, 2][usize::from(index)]
                        } else {
                            tier
                        },
                        shiny: false,
                        nature: Some("Calma".into()),
                        sprite: species_sprite(name),
                        price: Some(15_400 + u64::from(index) * 1400),
                        level: None,
                    }),
                    receipt: None,
                });
            }
        }
        orders.push(OrderEntry {
            ts: now,
            kind: "venda".into(),
            name: "Pokémon".into(),
            quantity: 420,
            amount: Some(187_520),
            iv: None,
            minimum_iv: None,
            pokemon: None,
            receipt: Some(crate::chrome_dashboard::ReceiptDetails {
                partial: false,
                stock_after: None,
                lines: (1_u32..=6)
                    .map(|i| crate::chrome_dashboard::ReceiptLine {
                        name: "Voltorb".into(),
                        quantity: 1,
                        level: Some(30 + i),
                        price: Some(440 + u64::from(i)),
                    })
                    .collect(),
            }),
        });
        orders.push(OrderEntry {
            ts: now,
            kind: "venda_tier".into(),
            name: "T2".into(),
            quantity: 23,
            amount: None,
            iv: None,
            minimum_iv: None,
            pokemon: Some(crate::chrome_dashboard::PokemonSale {
                tier: 2,
                shiny: false,
                nature: None,
                sprite: None,
                price: None,
                level: None,
            }),
            receipt: None,
        });
        for (name, kind, quantity, amount) in [
            ("Loot", "venda", 12, 35_000),
            ("Loot", "venda", 5, 20_400),
            ("Loot", "venda", 7, 48_000),
            ("Ultra Ball", "compra", 100, 15_400),
            ("Super Poção", "compra", 50, 7_000),
            ("Great Ball", "compra", 70, 9_800),
            ("Poção", "compra", 30, 700),
            ("Reviver", "compra", 7, 3_000),
            ("Ultra Ball", "compra", 58, 8_700),
        ] {
            orders.push(OrderEntry {
                ts: now,
                kind: kind.into(),
                name: name.into(),
                quantity,
                amount: Some(amount),
                iv: None,
                minimum_iv: None,
                pokemon: None,
                receipt: None,
            });
        }
        orders.reverse();
        chrome_dashboard::record_orders(&fixture, 1, orders).unwrap();
        chrome_dashboard::record_collection(&fixture, 1, [12, 4]).unwrap();
        let mut collection_height_at_1024 = None;
        for (width, height) in [
            (1024, 1000),
            (1440, 900),
            (390, 850),
            (360, 850),
            (1024, 770),
        ] {
            let current = Rc::new(Cell::new(1));
            let view = build(&fixture, current.clone(), Rc::new(|_| {}), Rc::new(|| {}), None);
            let page = gtk::Window::builder()
                .default_width(width)
                .default_height(height)
                .child(&view)
                .build();
            page.present();
            let loop_ = gtk::glib::MainLoop::new(None, false);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(Duration::from_millis(900), move || quit.quit());
            loop_.run();
            view.allocate(view.width(), view.height(), -1, None);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(Duration::from_millis(200), move || quit.quit());
            loop_.run();
            if let Ok(scale) = std::env::var("POKEAFK_RESUMO_EXPECT_SCALE") {
                assert_eq!(page.scale_factor(), scale.parse::<i32>().unwrap());
            }

            assert_eq!(view.width(), width);
            for (class, family) in [
                ("resumo-title", "Tektur"),
                ("resumo-hunt-name", "IBM Plex Sans"),
                ("resumo-mult", "Barlow Semi Condensed"),
            ] {
                let widget = find_class(view.upcast_ref(), class).unwrap();
                let ctx = widget.pango_context();
                let css = ctx.font_description().unwrap();
                let font = ctx.load_font(&css).unwrap().describe();
                eprintln!("{class}: {css} -> {font}");
                assert_eq!(font.family().as_deref(), Some(family));
            }
            let record_header = find_class(&view.clone().upcast(), "resumo-record-header").unwrap();
            let record_scroll = find_class(&view.clone().upcast(), "resumo-record-scroll")
                .unwrap()
                .downcast::<gtk::ScrolledWindow>()
                .unwrap();
            let panel = record_header.parent().unwrap();
            assert!(has_visible_label(&panel, "Electrode"));
            assert!(has_visible_label(&panel, "92%"));
            assert!(has_visible_label(&panel, "Calma"));
            assert!(has_visible_label(&panel, "₽15.400"));
            assert!(!has_visible_label(&panel, "Voltorb"));
            let collection = find_class(view.upcast_ref(), "resumo-collection-cards").unwrap();
            let bounds = |widget: &gtk::Widget| widget.compute_bounds(&view).unwrap();
            assert!(bounds(&panel).width() <= width as f32);
            assert!(!record_scroll.vscrollbar().is_mapped());
            let list_bounds = bounds(record_scroll.upcast_ref());
            let price_header = record_header.last_child().unwrap().last_child().unwrap();
            let record = find_class(record_scroll.upcast_ref(), "resumo-record").unwrap();
            let price = record.last_child().unwrap().last_child().unwrap();
            for label in [price_header, price] {
                let label_bounds = bounds(&label);
                assert!(
                    list_bounds.x() + list_bounds.width() - label_bounds.x() - label_bounds.width() >= 10.0,
                    "price at {width}x{height}: label {label_bounds:?}, list {list_bounds:?}"
                );
            }
            if width >= 690 {
                let cards_bounds = bounds(&collection);
                let panel_bounds = bounds(&panel);
                assert_eq!(cards_bounds.y(), panel_bounds.y());
                assert_eq!(cards_bounds.height(), panel_bounds.height());
                if width == 1024
                    && let Some(previous_height) =
                        collection_height_at_1024.replace(cards_bounds.height())
                {
                    assert_eq!(cards_bounds.height(), previous_height);
                }
            }
            let first_card = collection.first_child().unwrap();
            let second_card = first_card.next_sibling().unwrap();
            for (one, two) in [
                (first_card.first_child(), second_card.first_child()),
                (first_card.last_child(), second_card.last_child()),
            ] {
                let one = bounds(&one.unwrap());
                let two = bounds(&two.unwrap());
                assert_eq!((one.x(), one.width()), (two.x(), two.width()));
            }
            for class in ["resumo-stat-shiny", "resumo-stat-t1", "resumo-stat-t2"] {
                let card = find_class(view.upcast_ref(), class).unwrap();
                let badge = bounds(&find_class(&card, "resumo-protection-badge").unwrap());
                let stats = card.last_child().unwrap();
                for counter in [stats.prev_sibling().unwrap(), stats] {
                    let caption = counter.first_child().unwrap();
                    assert_eq!(bounds(&caption).y(), badge.y());
                    assert!(counter.last_child().unwrap().height() >= 23);
                }
                if let Some(share) = find_class(&card, "resumo-minor") {
                    assert!(bounds(&share).y() - badge.y() - badge.height() >= 5.0);
                }
            }
            let info = find_class(view.upcast_ref(), "resumo-bonus-tip").unwrap();
            let info_icon = info
                .downcast_ref::<gtk::MenuButton>()
                .unwrap()
                .child()
                .unwrap()
                .downcast::<gtk::Image>()
                .unwrap();
            assert_eq!(
                info_icon.icon_name().as_deref(),
                Some("help-about-symbolic")
            );
            assert_eq!(info_icon.pixel_size(), 16);
            let shiny_caption = bounds(&info.prev_sibling().unwrap());
            assert!(info.width() >= 22 && info.height() >= 18);
            assert!(bounds(&info).x() - shiny_caption.x() - shiny_caption.width() >= 6.0);
            let filter_row = find_class(view.upcast_ref(), "resumo-filters").unwrap();
            let filter = filter_row.first_child().unwrap().first_child().unwrap();
            assert_eq!((filter.width(), filter.height()), (47, 24));
            let filters = bounds(&filter_row);
            assert!(filters.x() + filters.width() <= width as f32);
            let heading_row = filter_row.parent().unwrap().downcast::<gtk::Box>().unwrap();
            assert_eq!(
                heading_row.orientation(),
                if width >= 1024 {
                    gtk::Orientation::Horizontal
                } else {
                    gtk::Orientation::Vertical
                }
            );
            if heading_row.orientation() == gtk::Orientation::Horizontal {
                let title = filter_row
                    .prev_sibling()
                    .unwrap()
                    .last_child()
                    .unwrap()
                    .downcast::<gtk::Label>()
                    .unwrap();
                let (ink, _) = title.layout().pixel_extents();
                let title_bottom = bounds(title.upcast_ref()).y()
                    + (title.layout_offsets().1 + ink.y() + ink.height()) as f32;
                assert!((title_bottom - (filters.y() + filters.height() - 3.0)).abs() <= 1.0);
            } else {
                assert_eq!(bounds(&panel).y() - filters.y() - filters.height(), 6.0);
            }
            let sales = find_class(view.upcast_ref(), "resumo-ledger").unwrap();
            let purchases = sales.next_sibling().unwrap();
            for ledger in [sales, purchases] {
                let amount = find_class(&ledger, "resumo-ledger-amount").unwrap();
                let row = bounds(&amount.parent().unwrap());
                let value = bounds(&amount);
                assert!(row.x() + row.width() - value.x() - value.width() >= 10.0);
            }
            assert!(
                filter_row.width() <= 5 * 47 + 4 * 4,
                "tier controls occupy {}px",
                filter_row.width(),
            );
            let before = record_header.compute_bounds(&panel).unwrap().y();
            assert!(!record_header.is_ancestor(&record_scroll));
            let table = record_header.next_sibling().unwrap();
            assert!(record_scroll.is_ancestor(&table));
            let shiny = find_class(view.upcast_ref(), "resumo-protection-shiny").unwrap();
            assert_eq!((shiny.width(), shiny.height()), (57, 22));
            let settings = shiny.settings();
            let animations = settings.is_gtk_enable_animations();
            settings.set_gtk_enable_animations(false);
            let scroll = record_scroll.vadjustment();
            let offset = (scroll.upper() - scroll.page_size()).min(48.0);
            assert!(offset > 0.0);
            scroll.set_value(offset);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(Duration::from_millis(160), move || quit.quit());
            loop_.run();
            assert_eq!(before, record_header.compute_bounds(&panel).unwrap().y());
            assert_eq!(scroll.value(), offset);
            for class in ["resumo-stat-t1", "resumo-stat-t2"] {
                let card = find_class(view.upcast_ref(), class).unwrap();
                let badge = find_class(&card, "resumo-protection-tier").unwrap();
                assert_eq!(
                    (badge.width(), badge.height()),
                    (shiny.width(), shiny.height())
                );
            }
            let record_iv = find_class(record_scroll.upcast_ref(), "resumo-iv-percent")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            assert!(record_iv.text().ends_with('%'));
            assert_eq!(view.has_css_class("resumo-narrow"), width < 620);
            let title = find_class(view.upcast_ref(), "resumo-title")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            let (ink, _) = title.layout().pixel_extents();
            let expected = if width < 620 {
                "32768"
            } else if width >= 1200 {
                "65536"
            } else {
                "54272"
            };
            assert!(title.attributes().unwrap().to_string().contains(expected));
            let hunt = find_class(view.upcast_ref(), "resumo-hunt-label").unwrap();
            let account = find_class(view.upcast_ref(), "resumo-account-tag").unwrap();
            let sprite = find_class(view.upcast_ref(), "resumo-hunt-sprite").unwrap();
            let x = |widget: gtk::Widget| widget.compute_bounds(&view).unwrap().x();
            assert!(x(sprite.clone()) < x(hunt.clone()) && x(hunt) < x(account.clone()));
            let account_card = find_class(view.upcast_ref(), "resumo-account").unwrap();
            let account_grid = account_card.parent().unwrap().parent().unwrap();
            let grid = bounds(&account_grid);
            assert!((bounds(title.upcast_ref()).x() + ink.x() as f32 - grid.x()).abs() <= 1.0);
            let bonus = bounds(&info);
            assert!((bonus.x() + bonus.width() - grid.x() - grid.width()).abs() <= 1.0);
            let canvas = account_card.first_child().unwrap().first_child().unwrap();
            let canvas_bounds = bounds(&canvas);
            let corner = canvas_bounds.x() + canvas_bounds.width()
                - account_corner_cut(canvas.width()) as f32;
            let account_name = find_class(&account_card, "resumo-account-name").unwrap();
            for widget in [account, account_name] {
                let label = bounds(&widget);
                assert!((corner - label.x() - label.width()).abs() <= 1.0);
            }
            let timers = find_class(&account_card, "resumo-delays").unwrap();
            let tips = find_class(view.upcast_ref(), "resumo-timer-tips").unwrap();
            for timer in [timers.first_child().unwrap(), timers.last_child().unwrap()] {
                let tip = find_class(&timer, "resumo-tip")
                    .unwrap()
                    .downcast::<gtk::Button>()
                    .unwrap();
                let icon = tip.child().unwrap().downcast::<gtk::Image>().unwrap();
                assert_eq!(
                    icon.icon_name().as_deref(),
                    info_icon.icon_name().as_deref()
                );
                let (icon, timer) = (bounds(icon.upcast_ref()), bounds(&timer));
                let top = icon.y() - timer.y();
                let right = timer.x() + timer.width() - icon.x() - icon.width();
                assert!(
                    (top - right).abs() <= 1.0,
                    "timer icon insets: {top}, {right}"
                );
                tip.emit_clicked();
                let quit = loop_.clone();
                gtk::glib::timeout_add_local_once(Duration::from_millis(65), move || quit.quit());
                loop_.run();
                let mut visible = tips.first_child().unwrap();
                while !visible.is_visible() {
                    visible = visible
                        .next_sibling()
                        .expect("tooltip de Compra ou Venda aberto");
                }
                let popup = bounds(&visible);
                assert!(
                    (icon.y() - popup.y() - popup.height() - 4.0).abs() <= 1.0,
                    "timer popup at {width}x{height}: anchor {icon:?}, popup {popup:?}, requested {:?}",
                    visible.measure(gtk::Orientation::Vertical, visible.width())
                );
                assert!(popup.x() >= 0.0 && popup.x() + popup.width() <= width as f32);
                let anchor = icon.x() + icon.width() / 2.0;
                assert!(anchor >= popup.x() + 8.0 && anchor <= popup.x() + popup.width() - 8.0);
                if width == 1024
                    && height == 770
                    && let Ok(output) = std::env::var("POKEAFK_RESUMO_CAPTURE_DIR")
                {
                    let name = if visible == tips.first_child().unwrap() {
                        "compra"
                    } else {
                        "venda"
                    };
                    let snapshot = gtk::Snapshot::new();
                    page.snapshot_child(&view, &snapshot);
                    let node = snapshot.to_node().unwrap();
                    page.renderer()
                        .unwrap()
                        .render_texture(&node, None)
                        .save_to_png(Path::new(&output).join(format!("tooltip-{name}.png")))
                        .unwrap();
                }
                visible.set_visible(false);
            }
            if width == 390 && height == 850 {
                let first = find_class(view.upcast_ref(), "resumo-species")
                    .unwrap()
                    .downcast::<gtk::ToggleButton>()
                    .unwrap();
                let legacy = first
                    .next_sibling()
                    .unwrap()
                    .downcast::<gtk::ToggleButton>()
                    .unwrap();
                assert_eq!(legacy.tooltip_text().as_deref(), Some("Diglett"));
                legacy.emit_clicked();
                assert!(has_visible_label(&panel, "89%"));
                assert_eq!(visible_label_count(&panel, "—"), 2);
            }
            if let Ok(output) = std::env::var("POKEAFK_RESUMO_CAPTURE_DIR") {
                let outer = find_class(view.upcast_ref(), "resumo-page-scroll")
                    .unwrap()
                    .downcast::<gtk::ScrolledWindow>()
                    .unwrap();
                let full_height = (outer.vadjustment().upper().ceil() as i32).max(view.height());
                view.allocate(width, full_height, -1, None);
                let snapshot = gtk::Snapshot::new();
                page.snapshot_child(&view, &snapshot);
                let node = snapshot.to_node().expect("widget renderizado");
                let renderer = page.renderer().unwrap();
                renderer
                    .render_texture(&node, None)
                    .save_to_png(Path::new(&output).join(format!("hub-{width}x{height}.png")))
                    .unwrap();
            }
            let tier = find_class(&view.clone().upcast(), "resumo-tier")
                .unwrap()
                .downcast::<gtk::ToggleButton>()
                .unwrap();
            let badge = tier.child().unwrap();
            let tier_text = find_class(&badge, "resumo-protection-text")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            assert_eq!((badge.width(), badge.height()), (47, 24));
            assert_eq!(tier_text.text(), "T1");
            let gray = tier_text.color();
            assert_eq!(gray.red(), gray.green());
            assert_eq!(gray.green(), gray.blue());
            tier.set_active(true);
            assert!(find_class(record_scroll.upcast_ref(), "resumo-iv-percent").is_some());
            assert!(find_class(record_scroll.upcast_ref(), "resumo-iv").is_none());

            let render_badge = |widget: &gtk::Widget, scale: f32| {
                let snapshot = gtk::Snapshot::new();
                snapshot.scale(scale, scale);
                widget.parent().unwrap().snapshot_child(widget, &snapshot);
                let node = snapshot.to_node().unwrap();
                page.renderer().unwrap().render_texture(&node, None)
            };
            if width == 1440 {
                let quit = loop_.clone();
                gtk::glib::timeout_add_local_once(Duration::from_millis(100), move || quit.quit());
                loop_.run();
                assert_ne!(tier_text.color(), gray);
                let stationary = render_badge(&badge, 1.0).save_to_png_bytes();
                let shiny_stationary = render_badge(&shiny, 1.0).save_to_png_bytes();
                settings.set_gtk_enable_animations(true);
                let quit = loop_.clone();
                gtk::glib::timeout_add_local_once(Duration::from_millis(1250), move || quit.quit());
                loop_.run();
                assert_ne!(render_badge(&badge, 1.0).save_to_png_bytes(), stationary);
                assert_ne!(
                    render_badge(&shiny, 1.0).save_to_png_bytes(),
                    shiny_stationary
                );
                settings.set_gtk_enable_animations(false);
                let quit = loop_.clone();
                gtk::glib::timeout_add_local_once(Duration::from_millis(100), move || quit.quit());
                loop_.run();
                assert_eq!(render_badge(&badge, 1.0).save_to_png_bytes(), stationary);
                assert_eq!(
                    render_badge(&shiny, 1.0).save_to_png_bytes(),
                    shiny_stationary
                );
                if let Ok(output) = std::env::var("POKEAFK_RESUMO_CAPTURE_DIR") {
                    let mut next = filter_row.first_child();
                    let mut toggles = Vec::new();
                    while let Some(widget) = next {
                        next = widget.next_sibling();
                        let toggle = widget.downcast::<gtk::ToggleButton>().unwrap();
                        toggle.set_active(true);
                        toggles.push(toggle);
                    }
                    let quit = loop_.clone();
                    gtk::glib::timeout_add_local_once(Duration::from_millis(100), move || {
                        quit.quit()
                    });
                    loop_.run();
                    for (widget, file) in [
                        (&filter_row, "filtros-ativos-2x.png"),
                        (&collection, "colecao-2x.png"),
                    ] {
                        render_badge(widget, 2.0)
                            .save_to_png(Path::new(&output).join(file))
                            .unwrap();
                    }
                    for toggle in toggles {
                        toggle.set_active(false);
                    }
                    let quit = loop_.clone();
                    gtk::glib::timeout_add_local_once(Duration::from_millis(100), move || {
                        quit.quit()
                    });
                    loop_.run();
                    render_badge(&filter_row, 2.0)
                        .save_to_png(Path::new(&output).join("filtros-inativos-2x.png"))
                        .unwrap();
                }
            }
            tier.set_active(false);
            settings.set_gtk_enable_animations(animations);
            assert!(find_class(record_scroll.upcast_ref(), "resumo-iv-percent").is_some());
            assert!(find_class(record_scroll.upcast_ref(), "resumo-iv").is_none());
            let info = info.downcast::<gtk::MenuButton>().unwrap();
            let popover = info.popover().unwrap();
            info.first_child()
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap()
                .emit_clicked();
            assert!(popover.is_visible());
            let origins = find_class(popover.upcast_ref(), "resumo-bonus-topics").unwrap();
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(Duration::from_millis(65), move || quit.quit());
            loop_.run();
            assert_eq!(origins.width(), 276);
            let reading = origins.prev_sibling().unwrap().downcast::<gtk::Label>().unwrap();
            assert!(reading.is_visible() && reading.text().starts_with("Última leitura em "));
            let mut topic = origins.first_child();
            for (name, details) in [
                (
                    "XP de treinador",
                    "▪  100% Base\n▪  VIP +25%\n▪  Buff global +10%",
                ),
                (
                    "XP de Pokémon",
                    "▪  100% Base\n▪  VIP +25%\n▪  Buff global +10%",
                ),
                ("Drop", "Sem bônus"),
                ("Captura", "Sem bônus"),
                (
                    "Shiny",
                    "▪  Buff global\n▪  Evento 10k Players · Outland\n▪  +5% de Shiny",
                ),
            ] {
                let section = topic.take().unwrap();
                topic = section.next_sibling();
                let heading = section
                    .first_child()
                    .unwrap()
                    .downcast::<gtk::Label>()
                    .unwrap();
                let copy = section
                    .last_child()
                    .unwrap()
                    .downcast::<gtk::Label>()
                    .unwrap();
                assert_eq!(heading.text(), name);
                assert_eq!(copy.text(), details);
                assert_eq!(copy.layout().line_count() as usize, details.lines().count());
            }
            assert!(topic.is_none());
            info.popdown();
            if width == 1024 && height == 770 {
                let first_account = find_class(view.upcast_ref(), "resumo-account")
                    .unwrap()
                    .downcast::<gtk::Button>()
                    .unwrap();
                let account_flow = first_account.parent().unwrap().parent().unwrap();
                let second_account = account_flow
                    .first_child()
                    .unwrap()
                    .next_sibling()
                    .unwrap()
                    .first_child()
                    .unwrap()
                    .downcast::<gtk::Button>()
                    .unwrap();
                second_account.emit_clicked();
                assert_eq!(current.get(), 2);
                assert!(has_visible_label(view.upcast_ref(), "Psyduck"));

                let first_period = find_class(view.upcast_ref(), "resumo-period")
                    .unwrap()
                    .downcast::<gtk::ToggleButton>()
                    .unwrap();
                let period_row = first_period.parent().unwrap();
                let mut child = period_row.first_child();
                let mut one_hour = None;
                let mut eight_hour = None;
                while let Some(widget) = child {
                    child = widget.next_sibling();
                    let Ok(button) = widget.downcast::<gtk::ToggleButton>() else {
                        continue;
                    };
                    match button.label().as_deref() {
                        Some("1h") => one_hour = Some(button),
                        Some("8h") => eight_hour = Some(button),
                        _ => {}
                    }
                }
                let one_hour = one_hour.unwrap();
                one_hour.set_active(true);
                assert!(one_hour.is_active());
                assert!(find_class(view.upcast_ref(), "resumo-species").is_none());
                let eight_hour = eight_hour.unwrap();
                eight_hour.set_active(true);
                assert!(eight_hour.is_active());
                let psyduck = find_class(view.upcast_ref(), "resumo-species").unwrap();
                assert_eq!(psyduck.tooltip_text().as_deref(), Some("Psyduck"));

                first_account.emit_clicked();
                assert_eq!(current.get(), 1);
                let first_species = find_class(view.upcast_ref(), "resumo-species")
                    .unwrap()
                    .downcast::<gtk::ToggleButton>()
                    .unwrap();
                let second_species = first_species
                    .next_sibling()
                    .unwrap()
                    .downcast::<gtk::ToggleButton>()
                    .unwrap();
                second_species.emit_clicked();
                assert!(second_species.is_active());
                assert!(!first_species.is_active());

                let reset = find_class(view.upcast_ref(), "resumo-reset")
                    .unwrap()
                    .downcast::<gtk::MenuButton>()
                    .unwrap();
                let popover = reset.popover().unwrap();
                popover.popup();
                let quit = loop_.clone();
                gtk::glib::timeout_add_local_once(Duration::from_millis(100), move || quit.quit());
                loop_.run();
                assert_eq!(
                    find_class(popover.upcast_ref(), "resumo-ledger-title")
                        .unwrap()
                        .downcast::<gtk::Label>()
                        .unwrap()
                        .text(),
                    "Zerar o período da conta 1?"
                );
                let actions = find_class(popover.upcast_ref(), "resumo-reset-actions").unwrap();
                actions
                    .last_child()
                    .unwrap()
                    .downcast::<gtk::Button>()
                    .unwrap()
                    .emit_clicked();
                assert!(chrome_dashboard::read(&fixture, 1).unwrap().orders.is_empty());
                let connection =
                    rusqlite::Connection::open(fixture.join("historico.sqlite3")).unwrap();
                let retained: i64 = connection
                    .query_row(
                        "SELECT count(*) FROM history WHERE account = 1",
                        [],
                        |row| row.get(0),
                    )
                    .unwrap();
                assert!(retained > 0);
                if let Ok(output) = std::env::var("POKEAFK_RESUMO_CAPTURE_DIR") {
                    let quit = loop_.clone();
                    gtk::glib::timeout_add_local_once(Duration::from_millis(100), move || {
                        quit.quit()
                    });
                    loop_.run();
                    let snapshot = gtk::Snapshot::new();
                    page.snapshot_child(&view, &snapshot);
                    let node = snapshot.to_node().unwrap();
                    page.renderer()
                        .unwrap()
                        .render_texture(&node, None)
                        .save_to_png(Path::new(&output).join("zerado-1024x770.png"))
                        .unwrap();
                }
            }
            page.close();
        }
        std::fs::remove_dir_all(fixture).unwrap();
    }

    fn find_class(widget: &gtk::Widget, class: &str) -> Option<gtk::Widget> {
        if widget.has_css_class(class) {
            return Some(widget.clone());
        }
        let mut child = widget.first_child();
        while let Some(candidate) = child {
            if let Some(found) = find_class(&candidate, class) {
                return Some(found);
            }
            child = candidate.next_sibling();
        }
        None
    }

    fn has_visible_label(widget: &gtk::Widget, text: &str) -> bool {
        if let Some(label) = widget.downcast_ref::<gtk::Label>()
            && label.is_visible()
            && label.text().as_str() == text
        {
            return true;
        }
        let mut child = widget.first_child();
        while let Some(candidate) = child {
            if has_visible_label(&candidate, text) {
                return true;
            }
            child = candidate.next_sibling();
        }
        false
    }

    fn visible_label_count(widget: &gtk::Widget, text: &str) -> usize {
        let mut count = 0;
        if let Some(label) = widget.downcast_ref::<gtk::Label>()
            && label.is_visible()
            && label.text().as_str() == text
        {
            count += 1;
        }
        let mut child = widget.first_child();
        while let Some(candidate) = child {
            count += visible_label_count(&candidate, text);
            child = candidate.next_sibling();
        }
        count
    }
}
