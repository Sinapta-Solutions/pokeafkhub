// Native loading states never participate in measurement or input.
use gtk::{glib, prelude::*};
use gtk4 as gtk;
use std::{cell::Cell, rc::Rc, time::Duration};

pub(crate) const STYLE: &str = include_str!("chrome_skeleton.css");

/// Keep the real text in the layout, including its font metrics and accessible name.
pub(crate) fn first_layout(root: &impl IsA<gtk::Widget>) {
    let root = root.as_ref();
    if root.has_css_class("hub-measuring") {
        return;
    }
    root.add_css_class("hub-measuring");
    root.add_tick_callback(|root, _| {
        if root.width() <= 0 || root.height() <= 0 {
            return glib::ControlFlow::Continue;
        }
        root.remove_css_class("hub-measuring");
        glib::ControlFlow::Break
    });
}

#[derive(Clone, Copy)]
pub(crate) enum Shape {
    Rows,
    Video,
}

#[derive(Clone)]
pub(crate) struct Cover {
    area: gtk::DrawingArea,
    pending: Rc<Cell<bool>>,
    timeout: Rc<Cell<Option<glib::SourceId>>>,
    fade: Rc<Cell<Option<gtk::TickCallbackId>>>,
}

impl Cover {
    pub(crate) fn new(host: &gtk::Overlay, shape: Shape) -> Self {
        let area = gtk::DrawingArea::builder()
            .accessible_role(gtk::AccessibleRole::Presentation)
            .can_target(false)
            .visible(false)
            .build();
        area.add_css_class("hub-skeleton");
        area.set_draw_func(move |area, cr, width, height| {
            let (w, h) = (f64::from(width), f64::from(height));
            let video = matches!(shape, Shape::Video);
            if video {
                cr.set_source_rgb(0.098, 0.110, 0.129);
            } else {
                cr.set_source_rgb(0.157, 0.169, 0.188);
            }
            let _ = cr.paint();
            let alpha = area.color().alpha();
            cr.set_source_rgba(1., 1., 1., f64::from(alpha));
            if video {
                cr.rectangle(10., 10., (w - 20.).max(0.), (h - 56.).max(0.));
            }
            let mut y = if video {
                h - 36.
            } else {
                ((h - 24.) / 2.).clamp(0., 12.)
            };
            for fraction in [0.58, 0.77, 0.43, 0.68, 0.51].into_iter().cycle() {
                if y + 24. > h || w < 65. {
                    break;
                }
                cr.new_sub_path();
                cr.arc(23., y + 12., 12., 0., std::f64::consts::TAU);
                cr.rectangle(45., y + 2., (w - 54.) * fraction, 7.);
                cr.rectangle(45., y + 16., (w - 54.) * 0.32, 5.);
                y += 40.;
            }
            let _ = cr.fill();
        });
        host.add_overlay(&area);
        host.set_clip_overlay(&area, true);
        let fade = Rc::new(Cell::new(None::<gtk::TickCallbackId>));
        area.connect_unmap({
            let fade = fade.clone();
            move |area| {
                if let Some(tick) = fade.take() {
                    tick.remove();
                    area.set_visible(false);
                }
            }
        });
        Self {
            area,
            pending: Rc::default(),
            timeout: Rc::default(),
            fade,
        }
    }

    pub(crate) fn below_headers(&self, list: &gtk::Box) {
        self.area
            .set_margin_top(list.measure(gtk::Orientation::Vertical, -1).1);
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn observe(&self, view: &webkit6::WebView, panel: &gtk::Overlay) {
        use webkit6::prelude::WebViewExt;
        let panel = panel.downgrade();
        let cover = self.clone();
        let owned = Rc::new(Cell::new(false));
        let sync = move |view: &webkit6::WebView| {
            let Some(panel) = panel.upgrade() else { return };
            let mounted = view.parent().as_ref() == Some(panel.upcast_ref()) && view.get_visible();
            if owned.replace(mounted) || mounted {
                cover.set_document(mounted && view.is_loading());
            }
        };
        sync(view);
        view.connect_parent_notify(sync.clone());
        view.connect_visible_notify(sync.clone());
        view.connect_is_loading_notify(sync);
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn set_document(&self, pending: bool) {
        self.show_pending(pending, true);
    }

    #[cfg(all(test, feature = "lives-media", feature = "dev-logs"))]
    pub(crate) fn is_pending(&self) -> bool {
        self.pending.get()
    }

    pub(crate) fn set(&self, pending: bool) {
        self.show_pending(pending, false);
    }

    fn show_pending(&self, pending: bool, document: bool) {
        if self.pending.replace(pending) == pending {
            return;
        }
        if let Some(source) = self.timeout.take() {
            source.remove();
        }
        if let Some(tick) = self.fade.take() {
            tick.remove();
        }
        let animate = self.area.settings().is_gtk_enable_animations();
        if pending {
            self.area.set_opacity(1.);
            self.area.set_visible(true);
            if animate {
                self.area.add_css_class("hub-pulse");
            }
            // Catalogs and thumbnails have their own deadlines. Only a document
            // has a native fallback to reveal if WebKit stops reporting progress.
            if !document {
                return;
            }
            let area = self.area.downgrade();
            let timeout = self.timeout.clone();
            self.timeout.set(Some(glib::timeout_add_local_once(
                Duration::from_secs(15),
                move || {
                    timeout.take();
                    if let Some(area) = area.upgrade() {
                        area.remove_css_class("hub-pulse");
                        area.set_visible(false);
                    }
                },
            )));
        } else {
            self.area.remove_css_class("hub-pulse");
            if !animate || !self.area.is_mapped() {
                self.area.set_visible(false);
                return;
            }
            let start = glib::monotonic_time();
            let fade = self.fade.clone();
            self.fade
                .set(Some(self.area.add_tick_callback(move |area, clock| {
                    let t = if area.settings().is_gtk_enable_animations() {
                        ((clock.frame_time() - start) as f64 / 400_000.).clamp(0., 1.)
                    } else {
                        1.
                    };
                    area.set_opacity(1. - t * t * (3. - 2. * t));
                    if t >= 1. {
                        fade.take();
                        area.set_visible(false);
                        glib::ControlFlow::Break
                    } else {
                        glib::ControlFlow::Continue
                    }
                })));
        }
    }
}

#[cfg(test)]
#[path = "chrome_skeleton_fixture.rs"]
mod fixture;
