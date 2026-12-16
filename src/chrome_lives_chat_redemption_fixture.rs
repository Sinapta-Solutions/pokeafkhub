#[test]
#[ignore = "isolated GTK/WebKit, synthetic loopback chat receipts only"]
fn idleterino_direct_chat_receipts() {
    chat_receipt_scenario(false);
}

#[test]
#[ignore = "isolated GTK/WebKit, synthetic loopback chat receipts only"]
fn idleterino_direct_chat_three_hour_bonus() {
    chat_receipt_scenario(true);
}

fn chat_receipt_scenario(three_hours: bool) {
    use crate::chrome_lives_auto::Scope;
    use program::Kind::{Capture, Xp};
    use webkit6::{NetworkSession, WebView, prelude::*};

    assert!(idleterino::enabled());
    for key in ["FIXTURE_IDLETERINO", "FIXTURE_LOCAL_LOADS"] {
        assert_eq!(std::env::var(key).as_deref(), Ok("1"));
    }
    gtk::init().unwrap();
    let _drain = DrainWebKit;
    let dir = std::env::temp_dir().join(format!("pk-receipts-{}", gtk::glib::uuid_string_random()));
    crate::private_dir(&dir).unwrap();
    let lock = std::fs::File::create(dir.join("conta-1.lock")).unwrap();
    lock.try_lock().unwrap();
    let scope = Scope {
        account: 1,
        character: "Treinador A".into(),
        session: format!("{}:1", std::process::id()),
        document_href: "https://pokeafk.io/".into(),
        document_token: "fixture-token".into(),
    };
    let mut status = crate::chrome_restock::Status::default();
    status.connected = true;
    status.live.twitch = crate::chrome_restock::LiveHudState::Eligible;
    status.character = Some(scope.character.clone());
    status.session = Some(scope.session.clone());
    status.document_href = Some(scope.document_href.clone());
    status.document_token = Some(scope.document_token.clone());
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    let page = build(
        Rc::new(Cell::new(1)),
        Rc::new(|_, _, _| panic!("external link")),
        Some(&dir),
    );
    page.enable_media(&dir);
    let session = NetworkSession::new_ephemeral();
    page.fixture_account_session(1, session.clone());
    page.set_auto_scope(1, Some((&scope.character, &scope.session)));
    fixture_verified_twitch(&page, 1, "fixture_viewer");
    page.points_viewer("fixture_viewer");
    let css = gtk::CssProvider::new();
    css.load_from_data(STYLE);
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let window = gtk::Window::builder()
        .default_width(1250)
        .default_height(900)
        .child(&page.root)
        .build();
    window.present();
    fixture_wait("Lives mapped", &|| page.root.is_mapped());
    let list = ["https://www.twitch.tv/alpha".to_owned()];
    fixture_twitch_feed(&page, 1, &list);
    page.set_catalog(&list, &[], true);
    let (hours, cost) = if three_hours { (3, 1250) } else { (1, 450) };
    let partner = || {
        page.twitch_partners(1, Some((scope.clone(), &list)));
        assert!(page.store_target(1, "alpha").is_some());
        let offers = [(Xp, "XP"), (Capture, "Captura")].map(|(kind, label)| program::Offer {
            package: program::Package { kind, hours },
            title: format!("pokeAFK +10% {label} · {hours}h"),
            cost,
            available: true,
        });
        page.program.borrow_mut()[0]
            .channels
            .entry("alpha".into())
            .or_default()
            .replace_offers(offers.into(), std::time::Instant::now());
    };
    partner();
    let visible = || page.chat.root.last_child().and_downcast::<WebView>();
    fixture_wait("default alpha chat", &|| {
        visible().is_some_and(|v| {
            v.is_mapped()
                && !v.is_loading()
                && v.uri().as_deref()
                    == Some("http://127.0.0.1:18766/popout/alpha/chat.html?darkpopout")
        })
    });
    let chat = visible().unwrap();
    assert_eq!(chat.network_session().as_ref(), Some(&session));
    assert!(page.selected.borrow().is_none());
    let read_balance = |value| {
        // Keep the synthetic chat and the foreground reader on the same balance.
        let done = Rc::new(Cell::new(false));
        let updated = done.clone();
        chat.evaluate_javascript(
            &format!(r#"document.querySelector('[data-test-selector="copo-balance-string"]').textContent = '{value}'"#),
            None, None, gtk::gio::Cancellable::NONE,
            move |value| updated.set(value.is_ok()),
        );
        fixture_wait("chat balance updated", &|| done.get());
        page.track_points(1, "alpha", value);
        assert_eq!(
            page.program.borrow()[0].channels["alpha"].balance,
            Some(value)
        );
    };
    read_balance(if three_hours { 2000 } else { 1500 });

    // Read the response in the page too, so a broken fetch cannot pass a negative case.
    let post = |name: &str, id: &str, case: &str| {
        let mut op = serde_json::json!({
            "operationName": "RedeemCustomReward",
            "variables": {"input": {"title": format!("pokeAFK +10% {name} · {hours}h"),
                "cost": cost, "channelID": "123", "rewardID": id}}
        });
        if !case.is_empty() {
            op["fixtureCase"] = case.into();
        }
        let script = format!(
            r#"
            if (location.origin !== 'http://127.0.0.1:18766' || !document.querySelector('textarea'))
                throw Error('wrong chat');
            document.title = 'pending';
            void ((init) => {{
                if ('{case}' !== 'alias') return window.fetch('/gql#RedeemCustomReward', init);
                const req = new Request(new URL('/gql#RedeemCustomReward', location.href), init);
                // Hold the observer's copy while the real page receives its response.
                req.clone = () => ({{text: () => new Promise(resolve => {{
                    window.releaseReceipt = () => resolve(init.body);
                }})}});
                return window.fetch(req);
            }})({{method:'POST', body:JSON.stringify([{op}])}})
                .then(async response => {{
                    if (!response.ok) throw Error('HTTP');
                    const [reply] = await response.json();
                    const error = (reply.data.redeemCustomReward ?? reply.data.redeemCommunityPointsCustomReward).error;
                    document.title = error === null ? 'ok-{id}' : error ? 'rejected' : 'invalid';
                }}).catch(() => document.title = 'failed');
        "#
        );
        let done = Rc::new(Cell::new(None));
        let result = done.clone();
        chat.evaluate_javascript(
            &script,
            None,
            None,
            gtk::gio::Cancellable::NONE,
            move |value| result.set(Some(value.is_ok())),
        );
        fixture_wait("page fetch dispatched", &|| done.get().is_some());
        assert_eq!(done.get(), Some(true));
        if case == "delay" {
            fixture_quiet(100);
            assert_eq!(chat.title().as_deref(), Some("pending"));
            if id == "transfer" {
                page.fixture_existing_stream_button("twitch", "alpha")
                    .emit_clicked();
                assert_eq!(page.fixture_default_views().unwrap().1, chat);
                assert_eq!(page.selected.borrow().as_ref().unwrap().name, "alpha");
            } else if id == "reload" {
                chat.reload();
                fixture_wait("replacement chat document", &|| {
                    !chat.is_loading() && chat.title().as_deref() != Some("pending")
                });
                read_balance(600);
                fixture_quiet(1250);
                return;
            } else if id == "account-change" {
                assert!(page.select_account(2));
                fixture_quiet(1250);
                return;
            } else {
                // Re-adding the same channel must not revive its earlier request.
                page.twitch_partners(1, Some((scope.clone(), &[])));
                assert!(page.store_target(1, "alpha").is_none());
                partner();
                read_balance(600);
            }
        }
        let expected = if case == "error" {
            "rejected".to_owned()
        } else {
            format!("ok-{id}")
        };
        fixture_wait("page received the expected GraphQL result", &|| {
            chat.title().as_deref() == Some(expected.as_str())
        });
    };
    let check = |account: &program::Account, kinds: &[program::Kind]| {
        let ledger = &account.saved.ledger;
        assert!(ledger.pending.is_none());
        assert_eq!(ledger.entries.len(), kinds.len());
        for (entry, &kind) in ledger.entries.iter().zip(kinds) {
            assert_eq!(entry.package, program::Package { kind, hours });
            assert_eq!(entry.source, Some(("alpha".into(), cost)));
        }
        assert_eq!(page.rewards.sends.get(), 0);
    };
    if three_hours {
        post("Captura", "c3", "alias");
        read_balance(750);
        assert!(page.program.borrow()[0].saved.ledger.entries.is_empty());
        chat.evaluate_javascript(
            "window.releaseReceipt(); void 0",
            None,
            None,
            gtk::gio::Cancellable::NONE,
            |ok| assert!(ok.is_ok()),
        );
        fixture_wait("confirmed 3h Capture after early balance", &|| {
            page.program.borrow()[0].saved.ledger.entries.len() == 1
        });
        read_balance(750);
        let restored =
            program::Account::load(&dir, 1, &scope.character, &scope.session, "fixture_viewer")
                .unwrap();
        check(&restored, &[Capture]);
        let at = restored.saved.ledger.entries[0].time;
        assert_eq!(restored.display_end(Capture, at + 60), Some(at + 10800));
        let week = report::Report::week(&restored, at + 60).unwrap();
        assert_eq!(week.records.len(), 1);
        assert_eq!(week.sums.spent, 1250);
        assert_eq!(week.hours, [0, 3, 0]);
        eprintln!("TWITCH_CHAT_RECEIPTS Request alias=Capture hours=3 remaining_minutes=179 spent=1250 records=1 shop_sends=0");
        window.close();
        return;
    }
    post("XP", "x1", "error");
    fixture_quiet(200);
    check(&page.program.borrow()[0], &[]);
    for (name, id, balance, kinds) in [
        ("XP", "transfer", 1050, &[Xp][..]),
        ("Captura", "c1", 600, &[Xp, Capture][..]),
    ] {
        let before = std::time::Instant::now();
        post(name, id, if id == "transfer" { "delay" } else { "" });
        fixture_wait("confirmed receipt before balance", &|| {
            page.program.borrow()[0].saved.ledger.entries.len() == kinds.len()
        });
        check(&page.program.borrow()[0], kinds);
        assert!(!page.current_points_read(1, "alpha", before));
        assert!(page.current_points_read(2, "alpha", before));
        read_balance(balance);
        read_balance(balance);
        check(&page.program.borrow()[0], kinds);
    }
    post("XP", "x1", "delay");
    fixture_quiet(200);
    check(&page.program.borrow()[0], &[Xp, Capture]);
    let restored =
        program::Account::load(&dir, 1, &scope.character, &scope.session, "fixture_viewer")
            .unwrap();
    check(&restored, &[Xp, Capture]);
    let week = report::Report::week(&restored, rewards::now()).unwrap();
    assert_eq!(week.records.len(), 2);
    assert_eq!(week.sums.spent, 900);
    assert_eq!(week.sums.earned, 0);
    assert_eq!(week.hours, [1, 1, 0]);
    if let Some(dest) = std::env::var_os("FIXTURE_CAPTURE_DIR") {
        page.tabs[1].emit_clicked();
        page.refresh_dashboard();
        fn shows(widget: &gtk::Widget, text: &str) -> bool {
            widget.is_mapped()
                && (widget
                    .downcast_ref::<gtk::Label>()
                    .is_some_and(|label| label.text() == text)
                    || std::iter::successors(widget.first_child(), |w| w.next_sibling())
                        .any(|w| shows(&w, text)))
        }
        fixture_wait("both confirmed dashboard bonuses", &|| {
            ["XP +1 h", "Captura +1 h"]
                .iter()
                .all(|text| shows(page.dashboard.scrolls[1].upcast_ref(), text))
        });
        let outer = page
            .root
            .child()
            .and_downcast::<gtk::ScrolledWindow>()
            .unwrap();
        outer.vadjustment().set_value(outer.vadjustment().upper());
        fixture_quiet(250);
        let file = PathBuf::from(dest).join("chat-receipts.png");
        assert!(
            std::process::Command::new("/usr/bin/grim")
                .arg(file)
                .status()
                .unwrap()
                .success()
        );
    }
    page.fixture_account_session(2, NetworkSession::new_ephemeral());
    post("XP", "reload", "delay");
    assert_eq!(page.fixture_default_views().unwrap().1, chat);
    check(&page.program.borrow()[0], &[Xp, Capture]);
    post("XP", "account-change", "delay");
    check(&page.program.borrow()[0], &[Xp, Capture]);
    check(&page.program.borrow()[1], &[]);
    eprintln!(
        "TWITCH_CHAT_RECEIPTS default_to_selected=XP replacement=ignored selected=Captura cost_each=450 total=900 rejected=0 stale=0 other_account=0 shop_sends=0"
    );
    window.close();
}

#[test]
#[ignore = "isolated GTK/WebKit, loopback shop receipts only"]
fn idleterino_direct_shop_receipt_matches_one_armed_order() {
    use webkit6::prelude::*;
    gtk::init().unwrap();
    let _drain = DrainWebKit;
    let reader = points::Reader::new(&webkit6::NetworkSession::new_ephemeral());
    let order = rewards::Purchase {
        slug: "alpha".into(),
        offer: program::Offer {
            package: program::Package {
                kind: program::Kind::Capture,
                hours: 3,
            },
            cost: 1250,
            title: "pokeAFK +10% Captura · 3h".into(),
            available: true,
        },
    };
    let (armed, accepted) = chat_redemption::shop_receipt(&reader.view, &order);
    let uri = "http://127.0.0.1:18766/popout/alpha/chat.html?darkpopout";
    reader.load(uri);
    fixture_wait("loopback shop", &|| {
        reader.view.uri().as_deref() == Some(uri) && !reader.view.is_loading()
    });
    for (i, cost) in [1250, 1251, 1250, 1250].into_iter().enumerate() {
        armed.set(i != 0);
        let body = serde_json::json!({
            "operationName":"RedeemCustomReward", "fixtureCase":if i==2 {"error"} else {"alias"},
            "variables":{"input":{"title":order.offer.title, "cost":cost, "channelLogin":"alpha"}}
        });
        let script = format!(
            r#"if(location.href==='{}') void fetch('/gql',{{method:'POST', body:JSON.stringify({body})}}).then(r=>r.json()).then(()=>document.title='done-{i}')"#,
            uri
        );
        reader
            .view
            .evaluate_javascript(&script, None, None, gtk::gio::Cancellable::NONE, |r| {
                r.unwrap();
            });
        fixture_wait("shop response", &|| {
            reader.view.title().as_deref() == Some(&format!("done-{i}"))
        });
        fixture_quiet(160);
        assert_eq!(accepted.get(), i == 3);
    }
    reader.view.reload();
    fixture_wait("receipt revoked on reload", &|| {
        !accepted.get() && !armed.get()
    });
}
