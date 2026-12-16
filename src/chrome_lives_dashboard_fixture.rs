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
    let size = |key, default| std::env::var(key).ok().and_then(|s|s.parse().ok()).unwrap_or(default);
    let width = size("FIXTURE_LOGIN_WIDTH",1024);
    let height = size("FIXTURE_LOGIN_HEIGHT",820);
    let window = gtk::Window::builder().default_width(width).default_height(height).child(&page.root).build();
    window.present();
    fixture_wait("dashboard mapped", &||page.root.is_mapped() && page.root.width()>0 && window.is_active());
    // No live connections in this layout test, including the empty second slot.
    page.fixture_account_session(1, webkit6::NetworkSession::new_ephemeral());
    page.set_auto_scope(1, Some(("Demo", "test-ui")));
    fixture_verified_twitch(&page, 1, "tester");
    page.points_viewer("tester");
    let names = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "um_canal_com_nome_grande"];
    let urls = names.map(|n| format!("https://www.twitch.tv/{n}"));
    fixture_twitch_feed(&page, 1, &urls);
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
            (n.to_string(), program::Day{ earned:10*(i+1) as u64, chests:1, ..Default::default() })
        }).collect());
        saved.ledger.entries = names.iter().enumerate().map(|(i,n)| {
            let time = t-(7-i as u64)*120;
            let date = gtk::glib::DateTime::from_unix_local(time as i64).unwrap();
            saved.daily.entry(date.format("%F").unwrap().to_string()).or_default()
                .entry(n.to_string()).or_default().spent = 40;
            rewards::Entry {
                time,
                package:program::Package { kind: program::KINDS[i%3],hours:1 },
                source:Some((n.to_string(),40)),
            }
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
    let tools = &page.channel_tools;
    let chevron = widgets(tools.accordion.upcast_ref()).find(|w| w.has_css_class("tw-chevron")).unwrap();
    let gear = page.twitch_menu.first_child().unwrap().downcast::<gtk::Button>().unwrap();
    let button = twitch_action(&page.list, "Remover alpha");
    assert!(!widgets(page.list.upcast_ref()).any(|w| {
        w.has_css_class("lives-official") || w.tooltip_text().as_deref() == Some("Abrir no canal oficial")
    }), "Twitch links belong on the previews");
    let samples = [
        ("channels", button.clone()),
        ("pin", twitch_action(&page.list, "Fixar alpha")),
        ("skip", twitch_action(&page.list, "Pular alpha")),
        ("refresh", tools.refresh.clone()),
        ("gear", gear.clone()),
        ("disclosure", tools.disclosure.clone()),
    ];
    for (name, action) in samples {
        let glyph = if action == tools.disclosure { chevron.clone() } else { action.child().unwrap() };
        action.set_state_flags(gtk::StateFlags::PRELIGHT, false);
        fixture_quiet(170);
        capture(name);
        assert!(glyph.color().green() < 0.3, "{name} hover");
        action.unset_state_flags(gtk::StateFlags::PRELIGHT);
        assert!(action.grab_focus());
        window.set_focus_visible(true);
        fixture_quiet(170);
        assert!(action.has_focus() && glyph.color().green() < 0.3, "{name} keyboard focus");
    }
    let bounds = |w:&gtk::Widget| w.compute_bounds(&page.root).unwrap();
    eprintln!("DASHBOARD window={}x{} inner={}x{} outer_width={}/{}",window.width(),window.height(),
        page.root.width(),page.root.height(),outer.hadjustment().page_size(),outer.hadjustment().upper());
    let center = page.chat.root.width();
    let video = page.player.root.width();
    eprintln!("TWITCH_SIZE chat={center} video={video} directory={} search={} restore={}", page.list.width(),page.channel_tools.search.width(),page.channel_tools.restore.width());
    assert!(center as f64 > 1.75 * video as f64);
    let cy = |r: &gtk::graphene::Rect| r.y() + r.height() / 2.;
    let list = bounds(page.list.upcast_ref());
    let header = bounds(tools.accordion.upcast_ref());
    let arrow = bounds(&chevron);
    let mut right = header.x();
    for control in [tools.refresh.upcast_ref(), gear.upcast_ref(), &chevron] {
        let r = bounds(control);
        assert_eq!((r.width(), r.height()), (24., 24.));
        assert!((cy(&r) - cy(&header)).abs() <= 0.5);
        assert!(r.x() >= right && r.x() + r.width() <= header.x() + header.width());
        right = r.x() + r.width();
    }
    for slug in names {
        let select = page.fixture_existing_stream_button("twitch", slug);
        let row = select.parent().unwrap().parent().unwrap();
        let cell = |class: &str| {
            let w = widgets(&row).find(|w| w.has_css_class(class)).unwrap();
            assert!(w.is_mapped());
            let r = bounds(&w);
            assert!(r.width() > 0. && r.x() >= list.x() && r.x() + r.width() <= list.x() + list.width(),
                "{slug} {class} {r:?} outside {list:?}");
            r
        };
        let name = cell("lives-name");
        let points = cell("tw-points");
        let [pin, skip, trash] = ["Fixar", "Pular", "Remover"].map(|action| {
            let control = twitch_action(&row, &format!("{action} {slug}"));
            let r = bounds(control.upcast_ref());
            assert!(control.is_mapped());
            assert_eq!((r.width(), r.height()), (24., 24.));
            assert!(r.x() >= list.x() && r.x() + r.width() <= list.x() + list.width());
            r
        });
        eprintln!("ROW {slug} name={name:?} points={points:?} pin={pin:?} skip={skip:?} trash={trash:?}");
        assert!(pin.x() + 24. <= skip.x() && skip.x() + 24. <= trash.x());
        assert_eq!((cy(&pin), cy(&skip)), (cy(&trash), cy(&trash)));
        assert_eq!(arrow.x() + arrow.width() / 2., trash.x() + trash.width() / 2.);
        let mut last = points;
        if viewers.contains_key(&format!("https://www.twitch.tv/{slug}")) {
            last = cell("lives-viewers");
            assert!(points.x() + points.width() <= last.x());
            assert!((cy(&points) - cy(&last)).abs() <= 1.);
        }
        if width >= 1440 || page.list.width() >= 280 {
            assert!(name.x() + name.width() <= points.x());
            assert!((cy(&name) - cy(&trash)).abs() <= 1.);
        } else {
            assert!(name.y() + name.height() <= points.y());
        }
        if page.list.width() >= 210 {
            assert!(last.x() + last.width() <= pin.x());
            assert!((cy(&points) - cy(&pin)).abs() <= 1.);
        } else {
            assert!(last.y() + last.height() <= pin.y());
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
    let dashboard = page.dashboard.root.upcast_ref::<gtk::Widget>();
    let metrics = widgets(dashboard).filter(|w| w.has_css_class("tw-metric")).collect::<Vec<_>>();
    assert_eq!(metrics.len(), 4);
    for (title, tone) in [
        ("Tempo com bônus", "tw-xp"), ("Pontos ganhos", "tw-signal"),
        ("Pontos gastos", "tw-capture"), ("Baús", "tw-drop"),
    ] {
        let metric = metrics.iter().find(|m| widgets(m).any(|w| w.has_css_class("tw-metric-title")
            && w.downcast_ref::<gtk::Label>().is_some_and(|l| l.text() == title))).unwrap();
        let strip = bounds(&metric.parent().unwrap());
        let rect = bounds(metric);
        assert!(((rect.y() - strip.y()) * 2. + rect.height() - strip.height()).abs() <= 1.);
        let caption = metric.first_child().unwrap();
        let icon = caption.first_child().unwrap();
        let value = metric.last_child().unwrap();
        assert!(icon.is::<gtk::DrawingArea>() && icon.has_css_class(tone) && !icon.can_target());
        assert_eq!((icon.width(), icon.height()), (14, 14));
        assert!(value.has_css_class("tw-value"));
        assert_eq!(bounds(&icon).x(), bounds(&value).x());
        assert!(bounds(&caption).y() + bounds(&caption).height() <= bounds(&value).y());
    }
    for (scroll, panel, size) in [(a, &l, 16), (b, &r, 19)] {
        let header = scroll.parent().unwrap().prev_sibling().unwrap();
        assert!(header.has_css_class("tw-table-heading"));
        let rect = bounds(&header);
        assert_eq!((rect.x(), rect.width(), rect.height()), (panel.x(), panel.width(), 42.));
        let icon = widgets(&header).find(|w| w.has_css_class("tw-signal")).unwrap();
        assert!(icon.is::<gtk::DrawingArea>() && !icon.can_target());
        assert_eq!((icon.width(), icon.height()), (size, size));
    }
    let rule = widgets(dashboard).find(|w| w.has_css_class("tw-history-rule")).unwrap();
    assert!(rule.width() > 73 && !rule.can_target());
    let total = widgets(dashboard).find(|w| w.has_css_class("tw-today")).unwrap();
    let badge = bounds(&total);
    assert!(badge.x() > gains_x && badge.x() + badge.width() <= next_x);
    if l.width() >= 550. {
        for w in widgets(dashboard).filter(|w| w.has_css_class("tw-heading") || w.has_css_class("tw-today")) {
            let label = w.downcast::<gtk::Label>().unwrap();
            assert!(!label.layout().is_ellipsized(), "{}", label.text());
        }
    }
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
    fixture_wait("left scroll reached end", &|| left.value() == left.upper() - left.page_size());
    assert_eq!(left.value(),left.upper()-left.page_size());
    assert_eq!(right.value(),0.);
    page.refresh_dashboard();
    fixture_quiet(120);
    assert_eq!(left.value(),66.);
    assert!(b.emit_by_name::<bool>("scroll-child",&[&gtk::ScrollType::PageForward,&false]));
    fixture_wait("right scroll reached end", &|| right.value() == 66.);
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

    // A known balance is a baseline, with or without a shop offer.
    {
        let mut accounts = page.program.borrow_mut();
        let account = &mut accounts[0];
        let yesterday = gtk::glib::DateTime::now_local().unwrap().add_days(-1).unwrap();
        account.saved.daily.clear();
        account.saved.daily.entry(yesterday.format("%F").unwrap().to_string()).or_default()
            .insert("alpha".into(), program::Day { earned: 90, ..Default::default() });
        account.channels.get_mut("beta").unwrap().offers.clear();
        account.saved.serial += 1;
    }
    let gains = |slug: &str| {
        let name = widgets(a.upcast_ref()).find(|w| w.has_css_class("tw-origin")
            && w.downcast_ref::<gtk::Label>().is_some_and(|l| l.text() == slug)).unwrap();
        widgets(&name.parent().unwrap()).find(|w| w.has_css_class("tw-gains")).unwrap()
            .downcast::<gtk::Label>().unwrap()
    };
    page.refresh_dashboard();
    let total = widgets(page.dashboard.root.upcast_ref()).find(|w| w.has_css_class("tw-today"))
        .unwrap().downcast::<gtk::Label>().unwrap();
    assert_eq!(total.text(), "+0 pts");
    assert_eq!(gains("alpha").text(), "+0 pts");
    let beta = gains("beta");
    assert_eq!(beta.text(), "+0 pts");
    assert!(page.program.borrow_mut()[0].record("beta", 324, std::time::Instant::now()));
    page.refresh_dashboard();
    assert_eq!(gains("beta"), beta);
    assert_eq!(beta.text(), "+25 pts");
    assert_eq!(total.text(), "+25 pts");
    assert_eq!(gains("alpha").text(), "+0 pts");

    // The scroll fixture advanced the serial in memory only. Start from the file's revision.
    let load = || program::Account::load(&dir, 1, "Demo", "test-ui", "tester").unwrap();
    let mut account = load();
    account.saved = program::Saved { serial: account.saved.serial, ..Default::default() };
    account.partners = ["alpha".into(), "beta".into()].into();
    let today = gtk::glib::DateTime::now_local().unwrap();
    let date = format!("{:02}/{:02}", today.day_of_month(), today.month());
    account.saved.daily.entry(today.format("%F").unwrap().to_string()).or_default().insert(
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
                "alpha" => Some((0, "−450 pts")),
                "beta" => Some((1, "−900 pts")),
                _ => None,
            }).unwrap_or_else(|| panic!("Canal ausente: {labels:?}"));
            for expected in [cost, "Sem detalhes"] {
                assert!(labels.iter().any(|s| s.as_str() == expected), "{labels:?}");
            }
            if index == 1 {
                assert!(labels.iter().any(|s| s.as_str() == date.as_str()), "{labels:?}");
            } else {
                assert!(labels.iter().any(|s| s.len() == 11 && s.starts_with(&format!("{date} "))
                    && s.as_bytes()[8] == b':'), "{labels:?}");
            }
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

    // A confirmed reward and a price estimate share the list, but only one grants hours.
    let yesterday = today.add_days(-1).unwrap();
    let at = gtk::glib::DateTime::from_local(
        yesterday.year(), yesterday.month(), yesterday.day_of_month(), 23, 27, 0.,
    ).unwrap();
    let time = at.to_unix() as u64;
    {
        let mut accounts = page.program.borrow_mut();
        let saved = &mut accounts[0].saved;
        let day = saved.daily.entry(at.format("%F").unwrap().to_string()).or_default();
        day.insert("eograde".into(), program::Day { spent: 1250, ..Default::default() });
        day.insert("gamma".into(), program::Day {
            spent: 300,
            debits: vec![program::Debit {
                time: time - 60, amount: 300, observed_at: None,
                estimate: Some(program::Package { kind: program::Kind::Xp, hours: 1 }),
            }],
            ..Default::default()
        });
        saved.ledger.entries.push(rewards::Entry {
            time, source: Some(("eograde".into(), 1250)),
            package: program::Package { kind: program::Kind::Capture, hours: 3 },
        });
        saved.serial += 1;
    }
    page.refresh_dashboard();
    fixture_quiet(150);
    let shows = |root: &gtk::Widget, text: &str| widgets(root).any(|w| {
        w.is_mapped() && w.downcast_ref::<gtk::Label>().is_some_and(|l| l.text() == text)
    });
    let date = format!("{:02}/{:02}", at.day_of_month(), at.month());
    for (slug, clock, bonus, cost) in [
        ("eograde", "23:27", "Captura +3 h", "−1.250 pts"),
        ("gamma", "23:26", "XP +1 h", "−300 pts"),
    ] {
        let row = widgets(b.upcast_ref()).find(|w| w.has_css_class("tw-data-row") && shows(w, slug)).unwrap();
        assert!(shows(&row, &format!("{date} {clock}")));
        assert!(shows(&row, bonus) && shows(&row, cost), "{slug}");
        assert_eq!(shows(&row, "≈"), slug == "gamma");
        let tooltip = row.tooltip_text().unwrap();
        for text in [slug, clock, bonus, cost] {
            assert!(tooltip.contains(text), "{tooltip}");
        }
        assert_eq!(tooltip.contains("estimado"), slug == "gamma");
    }
    assert!(shows(page.dashboard.root.upcast_ref(), "−3.350 pts"));
    let weekly = widgets(dashboard).find(|w| w.has_css_class("tw-week")).unwrap();
    assert!(shows(&weekly, "3 h"));
    assert!(!shows(&weekly, "1 h"));
    let mut columns = None;
    for row in widgets(b.upcast_ref()).filter(|w| w.is_mapped() && w.has_css_class("tw-data-row")) {
        let fields = ["tw-stamp", "tw-origin", "tw-record", "tw-debit"].map(|class| {
            let field = widgets(&row).find(|w| w.has_css_class(class)).unwrap();
            let label = field.downcast::<gtk::Label>().unwrap();
            assert!(!label.layout().is_ellipsized(), "{}", label.text());
            label
        });
        let positions = fields.each_ref().map(|label| bounds(label.upcast_ref()).x());
        let [stamp, origin, _, _] = positions;
        assert_eq!(stamp, heading_x("Registros de bônus"));
        assert!(origin - stamp >= fields[0].layout().pixel_size().0 as f32 + 16., "{positions:?}");
        assert_eq!(fields[3].xalign(), 1.);
        assert_eq!(*columns.get_or_insert(positions), positions);
    }
    capture("history");

    // A mapped ListView row can still be outside the five-row scrollport.
    let model = b.child().unwrap().downcast::<gtk::ListView>().unwrap().model().unwrap();
    let record = |index| {
        let item = model.item(index).and_downcast::<gtk::glib::BoxedAnyObject>().unwrap();
        item.borrow::<report::Record>().clone()
    };
    let visible_history = || {
        let mut rows = widgets(b.upcast_ref())
            .filter(|w| w.is_mapped() && w.has_css_class("tw-data-row"))
            .filter_map(|row| {
                let rect = row.compute_bounds(b).unwrap();
                (rect.y() >= 0. && rect.y() + rect.height() <= b.height() as f32)
                    .then_some((rect.y(), row))
            }).collect::<Vec<_>>();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(right.page_size(), 5. * 33.);
        assert_eq!(rows.len(), 5, "offset={}", right.value());
        rows
    };
    assert_eq!(model.n_items(), 5);
    visible_history();
    let latest = record(0).time;
    fixture_wait("receipts newer than existing debits", &|| rewards::now() > latest);
    let append = |kind, cost| {
        let time = rewards::now();
        {
            let mut accounts = page.program.borrow_mut();
            let saved = &mut accounts[0].saved;
            let date = gtk::glib::DateTime::from_unix_local(time as i64).unwrap();
            saved.daily.entry(date.format("%F").unwrap().to_string()).or_default()
                .entry("eograde".into()).or_default().spent += cost;
            saved.ledger.entries.push(rewards::Entry {
                time, package: program::Package { kind, hours: 1 },
                source: Some(("eograde".into(), cost)),
            });
            saved.serial += 1;
        }
        page.refresh_dashboard();
        fixture_quiet(280);
    };
    let receipt = |row: &gtk::Widget, bonus: &str, cost: &str| {
        assert!(shows(row, "eograde") && shows(row, bonus) && shows(row, cost),
            "expected {bonus} {cost}, got {:?}, offset={}", row.tooltip_text(), right.value());
    };
    append(Xp, 300);
    assert_eq!(record(0).amount, 300);
    receipt(&visible_history()[0].1, "XP +1 h", "−300 pts");
    append(Capture, 450);
    assert_eq!(model.n_items(), 7);
    assert_eq!((record(0).amount, record(1).amount), (450, 300));
    assert!(shows(page.dashboard.root.upcast_ref(), "−4.100 pts"));
    let rows = visible_history();
    receipt(&rows[0].1, "Captura +1 h", "−450 pts");
    receipt(&rows[1].1, "XP +1 h", "−300 pts");
    capture("history-receipts");
    assert!(b.emit_by_name::<bool>("scroll-child",&[&gtk::ScrollType::PageForward,&false]));
    fixture_quiet(280);
    let older = visible_history()[4].1.tooltip_text().unwrap();
    append(Drop, 200);
    assert!(right.value() > 0.);
    assert_eq!(visible_history()[4].1.tooltip_text().unwrap(), older);

    // Age confirmed receipts instead of waiting for the wall clock to advance.
    use program::Kind::{Capture, Drop, Xp};
    const RESERVE_SECONDS: f64 = 48.0 * 3600.0;
    let timers = |receipts: &[(program::Kind, u8, u64)], expected: [(&str, u64, &str); 3]| {
        let now = rewards::now();
        {
            let mut accounts = page.program.borrow_mut();
            let saved = &mut accounts[0].saved;
            saved.daily.clear();
            saved.ledger.entries.clear();
            for &(kind, hours, age_minutes) in receipts {
                let time = now - age_minutes * 60;
                let date = gtk::glib::DateTime::from_unix_local(time as i64).unwrap();
                let (slug, cost) = match kind {
                    Drop => ("alpha", 200),
                    Xp => ("beta", 300),
                    Capture => ("eograde", 1250),
                };
                saved.daily.entry(date.format("%F").unwrap().to_string()).or_default()
                    .entry(slug.into()).or_default().spent += cost;
                saved.ledger.entries.push(rewards::Entry {
                    time, package: program::Package { kind, hours }, source: Some((slug.into(), cost)),
                });
            }
            saved.serial += 1;
        }
        page.refresh_dashboard();
        let elapsed = rewards::now() - now;
        let fractions = page.dashboard.fixture_timer_fractions();
        for (i, name) in ["Drop", "XP", "Captura"].into_iter().enumerate() {
            let (text, minutes, weekly) = expected[i];
            let card = widgets(dashboard).find(|w| w.has_css_class("tw-card")
                && shows(w, &format!("{name} +10%"))).unwrap();
            assert!(shows(&card, text) && widgets(&card).any(|w| w.tooltip_text().is_some_and(|t| t.contains("48 h"))), "{name}: {text}");
            let seconds = minutes * 60;
            let range = seconds.saturating_sub(elapsed) as f64 / RESERVE_SECONDS
                ..=seconds as f64 / RESERVE_SECONDS;
            assert!(range.contains(&fractions[i]), "{name}: {} fora de {range:?}", fractions[i]);
            assert!(widgets(dashboard).any(|w| w.has_css_class("tw-hours")
                && shows(&w, weekly) && shows(&w.parent().unwrap(), name)), "{name}: {weekly}");
        }
    };
    timers(&[], [("Sem registro", 0, "—"); 3]);
    timers(&[(Drop, 1, 180), (Xp, 1, 180), (Capture, 3, 180)],
        [("Inativo", 0, "1 h"), ("Inativo", 0, "1 h"), ("Inativo", 0, "3 h")]);
    let active = |age| [(Drop, 1, age), (Xp, 5, age), (Capture, 3, age)];
    timers(&active(0),
        [("1 h 00 min", 60, "1 h"), ("5 h 00 min", 300, "5 h"), ("3 h 00 min", 180, "3 h")]);
    timers(&active(1),
        [("59 min", 59, "1 h"), ("4 h 59 min", 299, "5 h"), ("2 h 59 min", 179, "3 h")]);
    vertical.set_value(vertical.value() + f64::from(bounds(dashboard).y()));
    fixture_quiet(180);
    for card in widgets(dashboard).filter(|w| w.has_css_class("tw-card")) {
        let rect = bounds(&card);
        assert!(rect.y() >= 0. && rect.y() + rect.height() <= page.root.height() as f32, "{rect:?}");
    }
    capture("timers-capture-3h-after-1min");

    let now = rewards::now();
    {
        let mut accounts = page.program.borrow_mut();
        accounts[0].game_sample[Capture as usize] = Some(now);
        accounts[0].game_until[Capture as usize] = Some(now + 31 * 60);
    }
    page.refresh_dashboard();
    let capture_card = widgets(dashboard).find(|w| w.has_css_class("tw-card")
        && shows(w, "Captura +10%")).unwrap();
    assert!(shows(&capture_card, "31 min"));
    assert!(page.program.borrow()[0].ends(Capture, now).unwrap() > now + 170 * 60);
    page.program.borrow_mut()[0].game_sample[Capture as usize] = Some(now - 600);
    page.refresh_dashboard();
    assert!(shows(&capture_card, "2 h 59 min"));

    let mut stacked = vec![(Capture, 10, 5), (Capture, 10, 4), (Capture, 10, 3), (Capture, 10, 2)];
    stacked.extend(active(1));
    stacked.extend([(Drop, 1, 0), (Xp, 3, 0), (Capture, 10, 0)]);
    timers(&stacked,
        [("1 h 59 min", 119, "2 h"), ("7 h 59 min", 479, "8 h"), ("48 h 00 min", 2880, "53 h")]);

    // Renewals share the actual saved options and never spend on selection.
    {
        let mut account = load();
        account.partners.insert("alpha".into());
        account.partners.insert("beta".into());
        let t = rewards::now();
        let at = std::time::Instant::now();
        for (kind, duration, age) in [(Drop, 3, 70), (Xp, 1, 56), (Capture, 1, 12)] {
            account.saved.ledger.entries.push(rewards::Entry {
                time: t-age*60, package: program::Package { kind, hours: duration }, source: None,
            });
        }
        let live = account.channels.entry("alpha".into()).or_default();
        live.balance = Some(1000);
        live.balance_at = Some(at);
        live.replace_offers([(Xp, 3, 900), (Drop, 1, 700), (Capture, 1, 450)]
            .map(|(kind, hours, cost)| program::Offer {
                package: program::Package { kind, hours },
                title: format!("pokeAFK +10% {} · {hours}h", kind.label()),
                cost, available: true,
            }).to_vec(), at);
        let live = account.channels.entry("beta".into()).or_default();
        live.balance = Some(600);
        live.balance_at = Some(at);
        live.replace_offers(vec![program::Offer {
            package: program::Package { kind: Xp, hours: 3 },
            title: "pokeAFK +10% XP · 3h".into(),
            cost: 750,
            available: true,
        }], at);
        page.program.borrow_mut()[0] = account;
    }
    page.refresh_dashboard();
    fixture_quiet(100);
    let find = |root: &gtk::Widget, class: &str| widgets(root).find(|w| w.has_css_class(class)).unwrap();
    let click = |widget: gtk::Widget| widget.downcast::<gtk::Button>().unwrap().emit_clicked();
    assert!(!widgets(dashboard).any(|w| w.has_css_class("tw-all")));
    let master = find(dashboard, "tw-master");
    let xp = widgets(dashboard).find(|w| w.has_css_class("tw-card") && shows(w, "XP +10%")).unwrap();
    let drop_card = widgets(dashboard).find(|w| w.has_css_class("tw-card") && shows(w, "Drop +10%")).unwrap();
    let prefs = || page.program.borrow()[0].saved.prefs.clone();
    let has_pointer = |w: &gtk::Widget| w.cursor().is_some_and(|c| c.name().as_deref() == Some("pointer"));
    for control in widgets(dashboard).filter(|w| w.is::<gtk::Button>() && w.is_sensitive()) {
        assert!(has_pointer(&control), "sensitive dashboard control has no pointer cursor: {control:?}");
    }
    let price = find(&xp, "tw-price").downcast::<gtk::Label>().unwrap();
    assert_eq!(price.text(), "Sem cotação");
    assert!(price.tooltip_text().unwrap().contains("Sem cotação confirmada"));
    let capture_card = widgets(dashboard).find(|w| w.has_css_class("tw-card") && shows(w, "Captura +10%")).unwrap();
    for card in [&capture_card, &drop_card] {
        click(find(card, "tw-select"));
    }
    assert_eq!(prefs().enabled, [true; 3]);
    click(find(&xp, "tw-select"));
    assert_eq!(prefs().enabled, [false, true, true]);
    click(find(&xp, "tw-select"));
    click(widgets(&xp).find(|w| w.has_css_class("tw-hour") && shows(w, "3 h")).unwrap());
    assert_eq!(prefs().hours[Xp as usize], 3);
    assert_eq!(price.text(), "750 pts");
    let tooltip = price.tooltip_text().unwrap();
    for text in ["Menor preço de XP por 3 h", "750 pts", "1 canal", "maior saldo", "pode pagar mais"] {
        assert!(tooltip.contains(text), "price tooltip missing {text:?}: {tooltip}");
    }
    assert!(prefs().authorized.is_empty(), "price availability must not authorize purchases");
    {
        let mut accounts = page.program.borrow_mut();
        for (slug, balance) in [("alpha", 800), ("beta", 600)] {
            let live = accounts[0].channels.get_mut(slug).unwrap();
            live.balance = Some(balance);
            live.balance_at = Some(std::time::Instant::now());
        }
    }
    page.refresh_dashboard();
    fixture_quiet(100);
    assert_eq!(price.text(), "750 pts", "a quote remains visible when no channel can pay");
    assert!(price.tooltip_text().unwrap().contains("Nenhum canal com saldo suficiente"));
    {
        let mut accounts = page.program.borrow_mut();
        let live = accounts[0].channels.get_mut("alpha").unwrap();
        live.balance = Some(1000);
        live.balance_at = Some(std::time::Instant::now());
    }
    page.refresh_dashboard();
    fixture_quiet(100);
    let priority = find(&drop_card, "tw-priority");
    assert!(!priority.last_child().unwrap().is_sensitive());
    click(priority.first_child().unwrap());
    fixture_quiet(160);
    assert_eq!(load().saved.prefs.order, [Xp, Drop, Capture]);
    assert!(shows(&xp, "Prioridade 1") && shows(&drop_card, "Prioridade 2") && shows(dashboard,"Prioridade 3"));
    assert!(!find(&xp, "tw-priority").first_child().unwrap().is_sensitive());
    assert!(bounds(&xp).x() < bounds(&drop_card).x());
    assert!(shows(&xp, "750 pts") && shows(&drop_card, "700 pts"));
    let week = bounds(&find(dashboard, "tw-week"));
    let edge = bounds(&master);
    let inset = week.x()+week.width()-edge.x()-edge.width();
    assert!((inset-12.).abs() < 1., "master inset {inset}");
    let info = find(dashboard, "tw-info");
    assert!(!info.is::<gtk::Button>() && !info.is_ancestor(&master));
    assert!(master.tooltip_text().is_none());
    capture("renewal-01d");
    let motion = info.observe_controllers().iter::<gtk::glib::Object>()
        .filter_map(Result::ok).find_map(|c| c.downcast::<gtk::EventControllerMotion>().ok()).unwrap();
    motion.emit_by_name::<()>("enter", &[&1.0f64, &1.0f64]);
    fixture_quiet(240);
    let hint = widgets(&info).find_map(|w| w.downcast::<gtk::Popover>().ok()).unwrap();
    assert!(hint.is_mapped() && hint.position() == gtk::PositionType::Top);
    assert!(widgets(hint.upcast_ref()).any(|w| w.downcast_ref::<gtk::Label>().is_some_and(|l| l.text().contains("5 minutos"))));
    capture("renewal-help");
    motion.emit_by_name::<()>("leave", &[]);
    fixture_quiet(220);
    assert!(!hint.is_mapped() && !prefs().automatic);
    click(master.clone());
    fixture_quiet(140);
    assert!(load().saved.prefs.automatic && prefs().authorized.len() == 4);
    assert!(!widgets(dashboard).any(|w| w.is::<gtk::Popover>() && w.is_mapped()));
    assert!(shows(&master, "Ligada"));
    let original = prefs().authorized;
    page.program.borrow_mut()[0].channels.get_mut("alpha").unwrap().offers[0].cost += 1;
    click(find(&drop_card, "tw-select"));
    assert!(load().saved.prefs.automatic && !prefs().enabled[Drop as usize]);
    assert_eq!(prefs().authorized.iter().find(|p| p.slug == "alpha" && p.offer.package.kind == Xp),
        original.iter().find(|p| p.slug == "alpha" && p.offer.package.kind == Xp));
    page.program.borrow_mut()[0].channels.get_mut("alpha").unwrap().offers[0].cost -= 1;
    click(find(&drop_card, "tw-select"));
    assert!(prefs().automatic && prefs().authorized.len() == 4);
    click(priority.last_child().unwrap());
    assert!(prefs().automatic);
    assert_eq!(prefs().order, [Xp, Capture, Drop]);
    click(widgets(&xp).find(|w| w.has_css_class("tw-hour") && shows(w, "1 h")).unwrap());
    assert!(prefs().automatic && prefs().hours[Xp as usize] == 1);
    let capture = widgets(dashboard).find(|w| w.has_css_class("tw-card") && shows(w, "Captura +10%")).unwrap();
    for mask in 0..8 {
        let expected = std::array::from_fn(|i| mask & (1 << i) != 0);
        for (i, card) in [&xp, &capture, &drop_card].into_iter().enumerate() {
            if prefs().enabled[i] != expected[i] {
                click(find(card, "tw-select"));
            }
        }
        assert_eq!(load().saved.prefs.enabled, expected);
        assert!(load().saved.prefs.automatic);
        assert!(prefs().authorized.iter().all(|o| expected[o.offer.package.kind as usize]));
        if mask == 1 {
            assert!(prefs().authorized.iter().all(|o| o.offer.package.kind != Xp));
            let at = std::time::Instant::now();
            let quote = program::Offer {
                package: program::Package { kind: Xp, hours: 1 },
                title: "pokeAFK +10% XP · 1h".into(),
                cost: 300,
                available: true,
            };
            {
                let mut accounts = page.program.borrow_mut();
                let account = &mut accounts[0];
                for live in account.channels.values_mut() {
                    live.offers.clear();
                }
                account.saved.ledger.entries.retain(|entry| entry.package.kind != Xp);
                account.game_until[Xp as usize] = None;
                for (slug, balance) in [("alpha", 50), ("beta", 1000)] {
                    let live = account.channels.get_mut(slug).unwrap();
                    live.balance = Some(balance);
                    live.balance_at = Some(at);
                }
                account
                    .channels
                    .get_mut("alpha")
                    .unwrap()
                    .replace_offers(vec![quote.clone()], at);
            }
            assert!(load().saved.prefs.awaiting_price[Xp as usize]);
            page.program.borrow_mut()[0].accept_first_quotes(at);
            page.refresh_dashboard();
            assert!(!load().saved.prefs.awaiting_price[Xp as usize]);
            assert_eq!(prefs().authorized.len(), 1);
            assert!(prefs()
                .authorized
                .iter()
                .any(|o| o.slug == "alpha" && o.offer.cost == 300));
            assert!(page.program.borrow()[0].next_auto(at, rewards::now()).is_none());
            page.program.borrow_mut()[0]
                .channels
                .get_mut("beta")
                .unwrap()
                .replace_offers(vec![quote], at);
            page.program.borrow_mut()[0].accept_first_quotes(at);
            let first = prefs().authorized;
            assert_eq!(first.len(), 2);
            assert!(first.iter().any(|o| o.slug == "beta" && o.offer.cost == 300));
            assert_eq!(
                page.program.borrow()[0]
                    .next_auto(at, rewards::now())
                    .unwrap()
                    .slug,
                "beta"
            );
            page.program.borrow_mut()[0].channels.get_mut("beta").unwrap().offers[0].cost += 1;
            page.program.borrow_mut()[0].accept_first_quotes(at);
            assert_eq!(prefs().authorized, first);
            assert!(page.program.borrow()[0].next_auto(at, rewards::now()).is_none());
        }
        if mask == 0 {
            assert!(prefs().authorized.is_empty());
            assert!(page.program.borrow()[0].next_auto(std::time::Instant::now(), rewards::now()).is_none());
        }
    }
    click(master.clone());
    assert!(!load().saved.prefs.automatic && prefs().authorized.is_empty());
    assert!(shows(&master, "Desligada"));
    eprintln!("RENEWAL combinations=8, independent, duration, arrows, hover-top, one-click, off, inset={inset}, sends=0");

    page.select_account(2);
    page.refresh_dashboard();
    fixture_quiet(200);
    assert!(!a.is_mapped() && !b.is_mapped());
    assert!(!widgets(dashboard).any(|w| w.is_mapped()
        && (w.has_css_class("tw-card") || w.has_css_class("tw-hours"))));
    assert_eq!((left.value(),right.value()),(0.,0.));
    assert_eq!(page.rewards.sends.get(),0);
    eprintln!("DASHBOARD five full rows on each side, independent scroll, no stale account, no purchases");
    window.close();
}
