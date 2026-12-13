#[test]
#[ignore = "isolated GTK with an ephemeral account"]
fn idleterino_direct_dashboard_five_rows() {
    gtk::init().unwrap();
    let _drain = DrainWebKit;
    let css = gtk::CssProvider::new();
    css.load_from_data(STYLE);
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let dir = std::env::temp_dir().join(format!("pk-dashboard-{}/automacao", std::process::id()));
    crate::private_dir(&dir).unwrap();
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), Some(&dir));
    page.enable_media(&dir);
    page.fixture_account_session(1, webkit6::NetworkSession::new_ephemeral());
    let size = |key, default| std::env::var(key).ok().and_then(|s|s.parse().ok()).unwrap_or(default);
    let width = size("FIXTURE_LOGIN_WIDTH",1024);
    let height = size("FIXTURE_LOGIN_HEIGHT",820);
    let window = gtk::Window::builder().default_width(width).default_height(height).child(&page.root).build();
    window.present();
    fixture_wait("dashboard mapped", &||page.root.is_mapped() && page.root.width()>0 && window.is_active());
    page.fixture_auto_mark_confirmed(1);
    page.set_auto_scope(1, Some(("Demo", "test-ui")));
    page.points_viewer("tester");
    let names = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "um_canal_com_nome_grande"];
    let urls = names.map(|n| format!("https://www.twitch.tv/{n}"));
    let viewers = [(urls[0].clone(),327), (urls[1].clone(),1_205)].into_iter().collect();
    let day = gtk::glib::DateTime::now_local().unwrap().format("%F").unwrap().to_string();
    let t = rewards::now();
    let ready = [names[0], names[6]];
    {
        let mut accounts = page.program.borrow_mut();
        let account = &mut accounts[0];
        let at = std::time::Instant::now();
        for slug in names {
            account.partners.insert(slug.into());
            let live = account.channels.entry(slug.into()).or_default();
            live.balance = Some(if ready.contains(&slug) { 300 } else { 299 });
            live.balance_at = Some(at);
            live.replace_offers(vec![program::Offer {
                package: program::Package { kind: program::Kind::Xp, hours: 1 },
                title: "pokeAFK +10% XP · 1h".into(),
                cost: 300,
                available: true,
            }], at);
        }
        let saved = &mut account.saved;
        saved.daily.insert(day, names.iter().enumerate().map(|(i, n)| {
            (n.to_string(), program::Day{ earned:10*(i+1) as u64, spent:40, chests:1, ..Default::default() })
        }).collect());
        saved.ledger.entries = names.iter().enumerate().map(|(i,n)| rewards::Entry{
            time: t-(7-i as u64)*120,
            package:program::Package { kind: program::KINDS[i%3],hours:1 },
            source:Some((n.to_string(),40)),
        }).collect();
        saved.serial += 1;
    }
    page.update_catalog(&urls,&[],&viewers,true);
    page.tabs[1].emit_clicked();
    page.refresh_dashboard();
    fixture_quiet(350);
    let capture = |name: &str| {
        if let Some(dest)=std::env::var_os("FIXTURE_CAPTURE_DIR") {
            let file = std::path::PathBuf::from(dest).join(format!("dashboard-{name}.png"));
            assert!(std::process::Command::new("/usr/bin/grim").arg(file).status().unwrap().success());
        }
    };
    let outer = page.root.child().unwrap().downcast::<gtk::ScrolledWindow>().unwrap();
    let no_bars = |v: &gtk::ScrolledWindow| {
        assert_eq!(v.vscrollbar_policy(), gtk::PolicyType::External);
        assert!(!v.vscrollbar().is_mapped() && !v.hscrollbar().is_mapped());
    };
    no_bars(&outer);
    no_bars(&page.list_scroll);
    assert!(page.input.tooltip_text().unwrap().contains("vírgula"));
    assert!(page.channel_tools.refresh.is_sensitive());
    let button = twitch_action(&page.list, "Remover alpha");
    let samples = [
        ("channels", button.clone()),
        ("pin", twitch_action(&page.list, "Fixar alpha")),
        ("skip", twitch_action(&page.list, "Pular alpha")),
        ("link", twitch_action(&button.parent().unwrap().parent().unwrap(), "Abrir no canal oficial")),
    ];
    for (name, action) in samples {
        action.set_state_flags(gtk::StateFlags::PRELIGHT, false);
        fixture_quiet(170);
        capture(name);
        assert!(action.child().unwrap().color().green() < 0.3);
        action.unset_state_flags(gtk::StateFlags::PRELIGHT);
    }
    let bounds = |w:&gtk::Widget| w.compute_bounds(&page.root).unwrap();
    eprintln!("DASHBOARD window={}x{} inner={}x{} outer_width={}/{}",window.width(),window.height(),
        page.root.width(),page.root.height(),outer.hadjustment().page_size(),outer.hadjustment().upper());
    let center = page.chat.root.width();
    let video = page.player.root.width();
    eprintln!("TWITCH_SIZE chat={center} video={video} directory={} search={} restore={}", page.list.width(),page.channel_tools.search.width(),page.channel_tools.restore.width());
    assert!(center as f64 > 1.75 * video as f64);
    for slug in names {
        let trash = twitch_action(&page.list, &format!("Remover {slug}"));
        let row = trash.parent().unwrap().parent().unwrap();
        let link = twitch_action(&row,"Abrir no canal oficial");
        let a = bounds(link.upcast_ref());
        let b = bounds(trash.upcast_ref());
        eprintln!("ROW {slug} link={a:?} trash={b:?}");
        assert_eq!((a.width(),a.height()),(24.,24.));
        assert_eq!((b.width(),b.height()),(24.,24.));
        assert_eq!(a.x(),b.x());
        assert!(a.y()<b.y());
        for action in ["Fixar", "Pular"] {
            let control=twitch_action(&row,&format!("{action} {slug}"));
            let r=bounds(control.upcast_ref());
            assert_eq!((r.width(),r.height()),(24.,24.));
            assert_eq!(b.y(),r.y());
        }
    }
    page.channel_tools.search.set_text("alp");
    fixture_quiet(100);
    assert!(!twitch_action(&page.list,"Remover beta").is_mapped());
    assert!(button.is_mapped());
    page.channel_tools.search.set_text("");
    fixture_quiet(90);
    assert!(twitch_action(&page.list,"Remover beta").is_mapped());
    assert!(outer.hadjustment().upper()<=outer.hadjustment().page_size()+1.);
    let vertical = outer.vadjustment();
    vertical.set_value(vertical.upper());
    fixture_quiet(240);
    capture("tables");
    let [a,b]=&page.dashboard.scrolls;
    no_bars(a);
    no_bars(b);
    let rects = [a,b].map(|s| bounds(&s.parent().unwrap().parent().unwrap()));
    let [l,r]=rects;
    let [left,right] = [a,b].map(|s|s.vadjustment());
    eprintln!("TABLES {l:?} {r:?} left={}/{} right={}/{}",left.page_size(),left.upper(),right.page_size(),right.upper());
    assert_eq!((l.width(),l.height()),(r.width(),r.height()));
    for value in [&left, &right] {
        assert_eq!(value.page_size(),5.*33.);
        assert_eq!(value.upper(),7.*33.);
    }
    fn widgets(root: &gtk::Widget) -> impl Iterator<Item = gtk::Widget> {
        let mut pending = vec![root.clone()];
        std::iter::from_fn(move || {
            let w = pending.pop()?;
            pending.extend(std::iter::successors(w.first_child(), |c| c.next_sibling()));
            Some(w)
        })
    }
    assert!(!widgets(page.dashboard.root.upcast_ref()).any(|w| {
        w.has_css_class("tw-manual")
            || w.downcast_ref::<gtk::Label>().is_some_and(|l| l.text() == "Ajustes manuais")
    }));
    let heading_x = |title: &str| {
        let heading = widgets(page.dashboard.root.upcast_ref()).find(|w| {
            w.has_css_class("tw-heading")
                && w.downcast_ref::<gtk::Label>().is_some_and(|l| l.text() == title)
        }).unwrap();
        bounds(&heading).x()
    };
    let name_x = heading_x("Canal");
    let store_x = heading_x("Loja");
    let gains_x = heading_x("Ganhos de hoje");
    let next_x = heading_x("Próximo bônus");
    let mut expected = std::collections::BTreeSet::from(names);
    for row in widgets(a.upcast_ref()).filter(|w| w.has_css_class("tw-data-row")) {
        let cell = |class: &str| widgets(&row).find(|w| w.has_css_class(class)).unwrap();
        let slug = cell("tw-origin").downcast::<gtk::Label>().unwrap().text();
        assert!(expected.remove(slug.as_str()), "Canal inesperado ou repetido: {slug}");
        let next = cell("tw-next").downcast::<gtk::Label>().unwrap();
        let available = ready.contains(&slug.as_str());
        assert_eq!(next.text() == "Disponível", available, "{slug}");
        let shop = cell("tw-shop");
        assert_eq!(shop.is_mapped(), available, "Loja · {slug}");
        let slot = bounds(&shop.parent().unwrap());
        assert_eq!(bounds(&cell("tw-origin")).x(), name_x, "Canal · {slug}");
        assert_eq!(slot.x(), store_x, "Loja · {slug}");
        eprintln!("BONUS_COLUMNS {slug} name={name_x} gains={} next={} store={store_x} ready={available}",
            bounds(&cell("tw-gains")).x(),bounds(next.upcast_ref()).x());
        assert_eq!(bounds(&cell("tw-gains")).x(), gains_x, "Ganhos de hoje · {slug}");
        assert_eq!(bounds(next.upcast_ref()).x(), next_x, "Próximo bônus · {slug}");
    }
    assert!(expected.is_empty(), "Canais ausentes: {expected:?}");
    // A balance crossing the shop threshold must not move this row's columns.
    let get_alpha = || widgets(a.upcast_ref()).find(|w| {
        w.has_css_class("tw-origin") && w.downcast_ref::<gtk::Label>().is_some_and(|l| l.text() == "alpha")
    }).unwrap();
    let original = get_alpha();
    for value in [299, 300] {
        page.program.borrow_mut()[0].channels.get_mut("alpha").unwrap().balance = Some(value);
        page.refresh_dashboard();
        fixture_quiet(100);
        let name = get_alpha();
        assert_eq!(name, original);
        let line = name.parent().unwrap().parent().unwrap();
        let cell = |class: &str| widgets(&line).find(|w| w.has_css_class(class)).unwrap();
        let shop = cell("tw-shop");
        assert_eq!(shop.is_mapped(), value == 300);
        assert_eq!(bounds(&name).x(), name_x);
        assert_eq!(bounds(&cell("tw-gains")).x(), gains_x);
        assert_eq!(bounds(&cell("tw-next")).x(), next_x);
        assert_eq!(bounds(&shop.parent().unwrap()).x(), store_x);
    }
    assert!(a.emit_by_name::<bool>("scroll-child",&[&gtk::ScrollType::PageForward,&false]));
    fixture_quiet(280);
    assert_eq!(left.value(),left.upper()-left.page_size());
    assert_eq!(right.value(),0.);
    page.refresh_dashboard();
    fixture_quiet(120);
    assert_eq!(left.value(),66.);
    assert!(b.emit_by_name::<bool>("scroll-child",&[&gtk::ScrollType::PageForward,&false]));
    fixture_quiet(280);
    assert_eq!(right.value(),66.);
    assert!(a.emit_by_name::<bool>("scroll-child",&[&gtk::ScrollType::PageBackward,&false]));
    fixture_wait("left scroll returned", &|| left.value() == 0.);
    assert_eq!((left.value(),right.value()),(0.,66.));
    capture("scrolled");
    // A partner leaving invalidates shop callbacks but preserves both scroll offsets.
    assert!(a.emit_by_name::<bool>("scroll-child",&[&gtk::ScrollType::PageForward,&false]));
    fixture_quiet(260);
    assert_eq!((left.value(),right.value()),(66.,66.));
    page.program.borrow_mut()[0].owner = Rc::new(());
    page.refresh_dashboard();
    fixture_quiet(120);
    assert_eq!((left.value(),right.value()),(66.,66.));

    // The scroll fixture advanced the serial in memory only. Start from the file's revision.
    let load = || program::Account::load(&dir, 1, "Demo", "test-ui", "tester").unwrap();
    let mut account = load();
    account.saved = program::Saved { serial: account.saved.serial, ..Default::default() };
    account.partners = ["alpha".into(), "beta".into()].into();
    let today = gtk::glib::DateTime::now_local().unwrap().format("%F").unwrap().to_string();
    account.saved.daily.entry(today).or_default().insert(
        "beta".into(), program::Day { spent: 900, ..Default::default() },
    );
    assert!(account.save());
    page.program.borrow_mut()[0] = account;
    let check_debits = |alpha_count: usize| {
        page.refresh_dashboard();
        fixture_quiet(150);
        assert!(b.is_mapped());
        let mut counts = [0; 2];
        for row in widgets(b.upcast_ref()).filter(|w| w.is_mapped() && w.has_css_class("tw-data-row")) {
            let labels: Vec<_> = widgets(&row).filter(|w| w.is_mapped())
                .filter_map(|w| w.downcast::<gtk::Label>().ok()).map(|l| l.text()).collect();
            let (index, cost) = labels.iter().find_map(|s| match s.as_str() {
                "alpha" => Some((0, "450 pts")),
                "beta" => Some((1, "900 pts")),
                _ => None,
            }).unwrap_or_else(|| panic!("Canal ausente: {labels:?}"));
            assert!(labels.iter().any(|s| s.strip_suffix(cost).is_some_and(|prefix|
                !prefix.ends_with(|c: char| c.is_ascii_digit()))), "{labels:?}");
            counts[index] += 1;
        }
        assert_eq!(counts, [alpha_count, 1]);
        assert_eq!(page.rewards.sends.get(), 0);
    };
    check_debits(0);
    capture("debits-legacy");
    for (balance, count) in [(1500, 0), (1050, 1), (1050, 1)] {
        page.track_points(1, "alpha", balance);
        check_debits(count);
    }
    page.track_points(1, "alpha", 600);
    page.program.borrow_mut()[0].saved = load().saved;
    check_debits(2);
    page.track_points(1, "alpha", 600);
    check_debits(2);
    capture("debits");
    let restored = load();
    assert_eq!(restored.today("alpha").unwrap().spent, 900);
    assert_eq!(restored.today("beta").unwrap().spent, 900);
    assert!(restored.saved.ledger.entries.is_empty());
    let week = report::Report::week(&restored, rewards::now()).unwrap();
    assert_eq!(week.sums.spent, 1800);
    assert_eq!(week.hours, [0; 3]);

    page.select_account(2);
    page.refresh_dashboard();
    fixture_quiet(200);
    assert!(!a.is_mapped() && !b.is_mapped());
    assert_eq!((left.value(),right.value()),(0.,0.));
    assert_eq!(page.rewards.sends.get(),0);
    eprintln!("DASHBOARD five full rows on each side, independent scroll, no stale account, no purchases");
    window.close();
}
