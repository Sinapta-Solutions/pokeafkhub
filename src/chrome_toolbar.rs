#[cfg(feature = "dev-logs")]
use crate::chrome_log::ActivityPanel;
use crate::chrome_pages;
use crate::chrome_restock::{Status, load_status, valid_avatar};
use crate::chrome_update::{self, DOWNLOAD, DownloadProgress, MAX_NOTES, ReleaseNotes};
use gtk::{cairo, prelude::*};
use gtk4 as gtk;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use serde::de::DeserializeOwned;
#[cfg(feature = "dev-logs")]
use std::time::SystemTime;
use std::{
    cell::{Cell, RefCell},
    fs::{File, OpenOptions},
    io::Read,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

const TOOLBAR_SPACING: i32 = 48;
const TOOLBAR_CSS: &str = "
    @define-color visor_menu #202228;
    @define-color visor_raised #2b2e34;
    @define-color visor_edge #50545d;
    @define-color visor_stroke #090a0c;
    @define-color visor_accent #c9ff47;

    .hub-update {
        background-color: #2a3726;
        color: #eff0f2;
        border-bottom: 1px solid #698747;
        padding: 4px 10px;
        font-size: 13px;
        font-weight: 700;
    }
    .hub-update-icon { color: @visor_accent; }
    .hub-update button {
        background: @visor_accent;
        color: #18200a;
        border: 1px solid @visor_accent;
        border-radius: 0;
        box-shadow: none;
        min-height: 26px;
        font-size: 12px;
        font-weight: 700;
        padding: 0 9px;
    }
    .hub-update button:hover { background: #e0ff9c; }
    .hub-update button:disabled {
        background: @visor_raised;
        border-color: @visor_edge;
        color: #c3c8cf;
    }
    .hub-update button:focus-visible {
        outline: 1px solid #eff0f2;
        outline-offset: 2px;
    }
    .hub-update-progress trough, .hub-update-progress progress {
        border: 0;
        border-radius: 0;
        min-height: 8px;
        min-width: 2px;
    }
    .hub-update-progress trough {
        background: repeating-linear-gradient(to right, @visor_edge 0px, @visor_edge 10px,
            @visor_menu 10px, @visor_menu 13px);
    }
    .hub-update-progress progress {
        background: repeating-linear-gradient(to right, @visor_accent 0px, @visor_accent 10px,
            @visor_menu 10px, @visor_menu 13px);
    }
    .hub-update-progress text { color: #d8dbe0; }
    .hub-update-notes > contents {
        border-radius: 0;
        background-color: @visor_menu;
        color: #eff0f2;
        border: 1px solid @visor_edge;
        border-top: 2px solid @visor_accent;
        padding: 10px 12px;
    }
    .hub-update-notes-title { color: @visor_accent; font-weight: 700; }
    .hub-update-notes-item { border-top: 1px solid @visor_edge; padding-top: 6px; }
    .hub-update-notes-item-title { font-weight: 700; }
    .hub-update-notes-summary { color: #d8dbe0; }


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
    .hub-nav button.nav-tab {
        background: transparent;
        border: 0;
        border-radius: 0;
        box-shadow: none;
    }
    .hub-nav button.nav-tab:hover { background: #363a42; }
    .hub-nav button.nav-tab:focus-visible { outline: 1px solid @visor_accent; }
    .hub-compact-brand .hub-nav .nav-tab { padding: 0 10px; }
    .hub-nav .nav-tab + .nav-tab { border-left: 1px solid #2e3137; }
    .hub-nav .current-page { background-color: #1d1f24; color: @visor_accent; }
    .hub-nav button.current-page { background-color: #1d1f24; }
    .hub-extensions {
        background: @visor_raised;
        color: #eff0f2;
        border: 1px solid @visor_stroke;
        padding: 0 8px;
        min-height: 34px;
        box-shadow: none;
    }
    .hub-extensions:hover { background: #363a42; }
    .hub-log-button {
        background: #202228;
        color: #eff0f2;
        border: 1px solid @visor_edge;
        border-radius: 2px;
        box-shadow: none;
        padding: 0 12px;
        min-height: 34px;
        font-size: 13px;
        font-weight: 700;
    }
    .hub-log-button:hover, .hub-log-button:checked { color: @visor_accent; border-color: @visor_accent; }
    .hub-log-button image { -gtk-icon-size: 16px; }
    .hub-page, .hub-log-panel { background: #1d1f24; color: #eff0f2; font-family: 'Tektur', sans-serif; }
    .hub-log-panel { background: @visor_menu; border-left: 1px solid @visor_edge; }
    .hub-page-frame { padding: 24px 28px; }
    .hub-page-title { color: #eff0f2; font-size: 30px; font-weight: 700; }
    .hub-page-note { color: #c4c9d1; font-size: 14px; }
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

pub fn run(dir: &Path, mapped: Option<PathBuf>) -> Result<(), String> {
    gtk::glib::set_application_name("PokéHUB");
    let app = gtk::Application::new(
        Some("io.pokeafk.hub.toolbar"),
        gtk::gio::ApplicationFlags::NON_UNIQUE,
    );
    let dir = dir.to_path_buf();
    app.connect_activate(move |app| build(app, &dir, mapped.as_deref()));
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
    const WIDTH: i32 = 216;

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
        viewport.set_min_content_width(Self::WIDTH);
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
    account: Rc<Cell<u8>>,
    status: gtk::Box,
    status_state: gtk::Label,
    status_detail: StatusDetail,
    status_time: gtk::Label,
    error: gtk::Label,
}

impl Toolbar {
    fn refresh_status(&self) {
        let status = load_status(&self.dir, self.account.get());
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
        let next = [status.next, status.purchase_next, status.sale_next]
            .into_iter()
            .flatten()
            .min()
            .and_then(|time| i64::try_from(time).ok())
            .and_then(|time| gtk::glib::DateTime::from_unix_local(time).ok())
            .and_then(|time| time.format("%H:%M").ok());
        self.status_time.set_text(next.as_deref().unwrap_or("—"));

        let mut summary = state.to_owned();
        if !message.is_empty() {
            summary.push_str(" · ");
            summary.push_str(message);
        }
        if let Some(time) = next {
            summary.push_str(" · Próx. ");
            summary.push_str(time.as_str());
        } else {
            summary.push_str(" · Sem rodada agendada");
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
            eprintln!("Marca do PokéHUB: {error}");
            return gtk::Label::new(Some("PokéHUB")).upcast();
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
    image.update_property(&[gtk::accessible::Property::Label("PokéHUB")]);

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
                Err(error) => eprintln!("Escala da marca do PokéHUB: {error}"),
            }
            *size = pixels;
        }
        context.scale(
            f64::from(width) / f64::from(pixbuf.width()),
            f64::from(height) / f64::from(pixbuf.height()),
        );
        context.set_source_pixbuf(pixbuf, 0.0, 0.0);
        if let Err(error) = context.paint() {
            eprintln!("Desenho da marca do PokéHUB: {error}");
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

fn fit_toolbar(
    bar: &gtk::CenterBox,
    brand: &gtk::Stack,
    detail: &gtk::ScrolledWindow,
    monitor: &gtk::gdk::Monitor,
) {
    let viewport = monitor.geometry();
    let extra = toolbar_space([viewport.width(), viewport.height()]);
    bar.set_height_request(44 + extra);
    bar.remove_css_class("hub-compact-brand");
    brand.set_visible_child_name("assinatura");
    detail.set_min_content_width(StatusDetail::WIDTH);
    let (minimum_width, _, _, _) = bar.measure(gtk::Orientation::Horizontal, -1);
    if minimum_width > viewport.width() {
        brand.set_visible_child_name("orbita");
        bar.add_css_class("hub-compact-brand");
        let (compact_width, _, _, _) = bar.measure(gtk::Orientation::Horizontal, -1);
        let overflow = (compact_width - viewport.width()).max(0);
        detail.set_min_content_width((StatusDetail::WIDTH - overflow).max(72));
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

fn page_surface(
    app: &gtk::Application,
    name: &str,
    left: bool,
    layer: Layer,
) -> gtk::ApplicationWindow {
    let window = gtk::ApplicationWindow::new(app);
    window.set_decorated(false);
    window.init_layer_shell();
    window.set_namespace(Some(name));
    window.set_layer(layer);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Bottom, true);
    window.set_anchor(Edge::Left, left);
    window.set_anchor(Edge::Right, true);
    window.set_keyboard_mode(KeyboardMode::OnDemand);
    window.set_exclusive_zone(0);
    window
}

struct PageInput {
    windows: Vec<gtk::ApplicationWindow>,
    pointer: File,
    overlay: File,
    held: Cell<bool>,
    pending_frames: Cell<Option<u8>>,
}

#[cfg(feature = "dev-logs")]
struct DevLog {
    window: gtk::ApplicationWindow,
    button: gtk::ToggleButton,
    panel: Rc<ActivityPanel>,
    revision: Rc<Cell<Option<(u64, SystemTime)>>>,
}

#[cfg(feature = "dev-logs")]
impl DevLog {
    fn new(app: &gtk::Application, dir: &Path) -> Self {
        let window = page_surface(app, "pokeafk-hub-log", false, Layer::Overlay);
        window.add_css_class("hub-log-panel");
        let close = gtk::Button::from_icon_name("window-close-symbolic");
        close.add_css_class("hub-log-button");
        close.set_tooltip_text(Some("Fechar log"));
        let panel = ActivityPanel::new(&close);
        window.set_child(Some(&panel.root));

        let button = gtk::ToggleButton::new();
        button.add_css_class("hub-log-button");
        button.set_cursor_from_name(Some("pointer"));
        button.set_tooltip_text(Some("Abrir log de atividade"));
        let label = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        label.append(&gtk::Image::from_icon_name("document-open-recent-symbolic"));
        label.append(&gtk::Label::new(Some("Log")));
        button.set_child(Some(&label));

        let log = Self {
            window,
            button,
            panel,
            revision: Rc::new(Cell::new(None)),
        };
        let activity_dir = dir.to_path_buf();
        let refresh_panel = log.panel.clone();
        let revision = log.revision.clone();
        let show_window = log.window.clone();
        log.button.connect_toggled(move |button| {
            if button.is_active() {
                let latest = crate::chrome_activity::log_revision(&activity_dir);
                refresh_panel.refresh(&activity_dir);
                revision.set(latest);
            }
            show_window.set_visible(button.is_active());
        });
        let dismiss_log = log.button.clone();
        close.connect_clicked(move |_| dismiss_log.set_active(false));
        log
    }

    fn connect_escape(
        &self,
        window: &gtk::ApplicationWindow,
        page_window: &gtk::ApplicationWindow,
    ) {
        for surface in [window, page_window, &self.window] {
            let keys = gtk::EventControllerKey::new();
            let dismiss_log = self.button.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape && dismiss_log.is_active() {
                    dismiss_log.set_active(false);
                    gtk::glib::Propagation::Stop
                } else {
                    gtk::glib::Propagation::Proceed
                }
            });
            surface.add_controller(keys);
        }
    }

    fn refresh_if_changed(&self, dir: &Path) {
        if !self.button.is_active() {
            return;
        }
        let latest = crate::chrome_activity::log_revision(dir);
        if latest != self.revision.get() {
            self.panel.refresh(dir);
            self.revision.set(latest);
        }
    }
}

impl PageInput {
    fn watch(dir: &Path, windows: Vec<gtk::ApplicationWindow>) -> std::io::Result<()> {
        let pointer = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(dir.join("ponteiro.lock"))?;
        let gate = Rc::new(Self {
            windows,
            pointer,
            overlay: crate::chrome_dashboard::overlay_access(dir)?,
            held: Cell::new(false),
            pending_frames: Cell::new(None),
        });
        for (index, window) in gate.windows.iter().enumerate() {
            let input = Rc::downgrade(&gate);
            window.connect_map(move |window| {
                if let Some(gate) = input.upgrade()
                    && let Some(surface) = window.surface()
                {
                    let empty = cairo::Region::create();
                    let region =
                        (!gate.held.get() || gate.pending_frames.get().is_some()).then_some(&empty);
                    surface.set_input_region(region);
                    surface.queue_render();
                }
            });
            let gate = Rc::downgrade(&gate);
            window.connect_realize(move |window| {
                let Some(gate) = gate.upgrade() else { return };
                let Some(surface) = window.surface() else {
                    return;
                };
                if !gate.held.get() || gate.pending_frames.get().is_some() {
                    surface.set_input_region(Some(&cairo::Region::create()));
                }
                let gate = Rc::downgrade(&gate);
                surface.frame_clock().connect_after_paint(move |_| {
                    if let Some(gate) = gate.upgrade() {
                        gate.pending_frames.set(
                            gate.pending_frames
                                .get()
                                .map(|pending| pending & !(1 << index)),
                        );
                    }
                });
            });
        }
        gtk::glib::timeout_add_local(Duration::from_millis(30), move || {
            if !gate.windows[0]
                .application()
                .is_some_and(|app| !app.windows().is_empty())
            {
                return gtk::glib::ControlFlow::Break;
            }
            gate.update();
            gtk::glib::ControlFlow::Continue
        });
        Ok(())
    }

    fn update(&self) {
        let mapped = self
            .windows
            .iter()
            .enumerate()
            .fold(0, |mask, (index, window)| {
                if window.is_mapped() {
                    mask | (1 << index)
                } else {
                    mask
                }
            });
        if self.held.get() && (self.pending_frames.get().is_some() || mapped == 0) {
            let pending = self.pending_frames.get().unwrap_or(0) & mapped;
            self.pending_frames.set(Some(pending));
            if pending == 0 {
                gtk::prelude::WidgetExt::display(&self.windows[0]).sync();
                match self.overlay.unlock() {
                    Ok(()) => {
                        self.held.set(false);
                        self.pending_frames.set(None);
                    }
                    Err(error) => eprintln!("Entrada das páginas do Hub: {error}"),
                }
            }
            return;
        }
        if mapped == 0 {
            return;
        }

        let pointer_busy = match self.pointer.try_lock_shared() {
            Ok(()) => {
                if let Err(error) = self.pointer.unlock() {
                    eprintln!("Ponteiro do Hub: {error}");
                    return;
                }
                false
            }
            Err(std::fs::TryLockError::WouldBlock) => true,
            Err(std::fs::TryLockError::Error(error)) => {
                eprintln!("Ponteiro do Hub: {error}");
                return;
            }
        };
        if pointer_busy && self.held.get() {
            // Keep the painted page. Only yield pointer input during a validated game click.
            self.pending_frames.set(Some(mapped));
            let empty = cairo::Region::create();
            for window in &self.windows {
                if window.is_mapped()
                    && let Some(surface) = window.surface()
                {
                    surface.set_input_region(Some(&empty));
                    surface.queue_render();
                }
            }
            // The shared lock is released after all mapped surface commits have been painted.
        } else if !pointer_busy && !self.held.get() {
            match self.overlay.try_lock_shared() {
                Ok(()) => {
                    self.held.set(true);
                    for window in &self.windows {
                        if let Some(surface) = window.surface() {
                            surface.set_input_region(None);
                            surface.queue_render();
                        }
                    }
                }
                Err(std::fs::TryLockError::WouldBlock) => {}
                Err(std::fs::TryLockError::Error(error)) => {
                    eprintln!("Entrada das páginas do Hub: {error}")
                }
            }
        }
    }
}

impl DownloadProgress {
    fn percent(&self) -> Option<u8> {
        self.total_bytes.filter(|&total| total > 0).map(|total| {
            (u128::from(self.received_bytes.min(total)) * 100 / u128::from(total)) as u8
        })
    }
}

fn read_update_json<T: DeserializeOwned>(path: &Path, limit: usize) -> Option<T> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > limit {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

fn release_text(text: &str, limit: usize) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = clean.chars().filter(|c| !c.is_control());
    let mut text: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        text.push('…');
    }
    text
}

fn read_update_offer(dir: &Path) -> Option<String> {
    let mut id = String::new();
    File::open(dir.join(chrome_update::OFFER))
        .ok()?
        .take(65)
        .read_to_string(&mut id)
        .ok()?;
    chrome_update::valid_id(&id).then_some(id)
}

fn read_release_notes(dir: &Path, id: &str) -> Option<ReleaseNotes> {
    if !chrome_update::valid_id(id) {
        return None;
    }
    let mut notes: ReleaseNotes =
        read_update_json(&dir.join(chrome_update::notes_filename(id)), MAX_NOTES)?;
    notes.version = release_text(&notes.version, 24);
    notes.title = release_text(&notes.title, 58);
    notes.items.truncate(4);
    notes.items.retain_mut(|item| {
        item.title = release_text(&item.title, 48);
        item.summary = release_text(&item.summary, 130);
        !item.title.is_empty() && !item.summary.is_empty()
    });
    (!notes.version.is_empty() && !notes.title.is_empty() && !notes.items.is_empty())
        .then_some(notes)
}

fn set_release_notes(panel: &gtk::Box, notes: Option<ReleaseNotes>) {
    while let Some(child) = panel.first_child() {
        panel.remove(&child);
    }
    let Some(notes) = notes else { return };
    let label = |text: &str, style| {
        let label = gtk::Label::builder()
            .label(text)
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .max_width_chars(38)
            .build();
        label.add_css_class(style);
        label
    };
    panel.append(&label(
        &format!("{} · {}", notes.title, notes.version),
        "hub-update-notes-title",
    ));
    for item in notes.items {
        let row = gtk::Box::new(gtk::Orientation::Vertical, 2);
        row.add_css_class("hub-update-notes-item");
        row.append(&label(&item.title, "hub-update-notes-item-title"));
        row.append(&label(&item.summary, "hub-update-notes-summary"));
        panel.append(&row);
    }
}

fn update_notice(dir: &Path, error: &gtk::Label) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    content.add_css_class("hub-update");
    content.set_visible(false);

    let icon = gtk::Image::from_icon_name("go-bottom-symbolic");
    icon.add_css_class("hub-update-icon");
    icon.set_pixel_size(18);
    let message = gtk::Label::new(Some("Atualização pronta"));
    message.set_xalign(0.0);
    message.set_hexpand(true);
    message.set_wrap(true);
    message.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    let button = gtk::Button::with_label("Atualizar e reiniciar");
    button.set_cursor_from_name(Some("pointer"));
    let progress = gtk::ProgressBar::new();
    progress.add_css_class("hub-update-progress");
    progress.set_width_request(140);
    progress.set_valign(gtk::Align::Center);
    progress.set_pulse_step(0.13);
    progress.set_visible(false);
    content.append(&icon);
    content.append(&message);
    content.append(&progress);
    content.append(&button);

    let notes = gtk::Box::new(gtk::Orientation::Vertical, 6);
    notes.set_width_request(280);
    let popover = gtk::Popover::new();
    popover.add_css_class("hub-update-notes");
    popover.set_position(gtk::PositionType::Bottom);
    popover.set_has_arrow(false);
    popover.set_autohide(false);
    popover.set_focusable(false);
    popover.set_child(Some(&notes));
    popover.set_parent(&button);
    popover.connect_map(|popover| {
        if let Some(surface) = popover.surface() {
            surface.set_input_region(Some(&cairo::Region::create()));
        }
    });
    let weak_popover = popover.downgrade();
    button.connect_destroy(move |_| {
        if let Some(popover) = weak_popover.upgrade() {
            popover.unparent();
        }
    });

    let hover = gtk::EventControllerMotion::new();
    button.add_controller(hover.clone());
    let sync_notes = Rc::new({
        let button = button.downgrade();
        let hover = hover.downgrade();
        let notes = notes.downgrade();
        let popover = popover.downgrade();
        move || {
            if let (Some(button), Some(hover), Some(notes), Some(popover)) = (
                button.upgrade(),
                hover.upgrade(),
                notes.upgrade(),
                popover.upgrade(),
            ) {
                let show = notes.first_child().is_some()
                    && button.is_mapped()
                    && button.is_sensitive()
                    && (button.has_focus() || hover.contains_pointer());
                if show && !popover.is_visible() {
                    popover.popup();
                } else if !show && popover.is_visible() {
                    popover.popdown();
                }
            }
        }
    });
    hover.connect_contains_pointer_notify({
        let sync_notes = sync_notes.clone();
        move |_| sync_notes()
    });
    button.connect_has_focus_notify({
        let sync_notes = sync_notes.clone();
        move |_| sync_notes()
    });
    button.connect_sensitive_notify({
        let sync_notes = sync_notes.clone();
        move |_| sync_notes()
    });

    let id = Rc::new(RefCell::new(None::<String>));
    let request_dir = dir.to_path_buf();
    let selected = id.clone();
    let feedback = error.clone();
    let waiting = message.clone();
    button.connect_clicked(move |button| {
        if let Some(id) = selected.borrow().as_deref() {
            match chrome_update::request(&request_dir, id) {
                Ok(()) => {
                    button.set_sensitive(false);
                    waiting.set_text("Aguardando operações em andamento…");
                }
                Err(error) => {
                    feedback.set_text(crate::chrome_activity::shown_error(
                        &request_dir,
                        None,
                        "atualizador.solicitacao",
                        "Falha ao solicitar a atualização.",
                    ));
                    feedback.set_tooltip_text(Some(&error.to_string()));
                }
            }
        }
    });

    let dir = dir.to_path_buf();
    let notice = content.downgrade();
    let feedback = error.clone();
    let mut last_error = None;
    gtk::glib::timeout_add_local(Duration::from_millis(250), move || {
        let Some(notice) = notice.upgrade() else {
            return gtk::glib::ControlFlow::Break;
        };
        let offer = read_update_offer(&dir);
        let download = if offer.is_none() {
            read_update_json::<DownloadProgress>(&dir.join(DOWNLOAD), 512)
        } else {
            None
        };
        if *id.borrow() != offer {
            set_release_notes(
                &notes,
                offer.as_deref().and_then(|id| read_release_notes(&dir, id)),
            );
            id.replace(offer.clone());
        }
        let requested = dir.join(chrome_update::REQUEST).exists();
        let restarting = dir.join(chrome_update::RESTARTING).exists();
        let error = std::fs::read_to_string(dir.join(chrome_update::ERROR)).ok();
        if error != last_error {
            if let Some(text) = error.as_deref() {
                feedback.set_text(text);
                feedback.set_tooltip_text(Some(text));
            } else if last_error.as_deref() == Some(feedback.text().as_str()) {
                feedback.set_text("");
                feedback.set_tooltip_text(None);
            }
            last_error = error;
        }
        message.set_text(if offer.is_some() && restarting {
            "Reiniciando o Hub…"
        } else if offer.is_some() && requested {
            "Aguardando operações em andamento…"
        } else if download.is_some() {
            "Baixando atualização"
        } else {
            "Atualização pronta"
        });
        button.set_visible(offer.is_some());
        button.set_sensitive(!requested && !restarting);
        let downloading = download.is_some();
        progress.set_visible(downloading);
        if let Some(download) = download {
            let percent = download.percent();
            progress.set_show_text(percent.is_some());
            if let Some(percent) = percent {
                progress.set_text(Some(&format!("{percent}%")));
                progress.set_fraction(f64::from(percent) / 100.0);
            } else {
                progress.pulse();
            }
        }
        notice.set_visible(offer.is_some() || downloading);
        sync_notes();
        gtk::glib::ControlFlow::Continue
    });
    content
}

fn build(app: &gtk::Application, dir: &Path, mapped: Option<&Path>) {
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
        account: Rc::new(Cell::new(1)),
        status: status.clone(),
        status_state,
        status_detail,
        status_time,
        error: error.clone(),
    });
    let profiles = AccountPicker::new(&toolbar);

    let page_window = page_surface(app, "pokeafk-hub-page", true, Layer::Top);
    page_window.add_css_class("hub-page");
    let pages = gtk::Stack::new();
    page_window.set_child(Some(&pages));

    #[cfg(feature = "dev-logs")]
    let log = DevLog::new(app, dir);
    let alerts = chrome_pages::frame("Alertas");
    alerts.append(&chrome_pages::note(
        "Avisos e eventos do jogo aparecerão aqui.",
    ));
    pages.add_named(&alerts, Some("alertas"));

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.add_css_class("hub-nav");
    row.set_halign(gtk::Align::Center);
    row.set_valign(gtk::Align::Fill);
    let nav = [
        ("resumo", "RESUMO"),
        ("jogo", "JOGO"),
        ("lives", "LIVES"),
        ("alertas", "ALERTAS"),
        ("ajustes", "AJUSTES"),
    ]
    .map(|(route, label)| {
        let button = gtk::Button::with_label(label);
        button.add_css_class("nav-tab");
        button.set_cursor_from_name(Some("pointer"));
        row.append(&button);
        (route, button)
    });
    let show_page: Rc<dyn Fn(&'static str)> = {
        let page_window = page_window.clone();
        let pages = pages.clone();
        let nav = nav.clone();
        Rc::new(move |route| {
            for (name, button) in &nav {
                if *name == route {
                    button.add_css_class("current-page");
                } else {
                    button.remove_css_class("current-page");
                }
            }
            if route == "jogo" {
                page_window.set_visible(false);
            } else {
                pages.set_visible_child_name(route);
                page_window.set_visible(true);
            }
        })
    };
    for (route, button) in &nav {
        let show_page = show_page.clone();
        let route = *route;
        button.connect_clicked(move |_| show_page(route));
    }

    let summary = crate::chrome_summary::build(
        dir,
        toolbar.account.clone(),
        {
            let toolbar = toolbar.clone();
            let profiles = profiles.clone();
            Rc::new(move |account| {
                toolbar.account.set(account);
                toolbar.refresh_status();
                profiles.refresh(&toolbar);
            })
        },
        {
            let show_page = show_page.clone();
            Rc::new(move || show_page("jogo"))
        },
    );
    pages.add_named(&summary, Some("resumo"));
    let lives = chrome_pages::frame("Lives");
    lives.append(&chrome_pages::note("Nenhuma live disponível."));
    pages.add_named(&lives, Some("lives"));
    let settings = chrome_pages::frame("Ajustes");
    let settings_extensions = gtk::Button::with_label("Extensões da conta selecionada");
    settings_extensions.add_css_class("hub-log-button");
    settings_extensions.set_halign(gtk::Align::Start);
    settings.append(&settings_extensions);
    pages.add_named(&settings, Some("ajustes"));
    let connect_extension_settings = |button: &gtk::Button| {
        let toolbar = toolbar.clone();
        let show_page = show_page.clone();
        button.connect_clicked(move |_| {
            match crate::chrome_restock::open_extension_settings(
                &toolbar.dir,
                toolbar.account.get(),
            ) {
                Ok(()) => {
                    toolbar.error.set_text("");
                    show_page("jogo");
                }
                Err(error) => {
                    let message = crate::chrome_activity::shown_error(
                        &toolbar.dir,
                        Some(toolbar.account.get()),
                        "barra.extensoes",
                        "Falha ao abrir extensões",
                    );
                    toolbar.error.set_text(&format!("{message}: {error}"));
                }
            }
        });
    };
    connect_extension_settings(&settings_extensions);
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
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    controls.set_valign(gtk::Align::Center);
    #[cfg(feature = "dev-logs")]
    {
        let extensions = gtk::Button::from_icon_name("application-x-addon-symbolic");
        extensions.add_css_class("hub-extensions");
        extensions.set_cursor_from_name(Some("pointer"));
        extensions.set_tooltip_text(Some("Abrir extensões do Chrome"));
        extensions.update_property(&[gtk::accessible::Property::Label("Abrir extensões do Chrome")]);
        connect_extension_settings(&extensions);
        controls.append(&extensions);
        controls.append(&log.button);
    }
    controls.append(&profiles.button);
    let bar = gtk::CenterBox::new();
    bar.set_margin_start(8);
    bar.set_margin_end(8);
    bar.set_start_widget(Some(&feedback));
    bar.set_center_widget(Some(&row));
    bar.set_end_widget(Some(&controls));

    let window = gtk::ApplicationWindow::new(app);
    window.set_title(Some("PokéHUB"));
    window.set_decorated(false);
    window.set_resizable(false);
    window.add_css_class("hub-toolbar");
    // Reserve uma área única para a navegação e a faixa de atualização.
    let chrome = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let navigation = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::External)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .child(&bar)
        .build();
    chrome.append(&navigation);
    window.set_child(Some(&chrome));
    window.init_layer_shell();
    window.set_namespace(Some("pokeafk-hub-toolbar"));
    window.set_layer(Layer::Top);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Left, true);
    window.set_anchor(Edge::Right, true);
    window.set_keyboard_mode(KeyboardMode::OnDemand);
    window.auto_exclusive_zone_enable();

    #[cfg(feature = "dev-logs")]
    log.connect_escape(&window, &page_window);

    if let Some(path) = mapped.map(Path::to_owned) {
        window.connect_map(move |_| {
            if let Err(error) = std::fs::write(&path, []) {
                eprintln!("Não foi possível confirmar a abertura da barra: {error}");
            }
        });
    }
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
        let detail = &toolbar.status_detail.viewport;
        chrome.set_width_request(monitor.geometry().width());
        fit_toolbar(&bar, &brand, detail, &monitor);
        #[cfg(feature = "dev-logs")]
        log.window
            .set_default_size((monitor.geometry().width() / 2).max(1), -1);
        #[cfg(feature = "dev-logs")]
        let weak_log = log.window.downgrade();
        let bar = bar.downgrade();
        let brand = brand.downgrade();
        let detail = detail.downgrade();
        let chrome = chrome.downgrade();
        monitor.connect_geometry_notify(move |monitor| {
            if let Some(chrome) = chrome.upgrade() {
                chrome.set_width_request(monitor.geometry().width());
            }
            if let (Some(bar), Some(brand), Some(detail)) =
                (bar.upgrade(), brand.upgrade(), detail.upgrade())
            {
                fit_toolbar(&bar, &brand, &detail, monitor);
            }
            #[cfg(feature = "dev-logs")]
            if let Some(log) = weak_log.upgrade() {
                log.set_default_size((monitor.geometry().width() / 2).max(1), -1);
            }
        });
    }

    toolbar.refresh_status();
    show_grid_background(app);
    window.present();
    let input_windows = vec![
        page_window.clone(),
        #[cfg(feature = "dev-logs")]
        log.window.clone(),
    ];
    match PageInput::watch(dir, input_windows) {
        Ok(()) => {
            chrome.append(&update_notice(dir, &error));
            show_page("resumo");
        }
        Err(error) => {
            show_page("jogo");
            for (route, button) in &nav {
                if *route != "jogo" {
                    button.set_sensitive(false);
                }
            }
            #[cfg(feature = "dev-logs")]
            log.button.set_sensitive(false);
            let message = crate::chrome_activity::shown_error(
                &toolbar.dir,
                None,
                "barra.paginas",
                "Falha ao preparar as páginas",
            );
            toolbar.error.set_text(&format!("{message}: {error}"));
        }
    }
    #[cfg(feature = "dev-logs")]
    let activity_dir = dir.to_path_buf();
    gtk::glib::timeout_add_seconds_local(2, move || {
        toolbar.refresh_status();
        profiles.refresh(&toolbar);
        #[cfg(feature = "dev-logs")]
        log.refresh_if_changed(&activity_dir);
        gtk::glib::ControlFlow::Continue
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn download_reports_only_real_percentages() {
        let progress = |received_bytes, total_bytes| DownloadProgress {
            received_bytes,
            total_bytes,
        };
        assert_eq!(progress(123, Some(1000)).percent(), Some(12));
        assert_eq!(progress(124, Some(100)).percent(), Some(100));
        assert_eq!(progress(u64::MAX - 1, Some(u64::MAX)).percent(), Some(99));
        assert_eq!(progress(4, None).percent(), None);
        assert_eq!(progress(0, Some(0)).percent(), None);
    }

    #[test]
    fn notes_are_bounded_plain_text_for_the_offered_package() -> std::io::Result<()> {
        let dir = std::env::temp_dir().join(format!("pokeafk-update-notes-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let id = "a".repeat(64);
        let path = dir.join(format!("update-notes-{id}.json"));
        let item =
            serde_json::json!({ "title": "<b>Ação</b>\nseguinte", "summary": "á".repeat(160) });
        let json = serde_json::json!({ "version": "v0.2.0", "title": "Atualização", "items": vec![item; 6] });
        fs::write(&path, json.to_string())?;
        let notes = read_release_notes(&dir, &id).unwrap();
        assert_eq!(notes.items.len(), 4);
        assert_eq!(notes.items[0].title, "<b>Ação</b> seguinte");
        assert_eq!(notes.items[0].summary.chars().count(), 131);
        assert!(read_release_notes(&dir, &"b".repeat(64)).is_none());
        assert!(read_release_notes(&dir, "../dados").is_none());
        fs::write(dir.join(chrome_update::OFFER), "../dados")?;
        assert!(read_update_offer(&dir).is_none());
        fs::write(dir.join(chrome_update::OFFER), &id)?;
        assert_eq!(read_update_offer(&dir), Some(id.clone()));
        fs::write(&path, " ".repeat(17000) + &json.to_string())?;
        assert!(read_release_notes(&dir, &id).is_none());
        fs::remove_dir_all(dir)
    }

    #[test]
    fn renders_the_brand_at_the_requested_device_size() {
        for (svg, size) in [
            (
                &include_bytes!("../runtime/brand/assinatura.svg")[..],
                (213, 42),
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
