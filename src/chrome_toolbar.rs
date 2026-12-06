use crate::chrome_restock::{Status, load_status, valid_avatar};
use gtk::{cairo, prelude::*};
use gtk4 as gtk;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};

const TOOLBAR_SPACING: i32 = 48;
const TOOLBAR_CSS: &str = "
    @define-color visor_menu #202228;
    @define-color visor_raised #2b2e34;
    @define-color visor_edge #50545d;
    @define-color visor_stroke #090a0c;
    @define-color visor_accent #c9ff47;

    .hub-toolbar {
        background-color: @visor_raised;
        color: #eff0f2;
        border-bottom: 1px solid @visor_stroke;
        font-family: 'Tektur', sans-serif;
    }
    .hub-nav .nav-tab {
        padding: 0 24px;
        color: #b9bec8;
        font-family: 'UAV OSD Sans Mono', 'Tektur', sans-serif;
        font-size: 22px;
        font-weight: 400;
    }
    .hub-compact-brand .hub-nav .nav-tab { padding: 0 10px; }
    .hub-nav .nav-tab + .nav-tab { border-left: 1px solid #2e3137; }
    .hub-nav .current-page { background-color: #1d1f24; color: @visor_accent; }
    .hub-extensions {
        background: @visor_raised;
        color: #eff0f2;
        border: 1px solid @visor_stroke;
        padding: 0 8px;
        min-height: 34px;
        box-shadow: none;
    }
    .hub-extensions:hover { background: #363a42; }
    .hub-status { color: @visor_accent; }
    .hub-status.paused { color: #ff43c5; }
    .hub-status.disconnected { color: #b9bec8; }
    .hub-status-readout {
        background: @visor_menu;
        border: 1px solid @visor_stroke;
        padding: 6px 8px;
    }
    .hub-status-marker {
        background: currentColor;
        min-width: 6px;
        min-height: 6px;
    }
    .hub-status-state { font-size: 11px; }
    .hub-status-detail { color: #eff0f2; font-size: 13px; }
    .hub-status-next {
        background-image: linear-gradient(225deg, transparent 0px, transparent 5px, #eff0f2 5px);
        color: @visor_stroke;
        min-width: 70px;
    }
    .hub-status-next-caption { font-size: 10px; }
    .hub-status-next-time {
        font-family: 'Quantico', monospace;
        font-size: 21px;
        font-weight: 700;
    }

    .visor-select > button {
        background: @visor_raised;
        color: #eff0f2;
        border: 1px solid @visor_edge;
        border-radius: 100px;
        box-shadow: none;
        padding: 0;
        min-height: 34px;
    }
    .visor-select > button:hover, .visor-select > button:checked {
        background: #363a42;
        border-color: @visor_accent;
    }
    .visor-select > button:focus-visible {
        outline: 1px solid @visor_accent;
        outline-offset: 2px;
    }
    .profile-identity { font-weight: 650; }
    .profile-subtitle { font-weight: 400; }
    .profile-avatar {
        background: @visor_stroke;
        border: 1px solid @visor_accent;
        border-radius: 100px;
        color: @visor_accent;
    }
    .visor-select > button .profile-avatar-frame { margin: 6px 0 6px 6px; }
    .visor-select > button .profile-slot {
        background: #ececee;
        color: #18191c;
        border-left: 1px solid @visor_stroke;
        border-radius: 0 100px 100px 0;
        padding: 0 11px 0 9px;
        font-size: 11px;
        font-weight: 700;
    }
    .visor-select > button .profile-slot.numbered {
        min-width: 27px;
        font-family: 'Quantico', monospace;
        font-size: 23px;
        font-weight: 700;
    }
    .visor-select > button:hover .profile-slot,
    .visor-select > button:checked .profile-slot { background: #fff; }
    .visor-select > popover,
    .visor-select > popover > contents {
        background: transparent;
        border: 0;
        border-radius: 0;
        box-shadow: none;
        padding: 0;
    }
    .visor-select popover list {
        background: @visor_menu;
        color: #eff0f2;
        border: 1px solid @visor_edge;
        border-radius: 0 0 5px 0;
        box-shadow: none;
        padding: 3px;
        margin: 0;
    }
    .visor-select popover row {
        min-height: 24px;
        margin: 0;
        padding: 3px;
        border-radius: 0;
        color: #eff0f2;
        background: transparent;
        font-weight: 600;
    }
    .visor-select popover row + row { border-top: 1px solid @visor_raised; }
    .visor-select popover row:hover { background-color: #363a42; }
    .visor-select popover row:selected {
        background-color: @visor_accent;
        color: #171b0c;
    }
    .visor-select popover .profile-selection { opacity: 0; }
    .visor-select popover row:selected .profile-selection { opacity: 1; }
    .visor-select popover row:focus-visible {
        outline: 1px solid #eff0f2;
        outline-offset: -1px;
    }
    .visor-select popover row:selected:focus-visible { outline-color: #36451c; }
";

fn toolbar_space([width, height]: [i32; 2]) -> i32 {
    if width <= 0 || height <= 0 {
        return 0;
    }
    (i64::from(height) * i64::from(TOOLBAR_SPACING) / i64::from(width)).min(i64::from(height) / 5)
        as i32
}

pub fn run(dir: &Path) -> Result<(), String> {
    let app = gtk::Application::new(
        Some("io.pokeafk.hub.toolbar"),
        gtk::gio::ApplicationFlags::NON_UNIQUE,
    );
    let dir = dir.to_path_buf();
    app.connect_activate(move |app| build(app, &dir));
    let exit_code = app.run_with_args::<&str>(&[]);
    if exit_code == gtk::glib::ExitCode::SUCCESS {
        Ok(())
    } else {
        Err(format!(
            "A interface GTK encerrou com código {}.",
            exit_code.get()
        ))
    }
}

struct StatusDetail {
    viewport: gtk::ScrolledWindow,
    label: gtk::Label,
    repeat: gtk::Label,
    animation: Cell<Option<gtk::TickCallbackId>>,
}

impl StatusDetail {
    const GAP: i32 = 24;

    fn new() -> Self {
        let label = gtk::Label::builder().single_line_mode(true).build();
        let repeat = gtk::Label::builder()
            .single_line_mode(true)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .visible(false)
            .build();
        let line = gtk::Box::new(gtk::Orientation::Horizontal, Self::GAP);
        line.add_css_class("hub-status-detail");
        line.append(&label);
        line.append(&repeat);

        let viewport = gtk::ScrolledWindow::new();
        viewport.set_policy(gtk::PolicyType::External, gtk::PolicyType::Never);
        viewport.set_min_content_width(216);
        viewport.set_kinetic_scrolling(false);
        viewport.set_child(Some(&line));
        Self {
            viewport,
            label,
            repeat,
            animation: Cell::new(None),
        }
    }

    fn set_text(&self, message: &str) {
        if self.label.text() == message {
            return;
        }
        if let Some(animation) = self.animation.take() {
            animation.remove();
        }
        self.viewport.hadjustment().set_value(0.0);
        self.repeat.set_visible(false);
        self.label.set_text(message);
        self.repeat.set_text(message);
        let label = self.label.clone();
        let repeat = self.repeat.clone();
        let start = Cell::new(None);
        let animation = self.viewport.add_tick_callback(move |viewport, clock| {
            let width = viewport.width();
            if width == 0 {
                return gtk::glib::ControlFlow::Continue;
            }
            let (_, text_width, _, _) = label.measure(gtk::Orientation::Horizontal, -1);
            if text_width <= width || !viewport.settings().is_gtk_enable_animations() {
                viewport.hadjustment().set_value(0.0);
                repeat.set_visible(false);
                return gtk::glib::ControlFlow::Break;
            }
            let now = clock.frame_time();
            let first_frame = start.get().unwrap_or_else(|| {
                start.set(Some(now));
                repeat.set_visible(true);
                now
            });
            let elapsed = (now - first_frame - 900_000).max(0) as f64 / 1_000_000.0;
            let offset = (elapsed * 42.0) % f64::from(text_width + Self::GAP);
            viewport.hadjustment().set_value(offset);
            gtk::glib::ControlFlow::Continue
        });
        self.animation.set(Some(animation));
    }
}

struct Toolbar {
    dir: PathBuf,
    account: Cell<u8>,
    extensions: gtk::Button,
    status: gtk::Box,
    status_state: gtk::Label,
    status_detail: StatusDetail,
    status_next: gtk::CenterBox,
    status_time: gtk::Label,
    error: gtk::Label,
}

impl Toolbar {
    fn refresh_status(&self) {
        let status = load_status(&self.dir, self.account.get());
        self.extensions.set_visible(!status.connected);
        let state = if status.paused {
            "Pausado"
        } else if status.busy {
            "Verificando estoque"
        } else if status.connected {
            "Conectado"
        } else {
            "Desconectado"
        };
        let style = if status.paused {
            "paused"
        } else if status.connected {
            "connected"
        } else {
            "disconnected"
        };
        let message = match status.message.trim() {
            "Pronto para consultar" => "Aguardando ação",
            "Confira o estoque antes de reativar." => "Use Checar antes de reativar",
            "Extensão desconectada" => "Verifique a extensão do Chrome",
            "Consultando estoque…" => "Verificando itens para compra…",
            "Verificando reposição…" => "Revisando metas de compra…",
            "Testando a compra de uma unidade…" => "Compra de teste: 1 unidade",
            "Conferindo proteção e favoritos…" => "Verificando proteção de Pokémon…",
            detail => detail,
        };
        self.status.set_css_classes(&["hub-status", style]);
        self.status_state.set_text(state);
        self.status_detail.set_text(message);
        let next = status
            .next
            .and_then(|time| i64::try_from(time).ok())
            .and_then(|time| gtk::glib::DateTime::from_unix_local(time).ok())
            .and_then(|time| time.format("%H:%M").ok());
        self.status_next.set_visible(next.is_some());

        let mut summary = state.to_owned();
        if !message.is_empty() {
            summary.push_str(" · ");
            summary.push_str(message);
        }
        if let Some(time) = next {
            self.status_time.set_text(time.as_str());
            summary.push_str(" · Próx. ");
            summary.push_str(time.as_str());
        }
        self.status.set_tooltip_text(Some(&summary));
    }
}

struct AccountLabels {
    widget: gtk::Box,
    avatar: gtk::Stack,
    portrait: gtk::Picture,
    avatar_data: RefCell<Option<String>>,
    name: gtk::Label,
    subtitle: gtk::Label,
    slot: Option<gtk::Label>,
}

impl AccountLabels {
    fn new(show_slot: bool) -> Self {
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let frame = gtk::Overlay::new();
        frame.add_css_class("profile-avatar-frame");
        frame.set_halign(gtk::Align::Start);
        frame.set_valign(gtk::Align::Center);
        let square = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        square.set_size_request(32, 32);
        frame.set_child(Some(&square));
        let avatar = gtk::Stack::new();
        avatar.add_css_class("profile-avatar");
        avatar.set_overflow(gtk::Overflow::Hidden);
        let fallback = gtk::Image::from_icon_name("avatar-default-symbolic");
        fallback.set_pixel_size(14);
        avatar.add_named(&fallback, Some("fallback"));
        let portrait = gtk::Picture::new();
        portrait.set_content_fit(gtk::ContentFit::Contain);
        avatar.add_named(&portrait, Some("portrait"));
        frame.add_overlay(&avatar);
        widget.append(&frame);
        let identity = gtk::Box::new(gtk::Orientation::Vertical, 0);
        identity.add_css_class("profile-identity");
        identity.set_valign(gtk::Align::Center);
        identity.set_hexpand(true);
        let name = gtk::Label::new(None);
        let subtitle = gtk::Label::new(None);
        subtitle.add_css_class("caption");
        subtitle.add_css_class("dim-label");
        subtitle.add_css_class("profile-subtitle");
        subtitle.set_max_width_chars(24);
        for label in [&name, &subtitle] {
            label.set_xalign(0.0);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            identity.append(label);
        }
        widget.append(&identity);

        let slot = show_slot.then(|| {
            let slot = gtk::Label::new(None);
            slot.add_css_class("profile-slot");
            widget.append(&slot);
            slot
        });
        Self {
            widget,
            avatar,
            portrait,
            avatar_data: RefCell::new(None),
            name,
            subtitle,
            slot,
        }
    }

    fn update(&self, account: u8, status: &Status) {
        let character = status.character.as_deref();
        let email = status.email.as_deref();
        let portrait = status.avatar.as_deref().filter(|_| character.is_some());
        if self.avatar_data.borrow().as_deref() != portrait {
            let texture = portrait
                .filter(|value| valid_avatar(value))
                .and_then(|value| {
                    let data = gtk::glib::base64_decode(value);
                    gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from(&data[..])).ok()
                });
            self.portrait.set_paintable(texture.as_ref());
            self.avatar.set_visible_child_name(if texture.is_some() {
                "portrait"
            } else {
                "fallback"
            });
            self.avatar_data.replace(portrait.map(str::to_owned));
        }
        let slot_name = format!("Conta {account}");
        let player_name = character.or(email);
        let fallback_name = if self.slot.is_some() { "" } else { &slot_name };
        let name = player_name.unwrap_or(fallback_name);
        let email = email.filter(|email| *email != name);
        let level = status.level.map(|level| format!("Nv. {level}"));
        let subtitle = level.as_deref().or(email).unwrap_or_default();
        let slot_text = if player_name.is_some() {
            account.to_string()
        } else {
            slot_name.clone()
        };
        if self
            .slot
            .as_ref()
            .is_none_or(|label| label.text() == slot_text)
            && self.name.text() == name
            && self.subtitle.text() == subtitle
        {
            return;
        }
        if let Some(label) = &self.slot {
            label.set_label(&slot_text);
            if player_name.is_some() {
                label.add_css_class("numbered");
            } else {
                label.remove_css_class("numbered");
            }
        }
        self.name.set_visible(!name.is_empty());
        self.name.set_label(name);
        if let Some(level) = status.level {
            self.subtitle.set_markup(&format!("<b>Nv.</b> {level}"));
        } else {
            self.subtitle.set_label(subtitle);
        }
        self.subtitle.set_visible(!subtitle.is_empty());
        let mut tooltip = slot_name;
        if let Some(name) = player_name {
            tooltip.push('\n');
            tooltip.push_str(name);
        }
        if let Some(level) = &level {
            tooltip.push('\n');
            tooltip.push_str(level);
        }
        if let Some(email) = email {
            tooltip.push('\n');
            tooltip.push_str(email);
        }
        self.widget.set_tooltip_text(Some(&tooltip));
    }
}

struct AccountPicker {
    button: gtk::MenuButton,
    current: AccountLabels,
    options: Vec<AccountLabels>,
}

impl AccountPicker {
    fn new(toolbar: &Rc<Toolbar>) -> Rc<Self> {
        let current = AccountLabels::new(true);
        let button = gtk::MenuButton::new();
        button.set_cursor_from_name(Some("pointer"));
        button.add_css_class("visor-select");
        button.set_valign(gtk::Align::Center);
        button.set_direction(gtk::ArrowType::Down);
        button.set_child(Some(&current.widget));
        button.update_property(&[gtk::accessible::Property::Label("Selecionar perfil")]);

        let list = gtk::ListBox::new();
        list.set_cursor_from_name(Some("pointer"));
        list.set_selection_mode(gtk::SelectionMode::Single);
        let menu_width = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
        menu_width.add_widget(&button);
        menu_width.add_widget(&list);
        let options: Vec<_> = (1..=4)
            .map(|_| {
                let option = AccountLabels::new(false);
                let marker = gtk::DrawingArea::new();
                marker.add_css_class("profile-selection");
                marker.set_content_width(7);
                marker.set_content_height(7);
                marker.set_valign(gtk::Align::Center);
                marker.set_margin_end(6);
                marker.set_can_target(false);
                marker.set_draw_func(|widget, context, _, _| {
                    let color = widget.color();
                    context.set_source_rgb(
                        color.red().into(),
                        color.green().into(),
                        color.blue().into(),
                    );
                    context.move_to(2.0, 0.0);
                    for (x, y) in [(7.0, 0.0), (7.0, 5.0), (5.0, 7.0), (0.0, 7.0), (0.0, 2.0)] {
                        context.line_to(x, y);
                    }
                    context.close_path();
                    let _ = context.fill();
                });
                option.widget.append(&marker);
                list.append(&option.widget);
                option
            })
            .collect();
        list.select_row(list.row_at_index(0).as_ref());

        let popover = gtk::Popover::new();
        popover.set_cursor_from_name(Some("pointer"));
        popover.set_position(gtk::PositionType::Bottom);
        popover.set_halign(gtk::Align::Start);
        popover.set_offset(0, 6);
        popover.set_has_arrow(false);
        let viewport = gtk::ScrolledWindow::new();
        viewport.set_policy(gtk::PolicyType::External, gtk::PolicyType::Never);
        viewport.set_child(Some(&list));
        button.set_create_popup_func({
            let viewport = viewport.clone();
            let list = list.clone();
            let toolbar = toolbar.clone();
            move |button| {
                viewport.set_min_content_width(button.width());
                list.select_row(
                    list.row_at_index(i32::from(toolbar.account.get() - 1))
                        .as_ref(),
                );
            }
        });
        let revealer = gtk::Revealer::new();
        revealer.set_transition_type(gtk::RevealerTransitionType::Crossfade);
        revealer.set_transition_duration(120);
        revealer.set_child(Some(&viewport));
        popover.set_child(Some(&revealer));
        popover.connect_map({
            let revealer = revealer.clone();
            move |_| revealer.set_reveal_child(true)
        });
        popover.connect_closed({
            let revealer = revealer.clone();
            move |_| revealer.set_reveal_child(false)
        });
        let popup = popover.downgrade();
        revealer.connect_child_revealed_notify(move |revealer| {
            if !revealer.reveals_child()
                && let Some(popover) = popup.upgrade()
            {
                popover.popdown();
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed({
            let revealer = revealer.clone();
            move |_, key, _, _| {
                if key != gtk::gdk::Key::Escape {
                    return gtk::glib::Propagation::Proceed;
                }
                revealer.set_reveal_child(false);
                gtk::glib::Propagation::Stop
            }
        });
        popover.add_controller(keys);
        button.set_popover(Some(&popover));
        let picker = Rc::new(Self {
            button,
            current,
            options,
        });
        picker.refresh(toolbar);
        let picker_ref = Rc::downgrade(&picker);
        let toolbar = toolbar.clone();
        let revealer = revealer.downgrade();
        list.connect_row_activated(move |_, row| {
            if let Some(revealer) = revealer.upgrade()
                && revealer.reveals_child()
                && let Some(picker) = picker_ref.upgrade()
            {
                toolbar.account.set(row.index() as u8 + 1);
                toolbar.refresh_status();
                picker.refresh(&toolbar);
                revealer.set_reveal_child(false);
            }
        });
        picker
    }

    fn refresh(&self, toolbar: &Toolbar) {
        for (index, option) in self.options.iter().enumerate() {
            let account = index as u8 + 1;
            let status = load_status(&toolbar.dir, account);
            option.update(account, &status);
            if account == toolbar.account.get() {
                self.current.update(account, &status);
            }
        }
    }
}

fn brand_pixbuf(
    bytes: &gtk::glib::Bytes,
    (width, height): (i32, i32),
) -> Result<gtk::gdk_pixbuf::Pixbuf, gtk::glib::Error> {
    let input = gtk::gio::MemoryInputStream::from_bytes(bytes);
    gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        &input,
        width,
        height,
        false,
        gtk::gio::Cancellable::NONE,
    )
}

fn brand_image(svg: &'static [u8]) -> gtk::Widget {
    let bytes = gtk::glib::Bytes::from_static(svg);
    let pixbuf = match brand_pixbuf(&bytes, (-1, -1)) {
        Ok(pixbuf) => pixbuf,
        Err(error) => {
            eprintln!("Marca do PokéAFK Hub: {error}");
            return gtk::Label::new(Some("PokéAFK Hub")).upcast();
        }
    };
    let (width, height) = (pixbuf.width(), pixbuf.height());
    let image = gtk::DrawingArea::builder()
        .content_width(width)
        .content_height(height)
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Center)
        .accessible_role(gtk::AccessibleRole::Img)
        .build();
    image.update_property(&[gtk::accessible::Property::Label("PokéAFK Hub")]);

    let raster = RefCell::new(((width, height), pixbuf));
    image.set_draw_func(move |widget, context, _, _| {
        let scale = widget
            .native()
            .and_then(|native| native.surface())
            .map_or_else(
                || f64::from(widget.scale_factor()),
                |surface| {
                    // GTK 4.10 exposes the integer factor. GTK 4.12 also exposes the exact scale.
                    if surface.find_property("scale").is_some() {
                        surface.property::<f64>("scale")
                    } else {
                        f64::from(surface.scale_factor())
                    }
                },
            );
        let pixels = (
            (f64::from(width) * scale).ceil() as i32,
            (f64::from(height) * scale).ceil() as i32,
        );
        let (size, pixbuf) = &mut *raster.borrow_mut();
        if *size != pixels {
            match brand_pixbuf(&bytes, pixels) {
                Ok(rendered) => *pixbuf = rendered,
                Err(error) => eprintln!("Escala da marca do PokéAFK Hub: {error}"),
            }
            *size = pixels;
        }
        context.scale(
            f64::from(width) / f64::from(pixbuf.width()),
            f64::from(height) / f64::from(pixbuf.height()),
        );
        context.set_source_pixbuf(pixbuf, 0.0, 0.0);
        if let Err(error) = context.paint() {
            eprintln!("Desenho da marca do PokéAFK Hub: {error}");
        }
    });
    image.connect_realize(|image| {
        if let Some(surface) = image.native().and_then(|native| native.surface()) {
            let property = if surface.find_property("scale").is_some() {
                "scale"
            } else {
                "scale-factor"
            };
            let image = image.downgrade();
            surface.connect_notify_local(Some(property), move |_, _| {
                if let Some(image) = image.upgrade() {
                    image.queue_draw();
                }
            });
        }
    });
    image.upcast()
}

fn fit_toolbar(bar: &gtk::CenterBox, brand: &gtk::Stack, monitor: &gtk::gdk::Monitor) {
    let viewport = monitor.geometry();
    let extra = toolbar_space([viewport.width(), viewport.height()]);
    bar.set_height_request(44 + extra);
    bar.remove_css_class("hub-compact-brand");
    brand.set_visible_child_name("assinatura");
    let (minimum_width, _, _, _) = bar.measure(gtk::Orientation::Horizontal, -1);
    if minimum_width > viewport.width() {
        brand.set_visible_child_name("orbita");
        bar.add_css_class("hub-compact-brand");
    }
}

fn grid_texture() -> Result<cairo::SurfacePattern, cairo::Error> {
    let tile = cairo::ImageSurface::create(cairo::Format::Rgb24, 64, 64)?;
    let ctx = cairo::Context::new(&tile)?;
    ctx.set_source_rgb(34.0 / 255.0, 36.0 / 255.0, 40.0 / 255.0);
    ctx.paint()?;
    ctx.set_line_width(1.0);
    ctx.set_source_rgba(0.73, 0.84, 0.37, 0.27);
    for (x, y) in [(2.5, 18.5), (18.5, 49.5), (34.5, 3.5), (50.5, 33.5)] {
        ctx.rectangle(x, y, 4.0, 4.0);
    }
    ctx.stroke()?;
    ctx.set_source_rgba(0.73, 0.84, 0.37, 0.4);
    for (x, y) in [(4.5, 36.5), (20.5, 7.5), (36.5, 52.5), (52.5, 21.5)] {
        ctx.move_to(x - 2.0, y - 2.0);
        ctx.line_to(x + 2.0, y + 2.0);
        ctx.move_to(x - 2.0, y + 2.0);
        ctx.line_to(x + 2.0, y - 2.0);
    }
    ctx.stroke()?;
    ctx.set_source_rgba(0.73, 0.84, 0.37, 0.22);
    for (x, y) in [(7.0, 8.0), (21.0, 32.0), (35.0, 26.0), (53.0, 56.0)] {
        ctx.rectangle(x, y, 1.0, 1.0);
        ctx.rectangle(x + 3.0, y + 3.0, 1.0, 1.0);
    }
    ctx.fill()?;
    let pattern = cairo::SurfacePattern::create(&tile);
    pattern.set_extend(cairo::Extend::Repeat);
    Ok(pattern)
}

fn show_grid_background(app: &gtk::Application) {
    let pattern = match grid_texture() {
        Ok(pattern) => pattern,
        Err(error) => {
            eprintln!("Textura da grade do Hub: {error}");
            return;
        }
    };
    let canvas = gtk::DrawingArea::new();
    canvas.set_can_target(false);
    canvas.set_draw_func(move |_, ctx, _, _| {
        if let Err(error) = ctx.set_source(&pattern).and_then(|()| ctx.paint()) {
            eprintln!("Fundo da grade do Hub: {error}");
        }
    });

    let window = gtk::ApplicationWindow::new(app);
    window.set_decorated(false);
    window.set_child(Some(&canvas));
    window.init_layer_shell();
    window.set_namespace(Some("pokeafk-hub-grid"));
    window.set_layer(Layer::Background);
    window.set_keyboard_mode(KeyboardMode::None);
    window.set_exclusive_zone(-1);
    for edge in [Edge::Top, Edge::Right, Edge::Bottom, Edge::Left] {
        window.set_anchor(edge, true);
    }
    window.present();
}

fn build(app: &gtk::Application, dir: &Path) {
    let extensions = gtk::Button::from_icon_name("application-x-addon-symbolic");
    extensions.add_css_class("hub-extensions");
    extensions.set_cursor_from_name(Some("pointer"));
    extensions.set_tooltip_text(Some("Abrir extensões do Chrome"));
    extensions.set_visible(false);

    let marker = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    marker.add_css_class("hub-status-marker");
    marker.set_valign(gtk::Align::Start);
    marker.set_margin_top(4);
    let status_state = gtk::Label::new(None);
    status_state.add_css_class("hub-status-state");
    status_state.set_xalign(0.0);
    let status_detail = StatusDetail::new();
    let status_lines = gtk::Box::new(gtk::Orientation::Vertical, 1);
    status_lines.append(&status_state);
    status_lines.append(&status_detail.viewport);
    let readout = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    readout.add_css_class("hub-status-readout");
    // Keep the marker outside the shared text column.
    readout.append(&marker);
    readout.append(&status_lines);

    let next_caption = gtk::Label::new(Some("Próximo"));
    next_caption.add_css_class("hub-status-next-caption");
    let status_time = gtk::Label::new(None);
    status_time.add_css_class("hub-status-next-time");
    let next_labels = gtk::Box::new(gtk::Orientation::Vertical, 0);
    next_labels.append(&next_caption);
    next_labels.append(&status_time);
    let status_next = gtk::CenterBox::new();
    status_next.add_css_class("hub-status-next");
    status_next.set_orientation(gtk::Orientation::Vertical);
    status_next.set_center_widget(Some(&next_labels));
    let status = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    status.append(&readout);
    status.append(&status_next);

    let error = gtk::Label::new(None);
    error.set_halign(gtk::Align::Start);
    error.add_css_class("error");
    error.set_ellipsize(gtk::pango::EllipsizeMode::End);
    error.set_max_width_chars(28);

    let toolbar = Rc::new(Toolbar {
        dir: dir.to_path_buf(),
        account: Cell::new(1),
        extensions: extensions.clone(),
        status: status.clone(),
        status_state,
        status_detail,
        status_next,
        status_time,
        error: error.clone(),
    });
    let profiles = AccountPicker::new(&toolbar);

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.add_css_class("hub-nav");
    row.set_halign(gtk::Align::Center);
    row.set_valign(gtk::Align::Fill);
    for label in ["JOGO", "LIVES", "ALERTAS", "AJUSTES"] {
        let tab = gtk::Label::new(Some(label));
        tab.add_css_class("nav-tab");
        if label == "JOGO" {
            tab.add_css_class("current-page");
        } else {
            tab.set_tooltip_text(Some("Em breve"));
        }
        row.append(&tab);
    }
    let brand = gtk::Stack::builder().hhomogeneous(false).build();
    brand.add_named(
        &brand_image(include_bytes!("../runtime/brand/assinatura.svg")),
        Some("assinatura"),
    );
    brand.add_named(
        &brand_image(include_bytes!("../runtime/brand/orbita.svg")),
        Some("orbita"),
    );
    brand.set_margin_end(6);
    let feedback = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    feedback.set_valign(gtk::Align::Center);
    feedback.append(&brand);
    feedback.append(&status);
    feedback.append(&error);
    feedback.append(&extensions);
    let bar = gtk::CenterBox::new();
    bar.set_margin_start(8);
    bar.set_margin_end(8);
    bar.set_start_widget(Some(&feedback));
    bar.set_center_widget(Some(&row));
    bar.set_end_widget(Some(&profiles.button));

    let window = gtk::ApplicationWindow::new(app);
    window.set_title(Some("PokéAFK Hub"));
    window.set_decorated(false);
    window.add_css_class("hub-toolbar");
    window.set_child(Some(&bar));
    window.init_layer_shell();
    window.set_namespace(Some("pokeafk-hub-toolbar"));
    window.set_layer(Layer::Top);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Left, true);
    window.set_anchor(Edge::Right, true);
    window.set_keyboard_mode(KeyboardMode::OnDemand);
    window.auto_exclusive_zone_enable();

    let display = gtk::prelude::WidgetExt::display(&window);
    let css = gtk::CssProvider::new();
    css.connect_parsing_error(|_, _, error| eprintln!("Estilo da barra do Hub: {error}"));
    css.load_from_data(TOOLBAR_CSS);
    gtk::style_context_add_provider_for_display(
        &display,
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    if let Some(monitor) = display
        .monitors()
        .item(0)
        .and_then(|item| item.downcast::<gtk::gdk::Monitor>().ok())
    {
        fit_toolbar(&bar, &brand, &monitor);
        let bar = bar.downgrade();
        let brand = brand.downgrade();
        monitor.connect_geometry_notify(move |monitor| {
            if let (Some(bar), Some(brand)) = (bar.upgrade(), brand.upgrade()) {
                fit_toolbar(&bar, &brand, monitor);
            }
        });
    }

    let extensions_toolbar = toolbar.clone();
    extensions.connect_clicked(move |_| {
        match crate::chrome_restock::open_extension_settings(
            &extensions_toolbar.dir,
            extensions_toolbar.account.get(),
        ) {
            Ok(()) => extensions_toolbar.error.set_text(""),
            Err(error) => extensions_toolbar
                .error
                .set_text(&format!("Falha ao abrir extensões: {error}")),
        }
    });

    toolbar.refresh_status();
    show_grid_background(app);
    window.present();
    let refresh_toolbar = toolbar.clone();
    gtk::glib::timeout_add_seconds_local(2, move || {
        refresh_toolbar.refresh_status();
        profiles.refresh(&refresh_toolbar);
        gtk::glib::ControlFlow::Continue
    });
}

#[cfg(test)]
mod tests {
    use super::{brand_pixbuf, gtk, toolbar_space};

    #[test]
    fn renders_the_brand_at_the_requested_device_size() {
        for (svg, size) in [
            (
                &include_bytes!("../runtime/brand/assinatura.svg")[..],
                (260, 42),
            ),
            (&include_bytes!("../runtime/brand/orbita.svg")[..], (52, 52)),
        ] {
            let bytes = gtk::glib::Bytes::from_static(svg);
            let image = brand_pixbuf(&bytes, size).unwrap();
            assert_eq!((image.width(), image.height()), size);
        }
    }

    #[test]
    fn reserves_space_for_the_top_toolbar() {
        assert_eq!(toolbar_space([2376, 1287]), 26);
        assert_eq!(toolbar_space([1800, 1000]), 26);
    }
}
