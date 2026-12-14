use super::*;

fn paint(ms: u64) {
    let event_loop = glib::MainLoop::new(None, false);
    let quit = event_loop.clone();
    glib::timeout_add_local_once(Duration::from_millis(ms), move || quit.quit());
    event_loop.run();
}

fn capture(root: &gtk::Widget, width: i32, phase: &str) -> bool {
    eprintln!(
        "SKELETON {phase} requested={width} allocated={}x{}",
        root.width(),
        root.height()
    );
    let Some(dir) = std::env::var_os("FIXTURE_CAPTURE_DIR") else {
        return true;
    };
    let path = std::path::PathBuf::from(dir).join(format!("skeleton-{width}-{phase}.png"));
    // The compositor can still be displaying its previous surface on first paint.
    let window = root.parent().and_downcast::<gtk::Window>().unwrap();
    let snapshot = gtk::Snapshot::new();
    window.snapshot_child(root, &snapshot);
    window
        .renderer()
        .unwrap()
        .render_texture(&snapshot.to_node().expect("painted page"), None)
        .save_to_png(path)
        .is_ok()
}

fn check_scrollers(root: &gtk::Widget, phase: &str) {
    let mut widgets = vec![root.clone()];
    let mut scrollers = Vec::new();
    while let Some(widget) = widgets.pop() {
        if !widget.is_mapped() {
            continue;
        }
        let mut next = widget.first_child();
        while let Some(child) = next {
            next = child.next_sibling();
            widgets.push(child);
        }
        if let Ok(scroll) = widget.downcast::<gtk::ScrolledWindow>() {
            assert!(
                matches!(
                    scroll.vscrollbar_policy(),
                    gtk::PolicyType::External | gtk::PolicyType::Never
                ),
                "{phase}: vertical policy {scroll:?}"
            );
            assert!(!scroll.vscrollbar().is_mapped(), "{phase}: idle {scroll:?}");
            let hovered = scroll.state_flags().contains(gtk::StateFlags::PRELIGHT);
            scroll.set_state_flags(gtk::StateFlags::PRELIGHT, false);
            scrollers.push((scroll, hovered));
        }
    }
    assert!(
        scrollers.len() >= 2,
        "{phase}: expected page and child scrollers"
    );
    paint(35);
    for (scroll, hovered) in scrollers {
        assert!(scroll.state_flags().contains(gtk::StateFlags::PRELIGHT), "{phase}: hover lost {scroll:?}");
        let adj = scroll.vadjustment();
        let start = adj.value();
        let end = adj.upper() - adj.page_size();
        if end > adj.lower() {
            let target = if start < end {
                (start + 8.0).min(end)
            } else {
                adj.lower()
            };
            adj.set_value(target);
            assert_ne!(adj.value(), start, "{phase}: scrolling {scroll:?}");
            adj.set_value(start);
            assert_eq!(adj.value(), start, "{phase}: restore {scroll:?}");
        }
        assert!(!scroll.vscrollbar().is_mapped(), "{phase}: hover {scroll:?}");
        if !hovered {
            scroll.unset_state_flags(gtk::StateFlags::PRELIGHT);
        }
    }
}

fn find(root: &gtk::Widget, class: &str) -> Option<gtk::Widget> {
    if root.has_css_class(class) {
        return Some(root.clone());
    }
    let mut next = root.first_child();
    while let Some(child) = next {
        next = child.next_sibling();
        if let Some(found) = find(&child, class) {
            return Some(found);
        }
    }
    None
}

fn visible_covers(root: &gtk::Widget) -> usize {
    let mut count = usize::from(root.is_mapped() && root.has_css_class("hub-skeleton"));
    let mut next = root.first_child();
    while let Some(child) = next {
        count += visible_covers(&child);
        next = child.next_sibling();
    }
    count
}

#[test]
#[ignore = "isolated GTK display, no account or provider"]
fn skeleton_first_paint_to_ready_geometry() {
    gtk::init().unwrap();
    let css = gtk::CssProvider::new();
    css.load_from_data(crate::chrome_lives::STYLE);
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let settings = gtk::Settings::default().unwrap();
    let animations = settings.is_gtk_enable_animations();
    let dir = std::env::temp_dir().join(format!("hub-layout-{}", glib::uuid_string_random()));
    crate::private_dir(&dir).unwrap();
    for (width, motion) in [
        (1280, true),
        (390, false),
        (800, false),
        (1024, false),
        (1440, true),
        (1920, true),
        (2376, true),
    ] {
        settings.set_gtk_enable_animations(motion);
        let account = Rc::new(Cell::new(1));
        let picker = gtk::ListBox::new();
        let row = gtk::ListBoxRow::new();
        picker.append(&row);
        let summary = crate::chrome_summary::build_with_picker(
            &dir,
            account.clone(),
            Rc::new(|_| {}),
            Rc::new(|| {}),
            None,
            Some(&picker),
        );
        let window = gtk::Window::builder()
            .default_width(width)
            .default_height(if width == 2376 { 1287 } else { 820 })
            .decorated(false)
            .child(&summary)
            .build();
        let targets = [
            "resumo-account",
            "resumo-metric",
            "resumo-ledger",
            "resumo-stat",
            "resumo-sales",
        ]
        .map(|class| find(summary.upcast_ref(), class).unwrap());
        let geometry = {
            let summary = summary.clone();
            move || {
                targets
                    .each_ref()
                    .map(|w| w.compute_bounds(&summary).unwrap())
            }
        };
        window.present();
        let clock = window.surface().unwrap().frame_clock();
        let first_paint = glib::MainLoop::new(None, false);
        let initial = Rc::new(Cell::new(None));
        let observer = clock.connect_after_paint({
            let first_paint = first_paint.clone();
            let initial = initial.clone();
            let geometry = geometry.clone();
            move |_| {
                initial.set(Some(geometry()));
                first_paint.quit();
            }
        });
        let quit = first_paint.clone();
        let deadline = glib::timeout_add_local_once(Duration::from_secs(3), move || quit.quit());
        first_paint.run();
        clock.disconnect(observer);
        let first = initial.get().expect("first paint timeout");
        deadline.remove();
        assert!(capture(summary.upcast_ref(), width, "resumo-first"));
        check_scrollers(summary.upcast_ref(), "resumo-first");
        paint(650);
        assert_eq!(first, geometry(), "Resumo {width}");
        assert!(!summary.has_css_class("hub-measuring"));
        assert!(capture(summary.upcast_ref(), width, "resumo-ready"));
        check_scrollers(summary.upcast_ref(), "resumo-ready");
        let first_account = find(summary.upcast_ref(), "resumo-account").unwrap();
        assert!(first_account.has_css_class("selected"));
        summary.set_visible(false);
        account.set(2);
        picker.emit_by_name::<()>("row-activated", &[&row]);
        assert!(first_account.has_css_class("selected"), "hidden picker must not refresh");
        summary.set_visible(true);
        paint(60);
        assert!(!first_account.has_css_class("selected"), "refresh on return");
        account.set(1);
        picker.emit_by_name::<()>("row-activated", &[&row]);
        assert!(first_account.has_css_class("selected"), "visible picker");
        let lives =
            crate::chrome_lives::build(account, Rc::new(|_, _, _| panic!("external action")), None);
        lives.prepare_width(window.width());
        window.set_child(Some(&lives.root));
        paint(100);
        let directory = find(lives.root.upcast_ref(), "lives-directory").unwrap();
        let cover = find(&directory, "hub-skeleton").unwrap();
        let panels = find(lives.root.upcast_ref(), "lives-panels").unwrap();
        let mut targets = vec![panels, directory.clone()];
        if let Some(bar) = find(&directory, "tw-channel-tools") {
            let search = find(&bar, "search").unwrap();
            let restore = find(&bar, "tw-restore").unwrap();
            assert!(search.is_mapped() && restore.is_mapped());
            eprintln!("SKELETON controls width={width} search={} restore={}", search.width(), restore.width());
            if width == 1280 {
                assert!(find(&restore, "tw-restore-label").unwrap().is_mapped());
            }
            let header = find(&directory, "tw-accordion").unwrap();
            let controls = ["tw-channel-refresh", "tw-menu", "tw-chevron"]
                .map(|class| find(&header, class).unwrap());
            let mut right = 0.;
            for control in &controls {
                assert!(control.is_mapped());
                let rect = control.compute_bounds(&header).unwrap();
                assert_eq!((rect.width(), rect.height()), (24., 24.), "{width} {control:?}");
                assert!(rect.x() >= right && rect.x() + rect.width() <= header.width() as f32);
                assert!((rect.y() + 12. - header.height() as f32 / 2.).abs() <= 0.5);
                right = rect.x() + rect.width();
            }
            targets.extend([search, restore, header]);
            targets.extend(controls);
        }
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        if crate::chrome_lives::idleterino::enabled() {
            assert_eq!(targets.len(), 8);
        }
        let bounds = || {
            targets.iter().map(|w| w.compute_bounds(&lives.root).unwrap()).collect::<Vec<_>>()
        };
        let pending = bounds();
        assert!(cover.is_mapped() && !cover.can_target());
        assert!(cover.height() >= 24);
        assert_eq!(
            visible_covers(lives.root.upcast_ref()),
            3,
            "catalog, chat and video"
        );
        assert_eq!(cover.has_css_class("hub-pulse"), motion);
        assert!(find(&directory, "lives-entry").unwrap().is_sensitive());
        assert!(capture(lives.root.upcast_ref(), width, "lives-pending"));
        check_scrollers(lives.root.upcast_ref(), "lives-pending");
        paint(if width == 1280 { 15_500 } else { 450 });
        assert!(cover.is_mapped(), "late catalog");
        assert_eq!(pending, bounds(), "delayed catalog {width}");
        let ready = || {
            lives.update_catalog_with_history(
                &["https://www.twitch.tv/example".into()],
                &[],
                &[("https://www.twitch.tv/example".into(), 1_205)].into(),
                true,
                None,
                None,
            )
        };
        ready();
        if !motion {
            assert!(!cover.get_visible());
        }
        paint(550);
        assert_eq!(pending, bounds(), "Lives {width}");
        assert_eq!(visible_covers(lives.root.upcast_ref()), 0);
        assert!(!cover.get_visible());
        assert!(capture(lives.root.upcast_ref(), width, "lives-ready"));
        check_scrollers(lives.root.upcast_ref(), "lives-ready");
        if let Some(header) = find(&directory, "tw-accordion") {
            let row = find(&directory, "tw-channel").expect("ready Twitch row");
            assert!(find(&row, "lives-official").is_none());
            let [name, points, viewers] = ["lives-name", "tw-points", "lives-viewers"].map(|class| {
                let widget = find(&row, class).unwrap();
                assert!(widget.is_mapped());
                let rect = widget.compute_bounds(&directory).unwrap();
                assert!(rect.x() >= 0. && rect.x() + rect.width() <= directory.width() as f32);
                rect
            });
            assert!(points.x() + points.width() <= viewers.x());
            if lives.root.width() >= 1600 {
                assert!(name.x() + name.width() <= points.x());
                for r in [points, viewers] {
                    assert!((name.y() + name.height() / 2. - r.y() - r.height() / 2.).abs() <= 1.);
                }
            }
            let disclosure = find(&header, "lives-platform")
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap();
            assert!(disclosure.grab_focus());
            disclosure.emit_clicked();
            assert!(find(&directory, "tw-channel").is_none());
            assert_eq!(
                gtk::prelude::GtkWindowExt::focus(&window).as_ref(),
                Some(disclosure.upcast_ref::<gtk::Widget>())
            );
            disclosure.emit_clicked();
            assert!(find(&directory, "tw-channel").is_some());
        }
        ready();
        lives.catalog_pending(true);
        assert!(!cover.get_visible(), "valid catalog refresh");
        lives.select_account(2);
        assert!(cover.get_visible());
        lives.update_catalog_with_history(&[], &[], &Default::default(), true, None, None);
        paint(500);
        assert!(!cover.get_visible(), "empty result");
        lives.select_account(1);
        lives.catalog_pending(false);
        paint(500);
        assert!(!cover.get_visible(), "failed request");
        assert_eq!(visible_covers(lives.root.upcast_ref()), 0);
        lives.root.set_visible(false);
        paint(60);
        lives.root.set_visible(true);
        paint(100);
        assert_eq!(visible_covers(lives.root.upcast_ref()), 0, "return after failure");
        lives.catalog_pending(true);
        assert!(cover.is_mapped(), "real retry");
        lives.catalog_pending(false);
        window.close();
    }
    settings.set_gtk_enable_animations(animations);
    std::fs::remove_dir_all(dir).unwrap();
}
