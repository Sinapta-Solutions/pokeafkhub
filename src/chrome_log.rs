use crate::chrome_activity::{self, Activity};
use crate::chrome_window_capture;
use gtk::prelude::*;
use gtk4 as gtk;
use std::{
    cell::{Cell, RefCell},
    cmp::Reverse,
    path::Path,
    rc::Rc,
};

const CSS: &str = include_str!("chrome_log.css");
const SCOPES: [(Option<u8>, &str); 5] = [
    (Some(1), "01"),
    (Some(2), "02"),
    (Some(3), "03"),
    (Some(4), "04"),
    (None, "Geral"),
];

pub(crate) struct ActivityPanel {
    pub(crate) root: gtk::Box,
    list: gtk::Box,
    scroll: gtk::ScrolledWindow,
    empty: gtk::Label,
    capture_button: gtk::Button,
    capture_status: gtk::Label,
    capture_active: Cell<bool>,
    scope: Cell<Option<usize>>,
    events: RefCell<Result<Vec<Activity>, String>>,
}

impl ActivityPanel {
    pub(crate) fn new(close: &gtk::Button, dir: &Path) -> Rc<Self> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("hub-log-by-account");
        crate::chrome_summary::fonts::install(&root);
        let provider = gtk::CssProvider::new();
        provider.connect_parsing_error(|_, _, error| eprintln!("Estilo do Log: {error}"));
        provider.load_from_data(CSS);
        gtk::style_context_add_provider_for_display(
            &root.display(),
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );

        let rail = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        rail.add_css_class("hub-log-rail");
        for class in ["hub-log-rail-short", "hub-log-rail-long"] {
            let segment = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            segment.add_css_class(class);
            rail.append(&segment);
        }
        root.append(&rail);

        let heading = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        heading.add_css_class("hub-log-heading");
        let title = label("Log de atividade", "hub-log-title");
        title.set_hexpand(true);
        heading.append(&title);
        heading.append(close);
        root.append(&heading);

        let filters = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        filters.add_css_class("hub-log-filters");
        let origin = label("Origem", "hub-log-origin");
        origin.set_wrap(false);
        filters.append(&origin);
        root.append(&filters);

        let capture = gtk::Box::new(gtk::Orientation::Vertical, 5);
        capture.add_css_class("hub-log-filters");
        let capture_button = gtk::Button::with_label("Capturar janelas por 24 horas");
        capture_button.add_css_class("hub-log-filter");
        capture_button.set_halign(gtk::Align::Start);
        capture_button.set_cursor_from_name(Some("pointer"));
        capture.append(&capture_button);
        let capture_status = label("Selecione uma conta para capturar janelas.", "hub-log-message");
        capture_status.set_wrap(true);
        capture.append(&capture_status);
        root.append(&capture);

        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let empty = label("Nenhuma atividade registrada.", "hub-log-empty");
        let contents = gtk::Box::new(gtk::Orientation::Vertical, 0);
        contents.append(&empty);
        contents.append(&list);
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::External);
        scroll.set_vexpand(true);
        scroll.set_child(Some(&contents));
        root.append(&scroll);

        let panel = Rc::new(Self {
            root,
            list,
            scroll,
            empty,
            capture_button,
            capture_status,
            capture_active: Cell::new(false),
            scope: Cell::new(None),
            events: RefCell::new(Ok(Vec::new())),
        });
        let all = gtk::ToggleButton::with_label("Todas");
        all.set_active(true);
        for (scope, button) in std::iter::once((None, all.clone())).chain(
            SCOPES.iter().enumerate().map(|(index, (number, text))| {
                let button = gtk::ToggleButton::new();
                button.set_child(Some(&gtk::Label::new(Some(text))));
                button.set_group(Some(&all));
                let name = if number.is_some() {
                    format!("Conta {text}")
                } else {
                    (*text).to_owned()
                };
                button.update_property(&[gtk::accessible::Property::Label(&name)]);
                (Some(index), button)
            }),
        ) {
            button.add_css_class("hub-log-filter");
            button.set_cursor_from_name(Some("pointer"));
            let weak = Rc::downgrade(&panel);
            let dir = dir.to_owned();
            button.connect_toggled(move |button| {
                if button.is_active()
                    && let Some(panel) = weak.upgrade()
                {
                    panel.scope.set(scope);
                    panel.render();
                    panel.refresh_capture(&dir);
                    panel.scroll.vadjustment().set_value(0.0);
                }
            });
            filters.append(&button);
        }
        let weak = Rc::downgrade(&panel);
        let capture_dir = dir.to_owned();
        panel.capture_button.connect_clicked(move |_| {
            let Some(panel) = weak.upgrade() else { return; };
            let Some(account) = panel.capture_account() else { return; };
            let action = if panel.capture_active.get() { "stop" } else { "start" };
            let result = chrome_window_capture::control(&capture_dir, account, action);
            panel.render_capture(result);
        });
        panel.refresh_capture(dir);
        panel
    }

    fn capture_account(&self) -> Option<u8> {
        self.scope.get().and_then(|index| SCOPES[index].0)
    }

    pub(crate) fn refresh_capture(&self, dir: &Path) {
        let Some(account) = self.capture_account() else {
            self.capture_button.set_label("Capturar janelas por 24 horas");
            self.capture_button.set_sensitive(false);
            self.capture_status.set_label("Selecione uma conta para capturar janelas.");
            self.capture_status.set_tooltip_text(None);
            return;
        };
        self.render_capture(chrome_window_capture::control(dir, account, "status"));
    }

    fn render_capture(&self, result: std::io::Result<Option<chrome_window_capture::Status>>) {
        self.capture_button.set_sensitive(result.is_ok());
        let active = result.as_ref().ok().and_then(Option::as_ref).is_some_and(|run| run.active);
        self.capture_active.set(active);
        self.capture_button.set_label(if active { "Parar captura de janelas" } else { "Capturar janelas por 24 horas" });
        let (status, file) = match result {
            Ok(Some(run)) => {
                let ms = run.deadline_ms as i64 / 1000;
                let deadline = gtk::glib::DateTime::from_unix_local(ms)
                    .and_then(|time| time.format("%d/%m às %H:%M"))
                    .map(|label| label.to_string()).unwrap_or_default();
                let status = match (run.active, run.last_ms) {
                    (true, None) => format!("Aguardando sinal do jogo. Até {deadline}."),
                    (true, Some(last)) => {
                        let time = gtk::glib::DateTime::from_unix_local(last as i64 / 1000)
                            .and_then(|time| time.format("%H:%M:%S"))
                            .map(|label| label.to_string()).unwrap_or_default();
                        format!("Captura até {deadline}. Último sinal às {time}.")
                    }
                    (false, _) => "Captura encerrada. Registro salvo neste computador.".into(),
                };
                (status, Some(run.file))
            }
            Ok(None) => ("Registro local de painéis e avisos do jogo.".into(), None),
            Err(_) => ("Captura indisponível. Confira o registro local.".into(), None),
        };
        self.capture_status.set_label(&status);
        self.capture_status.set_tooltip_text(file.as_deref().and_then(Path::to_str));
    }

    pub(crate) fn refresh(&self, dir: &Path) {
        let next = chrome_activity::recent(dir)
            .map_err(|error| format!("Falha ao ler o registro. {error}"));
        if *self.events.borrow() != next {
            *self.events.borrow_mut() = next;
            self.render();
        }
    }

    fn render(&self) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        match &*self.events.borrow() {
            Ok(events) => {
                for (scope, group) in groups(events).into_iter().enumerate() {
                    if self.scope.get().is_none_or(|selected| selected == scope)
                        && !group.is_empty()
                    {
                        self.list.append(&lane(scope, group));
                    }
                }
                self.empty.set_text(if self.scope.get().is_some() {
                    "Nenhuma atividade nesta origem."
                } else {
                    "Nenhuma atividade registrada."
                });
            }
            Err(error) => self.empty.set_text(error),
        }
        self.empty.set_visible(self.list.first_child().is_none());
    }
}

fn groups(events: &[Activity]) -> [Vec<&Activity>; 5] {
    let mut groups: [Vec<&Activity>; 5] = std::array::from_fn(|_| Vec::new());
    for event in events.iter().rev() {
        let scope = event
            .account
            .filter(|slot| (1..=4).contains(slot))
            .map_or(4, |slot| usize::from(slot - 1));
        groups[scope].push(event);
    }
    for events in &mut groups {
        events.sort_by_key(|event| Reverse(event.at_ms));
    }
    groups
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    label.add_css_class(class);
    label
}

fn lane(scope: usize, events: Vec<&Activity>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.add_css_class("hub-log-lane");
    let badge = gtk::CenterBox::new();
    badge.set_orientation(gtk::Orientation::Vertical);
    badge.add_css_class("hub-log-account");
    let labels = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let (number, title) = SCOPES[scope];
    if number.is_some() {
        labels.append(&label("Conta", "hub-log-account-label"));
        labels.append(&label(title, "hub-log-account-number"));
    } else {
        labels.append(&label(title, "hub-log-account-label"));
    }
    badge.set_center_widget(Some(&labels));
    row.append(&badge);

    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    list.set_hexpand(true);
    for event in events {
        list.append(&event_row(event));
    }
    row.append(&list);
    row
}

fn event_row(event: &Activity) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Vertical, 2);
    row.add_css_class("hub-log-entry");
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let event_title = label(&event.event, "hub-log-event");
    event_title.set_hexpand(true);
    top.append(&event_title);
    let timestamp = i64::try_from(event.at_ms / 1_000)
        .ok()
        .and_then(|seconds| gtk::glib::DateTime::from_unix_local(seconds).ok())
        .and_then(|date| date.format("%d/%m · %H:%M:%S").ok())
        .unwrap_or_else(|| "—".into());
    let time = label(&timestamp, "hub-log-time");
    time.set_wrap(false);
    top.append(&time);
    row.append(&top);

    let (level, color) = match event.level.as_str() {
        "sucesso" => ("Sucesso", "#c9ff47"),
        "aviso" => ("Aviso", "#ffd082"),
        "erro" => ("Erro", "#ff9da7"),
        _ => ("Info", "#afc1d9"),
    };
    let message = gtk::glib::markup_escape_text(&event.message);
    let detail = label("", "hub-log-message");
    detail.set_markup(&format!(
        "<span foreground=\"{color}\" weight=\"bold\">{level}</span> · {message}"
    ));
    row.append(&detail);
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_by_slot_and_orders_most_recent_first_without_dropping_legacy_entries() {
        let event = |account, at_ms| Activity {
            account,
            at_ms,
            level: "info".into(),
            event: "Hub".into(),
            message: String::new(),
            character: None,
            previous_character: None,
            run_id: None,
        };
        let events = [
            event(Some(2), 33),
            event(None, 20),
            event(Some(2), 12),
            event(Some(9), 25),
            event(Some(1), 40),
        ];
        let result = groups(&events);
        assert_eq!(
            result.map(|group| group.iter().map(|event| event.at_ms).collect::<Vec<_>>()),
            [vec![40], vec![33, 12], vec![], vec![], vec![25, 20]]
        );
    }
}

#[cfg(test)]
mod capture_panel_tests {
    use super::*;

    #[test]
    #[ignore = "requer Wayland isolado"]
    fn capture_panel_selects_account_and_stops_the_same_capture() {
        gtk::init().unwrap();
        let dir = std::env::var_os("POKEHUB_CAPTURE_TEST_DIR").map(std::path::PathBuf::from)
            .expect("diretório descartável do teste");
        let panel = ActivityPanel::new(&gtk::Button::with_label("Fechar"), &dir);
        assert_eq!(panel.scroll.vscrollbar_policy(), gtk::PolicyType::External);
        assert!(!panel.capture_button.is_sensitive());
        let row = panel.root.first_child().unwrap().next_sibling().unwrap().next_sibling().unwrap();
        let first_account = row.first_child().unwrap().next_sibling().unwrap().next_sibling().unwrap()
            .downcast::<gtk::ToggleButton>().unwrap();
        first_account.set_active(true);
        assert_eq!(panel.capture_button.label().unwrap(), "Capturar janelas por 24 horas");
        panel.capture_button.emit_clicked();
        assert_eq!(panel.capture_button.label().unwrap(), "Parar captura de janelas");
        assert!(panel.capture_status.label().starts_with("Aguardando sinal do jogo."));
        assert!(chrome_window_capture::control(&dir, 1, "status").unwrap().unwrap().active);
        assert!(chrome_window_capture::control(&dir, 2, "status").unwrap().is_none());
        let window = gtk::Window::builder().default_width(540).default_height(420).child(&panel.root).build();
        window.present();
        let context = gtk::glib::MainContext::default();
        let stop = std::time::Instant::now() + std::time::Duration::from_millis(450);
        while std::time::Instant::now() < stop {
            while context.pending() { context.iteration(false); }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(panel.capture_button.is_mapped() && panel.capture_status.width() > 100);
        if let Some(path) = std::env::var_os("POKEHUB_CAPTURE_TEST_IMAGE") {
            assert!(std::process::Command::new("grim").arg(path).status().unwrap().success());
        }
        panel.capture_button.emit_clicked();
        assert_eq!(panel.capture_status.label(), "Captura encerrada. Registro salvo neste computador.");
        assert!(!chrome_window_capture::control(&dir, 1, "status").unwrap().unwrap().active);
        window.close();
    }
}
