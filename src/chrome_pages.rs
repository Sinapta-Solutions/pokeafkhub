#[cfg(feature = "dev-logs")]
use crate::chrome_activity::{self, Activity};
use gtk::prelude::*;
use gtk4 as gtk;
#[cfg(feature = "dev-logs")]
use std::{cell::RefCell, path::Path};

fn heading(title: &str) -> gtk::Label {
    let title = gtk::Label::new(Some(title));
    title.add_css_class("hub-page-title");
    title.set_xalign(0.0);
    title.set_hexpand(true);
    title
}

pub(crate) fn frame(title: &str) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 16);
    root.add_css_class("hub-page-frame");
    root.append(&heading(title));
    root
}

pub(crate) fn note(value: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(value));
    label.add_css_class("hub-page-note");
    label.set_xalign(0.0);
    label.set_wrap(true);
    label
}

#[cfg(feature = "dev-logs")]
pub(crate) struct ActivityPanel {
    pub root: gtk::Box,
    list: gtk::Box,
    last: RefCell<Vec<Activity>>,
    empty: gtk::Label,
}

#[cfg(feature = "dev-logs")]
impl ActivityPanel {
    pub(crate) fn new(title: &str, close: Option<&gtk::Button>) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 18);
        root.add_css_class("hub-page-frame");
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        header.append(&heading(title));
        if let Some(close) = close {
            header.append(close);
        }
        root.append(&header);

        let empty = note("Nenhuma atividade registrada.");
        root.append(&empty);
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        list.add_css_class("hub-event-list");
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_vexpand(true);
        scroll.set_child(Some(&list));
        root.append(&scroll);
        Self {
            root,
            list,
            last: RefCell::new(Vec::new()),
            empty,
        }
    }

    pub(crate) fn refresh(&self, events: &[Activity]) {
        self.empty.set_visible(events.is_empty());
        self.empty.set_text("Nenhuma atividade registrada.");
        if self.last.borrow().as_slice() == events {
            return;
        }
        self.clear();
        for event in events.iter().rev() {
            self.list.append(&event_row(event));
        }
        *self.last.borrow_mut() = events.to_vec();
    }

    pub(crate) fn error(&self, error: &std::io::Error) {
        self.clear();
        self.empty
            .set_text(&format!("Falha ao ler o registro. {error}"));
        self.empty.set_visible(true);
    }

    fn clear(&self) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        self.last.borrow_mut().clear();
    }
}

#[cfg(feature = "dev-logs")]
fn event_row(event: &Activity) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Vertical, 6);
    row.add_css_class("hub-event-row");
    let meta = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    let timestamp = i64::try_from(event.at_ms / 1_000)
        .ok()
        .and_then(|seconds| gtk::glib::DateTime::from_unix_local(seconds).ok())
        .and_then(|date| date.format("%d/%m · %H:%M:%S").ok())
        .map(|date| date.to_string())
        .unwrap_or_else(|| "—".into());
    let account = event
        .account
        .map_or_else(|| "Geral".into(), |account| format!("Conta {account}"));
    let (severity, class) = match event.level.as_str() {
        "sucesso" => ("SUCESSO", "success"),
        "aviso" => ("AVISO", "warning"),
        "erro" => ("ERRO", "failure"),
        _ => ("INFO", "info"),
    };
    for value in [&timestamp, &account] {
        let label = gtk::Label::new(Some(value));
        label.add_css_class("hub-event-meta");
        meta.append(&label);
    }
    let level = gtk::Label::new(Some(severity));
    level.add_css_class("hub-event-level");
    level.add_css_class(class);
    meta.append(&level);
    let title = note(&event.event);
    title.add_css_class("hub-event-title");
    let message = note(&event.message);
    row.append(&meta);
    row.append(&title);
    row.append(&message);
    row
}

#[cfg(feature = "dev-logs")]
pub(crate) fn refresh_activity(dir: &Path, panel: &ActivityPanel) {
    match chrome_activity::recent(dir) {
        Ok(events) => panel.refresh(&events),
        Err(error) => panel.error(&error),
    }
}
