use crate::chrome_restock::{
    Control, Status, load_control, load_status, save_control, valid_avatar,
};
use crate::restock::{BALLS, POTIONS};
use gtk::cairo;
use gtk::prelude::*;
use gtk4 as gtk;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};

const SIDEBAR_WIDTH: i32 = 48;
const BALL_SPRITES: [&str; BALLS.len()] = [
    "poke-ball",
    "great-ball",
    "net-ball",
    "ultra-ball",
    "afk-ball",
];
const POTION_SPRITES: [&str; POTIONS.len()] = ["potion", "super-potion", "hyper-potion"];
const NEVOA_CSS: &str = "
    .hub-toolbar, .hub-sidebar { background-color: #060511; color: #f1f0fa; }
    .hub-sidebar { border-right: 1px solid rgba(159, 146, 224, 0.11); }
    .hub-sidebar .current-page { background-color: rgba(97, 87, 145, 0.27); color: #e3dbff; border-radius: 4px; }
    .hub-toolbar { font-family: 'Space Grotesk', sans-serif; }
    .hub-controls { font-weight: 700; }
    .hub-toolbar .hub-controls > dropdown > button,
    .hub-toolbar .hub-controls > button {
        background-image: none;
        background-color: #161324;
        color: #f7f3ff;
        border: 1px solid #655b7e;
        border-radius: 2px;
        min-height: 28px;
        padding: 0 8px;
        box-shadow: none;
    }
    .visor-stepper {
        background-color: #ded9ee;
        border: 1px solid #f3eafd;
        border-radius: 2px;
        color: #151225;
    }
    .visor-stepper > spinbutton,
    .visor-stepper > button {
        background-image: none;
        background: transparent;
        color: #151225;
        border: 0;
        border-radius: 0;
        box-shadow: none;
        min-height: 28px;
        padding: 0;
    }
    .visor-stepper > spinbutton {
        font-family: 'IBM Plex Mono', monospace;
        font-weight: 600;
        padding: 0 3px;
    }
    .visor-stepper > button { min-width: 19px; }
    .visor-stepper > button:first-child { border-right: 1px solid #a89bbf; }
    .visor-stepper > button:last-child { border-left: 1px solid #a89bbf; }
    .visor-stepper > button:hover { background-color: #c7bae3; }
    .visor-stepper > spinbutton:focus-within {
        outline: 1px solid #665776;
        outline-offset: -2px;
    }
    .hub-controls > dropdown > button { padding: 0 5px; }
    .hub-controls dropdown popover contents,
    .hub-profile popover contents {
        background-color: #171422;
        color: #f7f3ff;
        border: 1px solid #655b7e;
        border-radius: 3px;
        padding: 2px;
    }
    .hub-toolbar .hub-controls > dropdown > button:hover,
    .hub-toolbar .hub-controls > button:hover {
        border-color: #ac9cd9;
        background-color: #211937;
    }
    .hub-toolbar .hub-controls > button:checked {
        background-color: #232b20;
        border-color: #d9f58b;
        color: #e9ffa9;
    }
    .hub-toolbar .hub-controls > .hub-check {
        background-color: #d9f58b;
        border-color: #d9f58b;
        border-radius: 2px 6px 2px 2px;
        color: #171b0c;
    }
    .hub-toolbar .hub-controls > .hub-check:hover { background-color: #eafbb7; }
    .hub-toolbar .hub-profile > button {
        background: transparent;
        border-color: transparent;
        box-shadow: none;
        padding: 0 2px;
    }
    .hub-toolbar .hub-profile > button:hover { color: #d6c4ff; }
    .hub-profile row:hover, .hub-profile row:selected { background-color: #312840; }
    .hub-status { color: #c7bddc; }
";

fn nevoa_texture(width: i32, height: i32) -> Result<cairo::ImageSurface, cairo::Error> {
    let texture = cairo::ImageSurface::create(cairo::Format::Rgb24, width, height)?;
    let ctx = cairo::Context::new(&texture)?;
    ctx.set_source_rgb(6.0 / 255.0, 5.0 / 255.0, 17.0 / 255.0);
    ctx.paint()?;

    let glow = |distance: f64, spread: f64| (-(distance / spread).powi(2)).exp();
    for py in (0..height).step_by(4) {
        for px in (0..width).step_by(4) {
            let u = f64::from(px) / f64::from(width);
            let v = f64::from(py) / f64::from(height);
            let (x, y) = if height > width { (v, 1.0 - u) } else { (u, v) };
            let noise = ((f64::from(px / 4 + 1) * 81.31 + f64::from(py / 4 + 1) * 34.74).sin()
                * 13579.245)
                .rem_euclid(1.0);
            let cloud = 0.58
                * glow(y - 0.27 - 0.18 * (x * 9.0).sin(), 0.28)
                * (glow(x - 0.10, 0.19) + 0.75 * glow(x - 0.88, 0.22));
            let level = ((cloud * (0.68 + noise * 0.51) + noise * 0.045) * 11.0).round() / 11.0;
            let tint = 0.5 + 0.5 * (x * 7.0 - y * 3.0).sin();
            ctx.set_source_rgba(
                (9.0 + level * (89.0 + 61.0 * tint)) / 255.0,
                (9.0 + level * (89.0 - 30.0 * tint)) / 255.0,
                (23.0 + level * 205.0) / 255.0,
                0.56,
            );
            ctx.rectangle(f64::from(px), f64::from(py), 3.0, 3.0);
            ctx.fill()?;
        }
    }
    Ok(texture)
}

fn nevoa_surface(child: &impl IsA<gtk::Widget>) -> gtk::Overlay {
    let overlay = gtk::Overlay::new();
    let drawing = gtk::DrawingArea::new();
    drawing.set_can_target(false);
    overlay.set_child(Some(&drawing));
    overlay.add_overlay(child);
    overlay.set_measure_overlay(child, true);

    let pointer = Rc::new(Cell::new(None));
    let motion = gtk::EventControllerMotion::new();
    motion.set_propagation_phase(gtk::PropagationPhase::Capture);
    let position = pointer.clone();
    let canvas = drawing.downgrade();
    let move_light = move |x, y| {
        position.set(Some((x, y)));
        if let Some(canvas) = canvas.upgrade() {
            canvas.queue_draw();
        }
    };
    let enter = move_light.clone();
    motion.connect_enter(move |_, x, y| enter(x, y));
    motion.connect_motion(move |_, x, y| move_light(x, y));
    let position = pointer.clone();
    let canvas = drawing.downgrade();
    motion.connect_leave(move |_| {
        position.set(None);
        if let Some(canvas) = canvas.upgrade() {
            canvas.queue_draw();
        }
    });
    overlay.add_controller(motion);

    let mut texture: Option<cairo::ImageSurface> = None;
    drawing.set_draw_func(move |_, ctx, width, height| {
        if texture
            .as_ref()
            .is_none_or(|image| image.width() != width || image.height() != height)
        {
            match nevoa_texture(width, height) {
                Ok(image) => texture = Some(image),
                Err(error) => {
                    eprintln!("Textura Névoa: {error}");
                    return;
                }
            }
        }
        let result = (|| {
            let Some(image) = texture.as_ref() else {
                return Ok(());
            };
            ctx.set_source_surface(image, 0.0, 0.0)?;
            ctx.paint()?;
            if let Some((x, y)) = pointer.get() {
                ctx.save()?;
                ctx.translate(x, y);
                ctx.scale(104.0, 58.0);
                ctx.set_operator(cairo::Operator::Screen);
                let light = cairo::RadialGradient::new(0.0, 0.0, 0.0, 0.0, 0.0, 1.0);
                light.add_color_stop_rgba(0.0, 0.62, 0.55, 0.96, 0.36);
                light.add_color_stop_rgba(0.35, 0.40, 0.33, 0.84, 0.19);
                light.add_color_stop_rgba(0.67, 0.09, 0.05, 0.41, 0.0);
                let painted = ctx.set_source(light).and_then(|_| ctx.paint());
                ctx.restore()?;
                painted?;
            }
            Ok::<(), cairo::Error>(())
        })();
        if let Err(error) = result {
            eprintln!("Renderização do Névoa: {error}");
        }
    });
    overlay
}

fn toolbar_space([width, height]: [i32; 2]) -> i32 {
    if width <= 0 || height <= 0 {
        return 0;
    }
    (i64::from(height) * i64::from(SIDEBAR_WIDTH) / i64::from(width)).min(i64::from(height) / 5)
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

struct Toolbar {
    dir: PathBuf,
    account: Cell<u8>,
    syncing: Cell<bool>,
    hours: gtk::SpinButton,
    ball_kind: gtk::DropDown,
    ball_target: gtk::SpinButton,
    potion_kind: gtk::DropDown,
    potion_target: gtk::SpinButton,
    enabled: gtk::ToggleButton,
    extensions: gtk::Button,
    status: gtk::Label,
    error: gtk::Label,
}

impl Toolbar {
    fn populate(&self) {
        self.syncing.set(true);
        let control = load_control(&self.dir, self.account.get());
        self.hours
            .set_value(f64::from(control.prefs.hours.clamp(1, 168)));
        self.ball_kind
            .set_selected(control.prefs.ball_kind.min(BALLS.len() as u32 - 1));
        self.ball_target
            .set_value(f64::from(control.prefs.ball_target.min(100_000)));
        self.potion_kind
            .set_selected(control.prefs.potion_kind.min(POTIONS.len() as u32 - 1));
        self.potion_target
            .set_value(f64::from(control.prefs.potion_target.min(100_000)));
        self.enabled.set_active(control.enabled);
        self.syncing.set(false);
        self.refresh_status();
    }

    fn save(&self, update: impl FnOnce(&mut Control)) {
        let account = self.account.get();
        let mut control = load_control(&self.dir, account);
        update(&mut control);
        if let Err(error) = save_control(&self.dir, account, control) {
            self.error.set_text(&format!("Falha ao salvar: {error}"));
        } else {
            self.error.set_text("");
        }
    }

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
        let mut summary = state.to_owned();
        if !status.message.trim().is_empty() {
            summary.push_str(" · ");
            summary.push_str(status.message.trim());
        }
        if let Some(next) = status.next.and_then(|time| i64::try_from(time).ok()) {
            if let Ok(time) =
                gtk::glib::DateTime::from_unix_local(next).and_then(|time| time.format("%H:%M"))
            {
                summary.push_str(" · Próx. ");
                summary.push_str(time.as_str());
            }
        }
        self.status.set_text(&summary);
        self.status.set_tooltip_text(Some(&summary));
    }
}

struct AccountLabels {
    widget: gtk::Box,
    avatar: gtk::Picture,
    avatar_data: RefCell<Option<String>>,
    name: gtk::Label,
    email: gtk::Label,
}

impl AccountLabels {
    fn new(align: f32) -> Self {
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 3);
        widget.set_valign(gtk::Align::Center);
        let avatar = gtk::Picture::new();
        avatar.set_size_request(24, 24);
        avatar.set_content_fit(gtk::ContentFit::Contain);
        avatar.set_visible(false);
        widget.append(&avatar);
        let labels = gtk::Box::new(gtk::Orientation::Vertical, 0);
        labels.set_valign(gtk::Align::Center);
        let name = gtk::Label::new(None);
        let email = gtk::Label::new(None);
        email.add_css_class("caption");
        email.add_css_class("dim-label");
        for label in [&name, &email] {
            label.set_xalign(align);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            label.set_max_width_chars(24);
            labels.append(label);
        }
        widget.append(&labels);
        Self {
            widget,
            avatar,
            avatar_data: RefCell::new(None),
            name,
            email,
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
            self.avatar.set_paintable(texture.as_ref());
            self.avatar.set_visible(texture.is_some());
            self.avatar_data.replace(portrait.map(str::to_owned));
        }
        let fallback = format!("Painel {account}");
        let name = character.or(email).unwrap_or(&fallback);
        let email = email.filter(|email| *email != name);
        if self.name.text() == name && self.email.text() == email.unwrap_or_default() {
            return;
        }
        self.name.set_label(name);
        self.email.set_label(email.unwrap_or_default());
        self.email.set_visible(email.is_some());
        let tooltip = email.map_or_else(|| name.to_owned(), |email| format!("{name}\n{email}"));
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
        let current = AccountLabels::new(1.0);
        let button = gtk::MenuButton::new();
        button.add_css_class("hub-profile");
        button.set_valign(gtk::Align::Center);
        button.set_child(Some(&current.widget));
        button.set_direction(gtk::ArrowType::Down);
        button.set_always_show_arrow(true);
        button.update_property(&[gtk::accessible::Property::Label("Selecionar perfil")]);

        let list = gtk::ListBox::new();
        list.set_selection_mode(gtk::SelectionMode::Single);
        let options: Vec<_> = (1..=4)
            .map(|_| {
                let option = AccountLabels::new(0.0);
                option.widget.set_margin_start(6);
                option.widget.set_margin_end(6);
                option.widget.set_margin_top(3);
                option.widget.set_margin_bottom(3);
                list.append(&option.widget);
                option
            })
            .collect();
        list.select_row(list.row_at_index(0).as_ref());

        let popover = gtk::Popover::new();
        popover.set_position(gtk::PositionType::Bottom);
        popover.set_child(Some(&list));
        button.set_popover(Some(&popover));

        let picker = Rc::new(Self {
            button,
            current,
            options,
        });
        picker.refresh(toolbar);
        let picker_ref = Rc::downgrade(&picker);
        let toolbar = toolbar.clone();
        list.connect_row_activated(move |_, row| {
            if let Some(picker) = picker_ref.upgrade() {
                toolbar.account.set(row.index() as u8 + 1);
                toolbar.populate();
                picker.refresh(&toolbar);
                picker.button.popdown();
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

fn fit_toolbar(row: &gtk::CenterBox, monitor: &gtk::gdk::Monitor) {
    let viewport = monitor.geometry();
    let extra = toolbar_space([viewport.width(), viewport.height()]);
    let top = extra / 2;
    row.set_margin_top(4 + top);
    row.set_margin_bottom(4 + extra - top);
}

fn build_sidebar(app: &gtk::Application, toolbar_row: &gtk::CenterBox) -> gtk::ApplicationWindow {
    let window = gtk::ApplicationWindow::new(app);
    window.set_title(Some("Navegação do PokéAFK Hub"));
    window.set_decorated(false);
    window.set_default_size(SIDEBAR_WIDTH, 1);
    window.set_size_request(SIDEBAR_WIDTH, 1);
    window.add_css_class("hub-sidebar");
    window.init_layer_shell();
    window.set_namespace(Some("pokeafk-hub-sidebar"));
    window.set_layer(Layer::Bottom);
    for edge in [Edge::Top, Edge::Bottom, Edge::Left] {
        window.set_anchor(edge, true);
    }
    window.set_keyboard_mode(KeyboardMode::None);
    window.set_exclusive_zone(SIDEBAR_WIDTH);

    let display = gtk::prelude::WidgetExt::display(&window);
    let css = gtk::CssProvider::new();
    css.connect_parsing_error(|_, _, error| eprintln!("Estilo do Névoa: {error}"));
    css.load_from_data(NEVOA_CSS);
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
        fit_toolbar(toolbar_row, &monitor);
        let row = toolbar_row.downgrade();
        monitor.connect_geometry_notify(move |monitor| {
            if let Some(row) = row.upgrade() {
                fit_toolbar(&row, monitor);
            }
        });
    }

    let navigation = gtk::Box::new(gtk::Orientation::Vertical, 6);
    navigation.set_margin_top(6);
    for (icon, label, active) in [
        ("applications-games-symbolic", "Jogo", true),
        ("video-display-symbolic", "Lives", false),
        ("alarm-symbolic", "Alertas", false),
        ("emblem-system-symbolic", "Ajustes", false),
    ] {
        let slot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        slot.set_halign(gtk::Align::Center);
        slot.set_size_request(32, 32);
        let image = gtk::Image::from_icon_name(icon);
        image.set_pixel_size(16);
        image.set_hexpand(true);
        image.set_halign(gtk::Align::Center);
        image.update_property(&[gtk::accessible::Property::Label(label)]);
        slot.append(&image);
        if active {
            slot.add_css_class("current-page");
            slot.set_tooltip_text(Some(label));
        } else {
            slot.add_css_class("dim-label");
            slot.set_tooltip_text(Some(&format!("{label} · em breve")));
        }
        navigation.append(&slot);
    }
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::External)
        .child(&navigation)
        .build();
    window.set_child(Some(&nevoa_surface(&scroll)));
    window
}

fn item_menu(assets: &Path, names: &[&str], sprites: &[&str]) -> gtk::DropDown {
    let textures: Vec<_> = sprites
        .iter()
        .map(|sprite| {
            let size = if *sprite == "afk-ball" { 18 } else { 24 };
            let sprite = assets.join(format!("{sprite}.png"));
            gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(sprite, size, size, true)
                .ok()
                .map(|pixbuf| gtk::gdk::Texture::for_pixbuf(&pixbuf))
        })
        .collect();
    let menu = gtk::DropDown::from_strings(names);
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, object| {
        let item = object.downcast_ref::<gtk::ListItem>().unwrap();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        let image = gtk::Picture::new();
        image.set_size_request(24, 24);
        image.set_content_fit(gtk::ContentFit::Contain);
        row.append(&image);
        row.append(&gtk::Label::new(None));
        item.set_child(Some(&row));
    });
    factory.connect_bind(move |_, object| {
        let item = object.downcast_ref::<gtk::ListItem>().unwrap();
        let value = item.item().and_downcast::<gtk::StringObject>().unwrap();
        let row = item.child().and_downcast::<gtk::Box>().unwrap();
        let image = row.first_child().and_downcast::<gtk::Picture>().unwrap();
        let label = row.last_child().and_downcast::<gtk::Label>().unwrap();
        let texture = textures
            .get(item.position() as usize)
            .and_then(Option::as_ref);
        image.set_paintable(texture);
        image.set_visible(texture.is_some());
        label.set_label(&value.string().to_uppercase());
    });
    menu.set_factory(Some(&factory));
    menu
}

fn steppers(spin: &gtk::SpinButton) -> gtk::Box {
    let group = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    group.add_css_class("visor-stepper");
    spin.set_alignment(0.5);
    // Keep the native numeric entry and wrap it with the two Visor arrows.
    let mut child = spin.first_child();
    while let Some(widget) = child {
        child = widget.next_sibling();
        if widget.is::<gtk::Button>() {
            widget.set_visible(false);
        }
    }
    let down = gtk::Button::from_icon_name("pan-start-symbolic");
    let up = gtk::Button::from_icon_name("pan-end-symbolic");
    for (button, direction, label) in [
        (&down, gtk::SpinType::StepBackward, "Diminuir"),
        (&up, gtk::SpinType::StepForward, "Aumentar"),
    ] {
        let spin = spin.clone();
        button.set_tooltip_text(Some(label));
        button.update_property(&[gtk::accessible::Property::Label(label)]);
        button.connect_clicked(move |_| {
            spin.update();
            spin.spin(direction, 1.0);
        });
    }
    group.append(&down);
    group.append(spin);
    group.append(&up);
    group
}

fn build(app: &gtk::Application, dir: &Path) {
    let assets = dir.with_file_name("visor");
    let clock = gtk::Image::from_icon_name("preferences-system-time-symbolic");
    clock.set_pixel_size(24);
    if let Ok(svg) = std::fs::read_to_string(assets.join("stopwatch.svg")) {
        let loader = gtk::gdk_pixbuf::PixbufLoader::new();
        loader.set_size(24, 24);
        if loader
            .write(svg.replace("currentColor", "#eeebf9").as_bytes())
            .is_ok()
            && loader.close().is_ok()
        {
            clock.set_from_pixbuf(loader.pixbuf().as_ref());
        }
    }
    clock.set_tooltip_text(Some("Intervalo entre verificações, em horas."));
    let hours = gtk::SpinButton::with_range(1.0, 168.0, 1.0);
    hours.set_digits(0);
    hours.set_width_chars(3);
    hours.update_property(&[gtk::accessible::Property::Label("Intervalo, em horas")]);

    let ball_kind = item_menu(&assets, &BALLS, &BALL_SPRITES);
    ball_kind.set_tooltip_text(Some("Tipo de bola para manter em estoque"));
    ball_kind.set_size_request(112, -1);
    let ball_target = gtk::SpinButton::with_range(0.0, 100_000.0, 1.0);
    ball_target.set_digits(0);
    ball_target.set_width_chars(6);
    ball_target.set_tooltip_text(Some("Quantidade alvo de bolas"));
    ball_target.update_property(&[gtk::accessible::Property::Label("Meta de bolas")]);

    let potion_kind = item_menu(&assets, &POTIONS, &POTION_SPRITES);
    potion_kind.set_tooltip_text(Some("Tipo de poção para manter em estoque"));
    potion_kind.set_size_request(104, -1);
    let potion_target = gtk::SpinButton::with_range(0.0, 100_000.0, 1.0);
    potion_target.set_digits(0);
    potion_target.set_width_chars(6);
    potion_target.set_tooltip_text(Some("Quantidade alvo de poções"));
    potion_target.update_property(&[gtk::accessible::Property::Label("Meta de poções")]);

    let enabled = gtk::ToggleButton::with_label("AUTO");
    enabled.set_tooltip_text(Some(
        "Verifica o estoque no intervalo definido e compra o que faltar para atingir as metas.",
    ));
    let inspect = gtk::Button::with_label("CHECAR");
    inspect.add_css_class("hub-check");
    inspect.set_tooltip_text(Some("Verificar o estoque agora, sem comprar"));
    let extensions = gtk::Button::from_icon_name("application-x-addon-symbolic");
    extensions.set_tooltip_text(Some("Abrir extensões do Chrome"));
    extensions.set_visible(false);

    let status = gtk::Label::new(None);
    status.add_css_class("hub-status");
    status.set_halign(gtk::Align::Start);
    status.set_ellipsize(gtk::pango::EllipsizeMode::End);
    status.set_max_width_chars(38);
    let error = gtk::Label::new(None);
    error.set_halign(gtk::Align::Start);
    error.add_css_class("error");
    error.set_ellipsize(gtk::pango::EllipsizeMode::End);
    error.set_max_width_chars(28);

    let toolbar = Rc::new(Toolbar {
        dir: dir.to_path_buf(),
        account: Cell::new(1),
        syncing: Cell::new(false),
        hours: hours.clone(),
        ball_kind: ball_kind.clone(),
        ball_target: ball_target.clone(),
        potion_kind: potion_kind.clone(),
        potion_target: potion_target.clone(),
        enabled: enabled.clone(),
        extensions: extensions.clone(),
        status: status.clone(),
        error: error.clone(),
    });
    let profiles = AccountPicker::new(&toolbar);

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    row.add_css_class("hub-controls");
    row.append(&clock);
    row.append(&steppers(&hours));
    row.append(&ball_kind);
    row.append(&steppers(&ball_target));
    row.append(&potion_kind);
    row.append(&steppers(&potion_target));
    row.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    row.append(&enabled);
    row.append(&inspect);
    row.append(&extensions);
    let feedback = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    feedback.append(&status);
    feedback.append(&error);
    let bar = gtk::CenterBox::new();
    bar.set_margin_start(8);
    bar.set_margin_end(8);
    bar.set_margin_top(4);
    bar.set_margin_bottom(4);
    bar.set_start_widget(Some(&feedback));
    bar.set_center_widget(Some(&row));
    bar.set_end_widget(Some(&profiles.button));

    let window = gtk::ApplicationWindow::new(app);
    window.set_title(Some("PokéAFK Hub"));
    window.set_decorated(false);
    window.add_css_class("hub-toolbar");
    window.set_child(Some(&nevoa_surface(&bar)));
    window.init_layer_shell();
    window.set_namespace(Some("pokeafk-hub-toolbar"));
    window.set_layer(Layer::Top);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Left, true);
    window.set_anchor(Edge::Right, true);
    window.set_keyboard_mode(KeyboardMode::OnDemand);
    window.auto_exclusive_zone_enable();

    let hours_toolbar = toolbar.clone();
    hours.connect_value_changed(move |spin| {
        if !hours_toolbar.syncing.get() {
            let value = spin.value_as_int().clamp(1, 168) as u32;
            hours_toolbar.save(|control| control.prefs.hours = value);
        }
    });

    let ball_toolbar = toolbar.clone();
    ball_kind.connect_selected_notify(move |choice| {
        if !ball_toolbar.syncing.get() && choice.selected() < BALLS.len() as u32 {
            let value = choice.selected();
            ball_toolbar.save(|control| control.prefs.ball_kind = value);
        }
    });

    let ball_target_toolbar = toolbar.clone();
    ball_target.connect_value_changed(move |spin| {
        if !ball_target_toolbar.syncing.get() {
            let value = spin.value_as_int().clamp(0, 100_000) as u32;
            ball_target_toolbar.save(|control| control.prefs.ball_target = value);
        }
    });

    let potion_toolbar = toolbar.clone();
    potion_kind.connect_selected_notify(move |choice| {
        if !potion_toolbar.syncing.get() && choice.selected() < POTIONS.len() as u32 {
            let value = choice.selected();
            potion_toolbar.save(|control| control.prefs.potion_kind = value);
        }
    });

    let potion_target_toolbar = toolbar.clone();
    potion_target.connect_value_changed(move |spin| {
        if !potion_target_toolbar.syncing.get() {
            let value = spin.value_as_int().clamp(0, 100_000) as u32;
            potion_target_toolbar.save(|control| control.prefs.potion_target = value);
        }
    });

    let enabled_toolbar = toolbar.clone();
    enabled.connect_toggled(move |button| {
        if !enabled_toolbar.syncing.get() {
            let value = button.is_active();
            enabled_toolbar.save(|control| control.enabled = value);
        }
    });

    let inspect_toolbar = toolbar.clone();
    inspect.connect_clicked(move |_| {
        inspect_toolbar.save(|control| control.inspect = control.inspect.saturating_add(1));
    });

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

    toolbar.populate();
    let sidebar = build_sidebar(app, &bar);
    window.present();
    sidebar.present();
    let refresh_toolbar = toolbar.clone();
    gtk::glib::timeout_add_seconds_local(2, move || {
        refresh_toolbar.refresh_status();
        profiles.refresh(&refresh_toolbar);
        gtk::glib::ControlFlow::Continue
    });
}

#[cfg(test)]
mod tests {
    use super::{nevoa_texture, toolbar_space};

    #[test]
    fn nevoa_keeps_dark_gaps_and_lights_up_at_the_edges() {
        for (width, height) in [(160, 56), (48, 220)] {
            let mut image = nevoa_texture(width, height).unwrap();
            let stride = image.stride() as usize;
            let data = image.data().unwrap();
            let color = |x: usize, y: usize| {
                let offset = y * stride + x * 4;
                u32::from_ne_bytes(data[offset..offset + 4].try_into().unwrap()) & 0xffffff
            };
            assert_eq!(color(3, 3), 0x060511);
            assert!(
                (0..width as usize).any(|x| (0..height as usize).any(|y| color(x, y) & 0xff > 50))
            );
        }
    }

    #[test]
    fn reserves_toolbar_space_proportional_to_the_compact_sidebar() {
        assert_eq!(toolbar_space([2376, 1287]), 26);
        assert_eq!(toolbar_space([1800, 1000]), 26);
    }
}
