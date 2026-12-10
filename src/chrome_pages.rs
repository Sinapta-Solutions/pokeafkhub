use gtk::prelude::*;
use gtk4 as gtk;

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
