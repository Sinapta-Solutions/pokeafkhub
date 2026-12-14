#[path = "chrome_skeleton.rs"]
pub(crate) mod skeleton;

use gtk::prelude::*;
use gtk4 as gtk;
use std::{cell::RefCell, rc::Rc, time::Duration};

pub(crate) const TOAST_STYLE: &str = "
.hub-error-toast { color: #18191c; }
.hub-error-toast label { font: 600 13px sans-serif; color: #18191c; }
.hub-error-toast .hub-toast-title { font-weight: 800; }
.hub-error-toast button { padding: 0; min-width: 24px; min-height: 24px;
    border: 0; border-radius: 0; background: none; box-shadow: none; color: #18191c; }
.hub-error-toast button:hover { background: #18191c24; }
.hub-error-toast button.hub-toast-action { padding: 4px 8px; min-height: 30px;
    border-radius: 3px; background: #18191c; color: #fff; font: 700 12px sans-serif; }
.hub-error-toast button.hub-toast-action label { color: #fff; }
.hub-error-toast button.hub-toast-action:hover { background: #363a42; }
.hub-error-toast button.hub-toast-action:focus-visible { outline: 2px solid #fff; outline-offset: -2px; }
";

#[derive(Clone)]
pub(crate) struct ErrorToast {
    pub(crate) root: gtk::Overlay,
    title: gtk::Label,
    detail: gtk::Label,
    action: gtk::Button,
    action_callback: Rc<RefCell<Option<Box<dyn FnOnce()>>>>,
    timer: Rc<RefCell<Option<gtk::glib::SourceId>>>,
}

impl ErrorToast {
    pub(crate) fn new() -> Self {
        let root = gtk::Overlay::builder()
            .halign(gtk::Align::Start)
            .valign(gtk::Align::End)
            .margin_start(12)
            .margin_bottom(12)
            .visible(false)
            .build();
        root.add_css_class("hub-error-toast");
        let plate = gtk::DrawingArea::new();
        plate.set_can_target(false);
        plate.set_draw_func(|widget, cr, width, height| {
            let (w, h) = (f64::from(width), f64::from(height));
            if widget.parent().is_some_and(|parent| parent.has_css_class("neutral")) {
                cr.set_source_rgb(0.96, 0.96, 0.96);
            } else {
                cr.set_source_rgb(1.0, 67.0 / 255.0, 197.0 / 255.0);
            }
            cr.move_to(12.0, 0.0);
            for (x, y) in [(w, 0.0), (w, h - 12.0), (w - 12.0, h), (0.0, h), (0.0, 12.0)] {
                cr.line_to(x, y);
            }
            cr.close_path();
            let _ = cr.fill();
        });
        root.set_child(Some(&plate));
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 9);
        row.set_margin_start(11);
        row.set_margin_end(11);
        row.set_margin_top(9);
        row.set_margin_bottom(12);
        let icon = gtk::DrawingArea::new();
        icon.set_content_width(30);
        icon.set_content_height(30);
        icon.set_valign(gtk::Align::Center);
        icon.set_can_target(false);
        icon.set_draw_func(|widget, cr, width, height| {
            cr.scale(f64::from(width) / 20.0, f64::from(height) / 20.0);
            cr.set_source_rgb(0.094, 0.098, 0.11);
            cr.set_line_width(1.8);
            cr.move_to(6.0, 2.0);
            for (x, y) in [(14.0, 2.0), (18.0, 6.0), (18.0, 14.0), (14.0, 18.0),
                (6.0, 18.0), (2.0, 14.0), (2.0, 6.0)] {
                cr.line_to(x, y);
            }
            cr.close_path();
            let neutral = widget.parent().and_then(|row| row.parent())
                .is_some_and(|parent| parent.has_css_class("neutral"));
            let (dot, start, end) = if neutral { (6.0, 9.0, 15.0) } else { (14.0, 5.5, 11.5) };
            cr.move_to(10.0, start);
            cr.line_to(10.0, end);
            cr.move_to(10.0, dot);
            cr.line_to(10.0, dot + 1.5);
            let _ = cr.stroke();
        });
        row.append(&icon);
        let copy = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .accessible_role(gtk::AccessibleRole::Alert)
            .build();
        let title = note("");
        title.add_css_class("hub-toast-title");
        let detail = note("");
        for label in [&title, &detail] {
            label.set_wrap(false);
            label.set_single_line_mode(true);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        }
        copy.append(&title);
        copy.append(&detail);
        let action = gtk::Button::with_label("");
        action.add_css_class("hub-toast-action");
        action.set_halign(gtk::Align::Start);
        action.set_valign(gtk::Align::Start);
        action.set_visible(false);
        copy.append(&action);
        row.append(&copy);
        let close = gtk::Button::from_icon_name("window-close-symbolic");
        close.set_valign(gtk::Align::Start);
        close.set_tooltip_text(Some("Fechar aviso"));
        close.update_property(&[gtk::accessible::Property::Label("Fechar aviso")]);
        row.append(&close);
        root.add_overlay(&row);
        root.set_measure_overlay(&row, true);
        let labels = [title.clone(), detail.clone()];
        let last_size = RefCell::new((0, [gtk::glib::GString::from(""), gtk::glib::GString::from("")]));
        root.add_tick_callback(move |root, _| {
            let width = root.parent().filter(|parent| parent.is::<gtk::Overlay>())
                .map_or(1440, |parent| parent.width());
            let text = labels.each_ref().map(|label| label.text());
            if *last_size.borrow() == (width, text.clone()) {
                return gtk::glib::ControlFlow::Continue;
            }
            let limit = (width / 3).clamp(260, 368).min(width - 24).max(96) - 94;
            for label in &labels {
                let layout = label.create_pango_layout(Some(&label.text()));
                layout.set_font_description(label.layout().font_description().as_ref());
                let mut size = (f64::from(width) / 96.0).clamp(10.0, 13.0);
                loop {
                    let attrs = gtk::pango::AttrList::new();
                    attrs.insert(gtk::pango::AttrSize::new_size_absolute(
                        (size * f64::from(gtk::pango::SCALE)).round() as i32,
                    ));
                    layout.set_attributes(Some(&attrs));
                    let measured = layout.pixel_size().0;
                    if measured <= limit || size <= 8.0 {
                        label.set_attributes(Some(&attrs));
                        label.set_width_request(measured.min(limit));
                        break;
                    }
                    size = (size * f64::from(limit) / f64::from(measured) - 0.25).max(8.0);
                }
            }
            last_size.replace((width, text));
            gtk::glib::ControlFlow::Continue
        });
        let timer = Rc::new(RefCell::new(None::<gtk::glib::SourceId>));
        let action_callback = Rc::new(RefCell::new(None::<Box<dyn FnOnce()>>));
        action.connect_clicked({
            let root = root.downgrade();
            let action_callback = action_callback.clone();
            let timer = timer.clone();
            move |action| {
                let callback = action_callback.borrow_mut().take();
                action.set_visible(false);
                if let Some(source) = timer.borrow_mut().take() {
                    source.remove();
                }
                if let Some(root) = root.upgrade() {
                    root.set_visible(false);
                }
                if let Some(callback) = callback {
                    callback();
                }
            }
        });
        close.connect_clicked({
            let root = root.downgrade();
            let action = action.clone();
            let action_callback = action_callback.clone();
            let timer = timer.clone();
            move |_| {
                if let Some(source) = timer.borrow_mut().take() {
                    source.remove();
                }
                action.set_visible(false);
                action_callback.borrow_mut().take();
                if let Some(root) = root.upgrade() {
                    root.set_visible(false);
                }
            }
        });
        Self { root, title, detail, action, action_callback, timer }
    }

    pub(crate) fn show(&self, title: &str, detail: &str) {
        self.root.remove_css_class("neutral");
        self.show_message(title, detail);
    }

    pub(crate) fn inform(&self, title: &str) {
        self.root.add_css_class("neutral");
        self.show_message(title, "");
    }

    pub(crate) fn show_action(&self, title: &str, label: &str, callback: impl FnOnce() + 'static) {
        self.show(title, "");
        if let Some(source) = self.timer.borrow_mut().take() {
            source.remove();
        }
        self.action.set_label(label);
        self.action.update_property(&[gtk::accessible::Property::Label(label)]);
        self.action_callback.replace(Some(Box::new(callback)));
        self.action.set_visible(true);
    }

    fn show_message(&self, title: &str, detail: &str) {
        self.clear_action();
        if let Some(source) = self.timer.borrow_mut().take() {
            source.remove();
        }
        self.title.set_text(title);
        self.detail.set_text(detail);
        self.detail.set_visible(!detail.is_empty());
        self.root.first_child().unwrap().queue_draw();
        self.root.last_child().unwrap().first_child().unwrap().queue_draw();
        self.root.set_visible(true);
        let root = self.root.downgrade();
        let action = self.action.clone();
        let action_callback = self.action_callback.clone();
        let timer = self.timer.clone();
        self.timer.replace(Some(gtk::glib::timeout_add_local_once(Duration::from_secs(6), move || {
            timer.borrow_mut().take();
            action.set_visible(false);
            action_callback.borrow_mut().take();
            if let Some(root) = root.upgrade() {
                root.set_visible(false);
            }
        })));
    }

    pub(crate) fn clear_action(&self) {
        if self.action.is_visible() {
            self.root.set_visible(false);
        }
        self.action.set_visible(false);
        self.action.set_label("");
        self.action.update_property(&[gtk::accessible::Property::Label("")]);
        self.action_callback.borrow_mut().take();
    }

    pub(crate) fn hide(&self) {
        self.clear_action();
        if let Some(source) = self.timer.borrow_mut().take() {
            source.remove();
        }
        self.root.set_visible(false);
    }

    #[cfg(test)]
    pub(crate) fn action_button(&self) -> gtk::Button {
        self.action.clone()
    }
}

pub(crate) fn content_inset(width: i32) -> i32 {
    match width {
        ..620 => 10,
        620..1200 => 16,
        _ => 22 + (width - 1600).max(0) / 2,
    }
}

pub(crate) fn heading(title: &str) -> gtk::Label {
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
