#[test]
#[ignore = "private GTK/WebKit, two loopback origins"]
fn idleterino_direct_switches_channels() {
    use webkit6::prelude::*;
    gtk::init().unwrap();
    let _drain = DrainWebKit;
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
    let session = webkit6::NetworkSession::new_ephemeral();
    let dir = std::env::temp_dir().join(format!("pk-direct-{}/automacao", std::process::id()));
    page.enable_media(&dir);
    page.fixture_account_session(1, session.clone());
    let window = gtk::Window::builder()
        .default_width(1250)
        .default_height(820)
        .child(&page.root)
        .build();
    window.present();
    fixture_wait("allocated panels", &|| page.player.root.width() > 200);
    fixture_confirm_twitch(&page, "fixture_viewer");
    crate::private_dir(&dir).unwrap();
    let lock = std::fs::File::create(dir.join("conta-1.lock")).unwrap();
    lock.try_lock().unwrap();
    let scope = crate::chrome_lives_auto::Scope {
        account: 1,
        character: "fixture-a".into(),
        session: format!("{}:1", std::process::id()),
        document_href: "https://pokeafk.io/".into(),
        document_token: "doc-a".into(),
    };
    let mut status = crate::chrome_restock::Status::default();
    status.connected = true;
    status.character = Some(scope.character.clone());
    status.session = Some(scope.session.clone());
    status.document_href = Some(scope.document_href.clone());
    status.document_token = Some(scope.document_token.clone());
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    page.set_auto_scope(1, Some((&scope.character, &scope.session)));
    page.fixture_select_stream("twitch", "alpha");
    let (switch, _) = page.fixture_preview_mode();
    assert!(switch.is_visible());
    assert_eq!(switch.label().as_deref(), Some("Ver vídeos"));
    assert!(!switch.is_active());
    switch.emit_clicked();
    assert_eq!(switch.label().as_deref(), Some("Ver fotos"));
    let mut previous: Option<(webkit6::WebView, webkit6::WebView)> = None;
    for (slug, balance) in [("alpha", 731), ("beta", 521), ("alpha", 731)] {
        if previous.is_some() {
            page.fixture_existing_stream_button("twitch", slug)
                .emit_clicked();
            assert_eq!(page.fixture_balance(), None);
        }
        let (player, chat) = page.fixture_default_views().unwrap();
        assert_eq!(player.network_session(), Some(session.clone()));
        assert_eq!(chat.network_session(), Some(session.clone()));
        assert!(!page.confirmed_twitch_chat_session(2, &chat));
        assert!(
            page.twitch_monitor.borrow().is_none(),
            "legacy player loaded"
        );
        assert!(page.selection_resume_timer.borrow().is_none());
        if let Some(old) = previous {
            assert!(old.0.parent().is_none() && old.1.parent().is_none());
            fixture_wait("old documents released", &|| {
                [&old.0, &old.1]
                    .iter()
                    .all(|v| v.uri().as_deref() == Some("about:blank"))
            });
        }
        let player_uri = format!("http://127.0.0.1:18765/player.html?stream=twitch/{slug}");
        let chat_uri = format!("http://127.0.0.1:18766/popout/{slug}/chat.html?darkpopout");
        fixture_wait("direct top-level player and popout", &|| {
            player.uri().as_deref() == Some(player_uri.as_str())
                && chat.uri().as_deref() == Some(chat_uri.as_str())
                && !player.is_loading()
                && !chat.is_loading()
        });
        assert!(player.is_muted() && player.is_mapped() && chat.is_mapped());
        assert!(player.can_target() && chat.can_target());
        fixture_wait("Twitch balance panel fits after allocation", &|| {
            f64::from(chat.width()) / chat.zoom_level() >= 310.0
        });
        assert_eq!(player.zoom_level(), 1.0);
        player.evaluate_javascript(
            r#"{
            const v = document.querySelector('video');
            const before = v.getVideoPlaybackQuality().totalVideoFrames;
            v.addEventListener('timeupdate', () => {
                if (!v.paused && v.currentTime > 0 && v.getVideoPlaybackQuality().totalVideoFrames > before)
                    document.title = 'moving';
            });
        }"#,
            None,
            None,
            gtk::gio::Cancellable::NONE,
            |r| {
                r.unwrap();
            },
        );
        fixture_wait("new player frames", &|| {
            player.title().as_deref() == Some("moving")
        });
        fixture_wait("visible popout only", &|| {
            page.fixture_balance() == Some(balance)
        });
        assert_eq!(page.fixture_channel_pilot_load_starts.get(), 0);
        page.show_selection(true);
        assert_eq!(
            page.fixture_default_views(),
            Some((player.clone(), chat.clone()))
        );
        eprintln!("DIRECT {slug} frames=advancing popout={balance} legacy=0");
        previous = Some((player, chat));
    }
    let (player, chat) = previous.unwrap();
    let footer = &page.previews[0].footer;
    fixture_wait("advancing video and authenticated initial balance", &|| {
        footer.root.is_mapped() && footer.status.text().starts_with("Aquecendo") && footer.elapsed() > 0
    });
    assert_eq!(footer.caption.text(), "alpha");
    page.watch_balance(2, &Channel::link("https://www.twitch.tv/alpha").unwrap(), 999);
    page.watch_balance(1, &Channel::link("https://www.twitch.tv/beta").unwrap(), 999);
    page.show_selection(false);
    assert!(footer.status.text().starts_with("Aquecendo"));
    chat.evaluate_javascript(
        r#"document.querySelector('[data-test-selector="copo-balance-string"]').textContent='741'"#,
        None, None, gtk::gio::Cancellable::NONE, |result| { result.unwrap(); },
    );
    fixture_wait("only an observed balance increase resets the ring", &|| {
        page.fixture_balance() == Some(741) && footer.status.text() == "Ganho agora"
    });
    assert!(footer.elapsed() <= 2);
    chat.evaluate_javascript(
        r#"document.querySelector('[data-test-selector="copo-balance-string"]').textContent='731'"#,
        None, None, gtk::gio::Cancellable::NONE, |result| { result.unwrap(); },
    );
    fixture_wait("balance decreased", &|| page.fixture_balance() == Some(731));
    eprintln!("WATCH_BALANCE first=731 next=741 reset=true unrelated=ignored");
    let row = |i: usize| page.balance_rows.borrow()[i].0.text().to_string();
    assert_eq!(row(0), "731");
    assert_eq!(row(1), "521", "switching keeps the number without a prefix");
    let selected = page.selected.borrow().clone().unwrap();
    let uri = chat.uri().unwrap();
    page.apply_chat_balance(
        1,
        &selected,
        &chat,
        page.chat_balance_revision.get(),
        &uri,
        None,
    );
    assert_eq!(
        page.fixture_balance(),
        None,
        "cached points cannot confirm a bonus"
    );
    assert_eq!(
        row(1),
        "521",
        "one unavailable read cannot erase another channel"
    );
    assert_eq!(
        row(0),
        "731",
        "the row holds the verified sample during refresh"
    );
    fixture_wait("fresh balance after a missing sample", &|| {
        page.fixture_balance() == Some(731)
    });
    player.evaluate_javascript(
        "document.querySelector('video').pause(); document.title='paused'",
        None,
        None,
        gtk::gio::Cancellable::NONE,
        |r| {
            r.unwrap();
        },
    );
    fixture_wait("pause", &|| player.title().as_deref() == Some("paused"));
    fixture_quiet(1300);
    assert_eq!(player.title().as_deref(), Some("paused"));
    fixture_wait("ring shows pause", &|| footer.status.text() == "Pausado");
    let paused = footer.elapsed();
    fixture_quiet(1150);
    assert_eq!(footer.elapsed(), paused);
    page.video_resume.emit_clicked();
    fixture_wait("explicit resume", &|| {
        player.title().as_deref() == Some("moving")
    });
    // In photo mode the tile owns the pointer, but the toolbar still controls the stream.
    switch.emit_clicked();
    assert!(!player.can_target() && page.previews[0].photo.is_mapped());
    let loads = Rc::new(Cell::new(0));
    let chat_loads = Rc::new(Cell::new(0));
    for (view, count) in [(&player, loads.clone()), (&chat, chat_loads.clone())] {
        view.connect_load_changed(move |_, event| {
            if event == webkit6::LoadEvent::Started {
                count.set(count.get() + 1);
            }
        });
    }
    player.evaluate_javascript(
        "document.querySelector('video').remove(); document.title='missing'",
        None, None, gtk::gio::Cancellable::NONE, |r| { r.unwrap(); },
    );
    fixture_wait("missing video behind photo", &|| player.title().as_deref() == Some("missing"));
    page.video_resume.emit_clicked();
    page.invalidate_video_visibility();
    fixture_quiet(350);
    assert_eq!(loads.get(), 0, "ignore a stale recovery result");
    page.video_resume.emit_clicked();
    fixture_wait("resume the current player behind its photo", &|| {
        loads.get() == 1 && !player.is_loading() && player.title().as_deref() != Some("missing")
    });
    fixture_wait("frames after recovery", &|| {
        footer.elapsed() > 0 && footer.status.text().starts_with("Aquecendo")
    });
    assert_eq!(chat_loads.get(), 0);
    assert_eq!(loads.get(), 1);
    assert_eq!(page.fixture_balance(), Some(731));
    assert!(!switch.is_active() && !player.can_target());
    switch.emit_clicked();
    assert!(player.can_target());
    eprintln!("DIRECT_PHOTO_RESUME stale=0 reloads=1 frames=true chat_loads=0");
    // The other chat is closed. A fresh row has to come from the account's reader.
    let beta = Channel::named(Platform::Twitch, "beta").unwrap();
    let urls = vec![
        beta.url(),
        "https://kick.com/beta".to_owned(),
        selected.url(),
    ];
    let set_old = || {
        let at = std::time::Instant::now() - std::time::Duration::from_secs(90);
        let mut history = page.balance_history.borrow_mut();
        history.retain(|(c, _, _)| c != &beta);
        history.push((beta.clone(), 430, at));
        drop(history);
        page.paint_saved_balance(&beta);
    };
    set_old();
    page.expire_balance_history();
    assert_eq!(
        row(1),
        "430",
        "slow refresh cannot blank the row at 60 seconds"
    );
    let start = std::time::Instant::now();
    page.refresh_twitch_points(&scope, &urls, start);
    assert!(page.points.running());
    page.refresh_twitch_points(&scope, &urls, start + std::time::Duration::from_secs(60));
    fixture_wait("new amount from unopened popout", &|| row(1) == "521");
    fixture_wait("points refresh settled", &|| !page.points.running());
    assert_eq!(
        page.fixture_default_views(),
        Some((player.clone(), chat.clone()))
    );
    assert_eq!(page.fixture_current_channel().as_deref(), Some("alpha"));
    set_old();
    page.refresh_twitch_points(&scope, &urls, start + std::time::Duration::from_secs(59));
    assert!(!page.points.running(), "too early");
    assert_eq!(row(1), "430");
    page.refresh_twitch_points(&scope, &urls, start + std::time::Duration::from_secs(60));
    assert!(page.points.running(), "refresh is due at 60 seconds");
    fixture_wait("second refresh updates beta without a click", &|| {
        row(1) == "521"
    });
    fixture_wait("second refresh settled", &|| !page.points.running());
    assert_eq!(page.balance_rows.borrow()[1].1.value.text(), "521 pts");
    assert_eq!(
        page.fixture_balance(),
        Some(731),
        "background amount cannot replace current chat"
    );
    if let Some(dir) = std::env::var_os("FIXTURE_CAPTURE_DIR") {
        fixture_quiet(150);
        let file = std::path::PathBuf::from(dir).join("list-balance.png");
        assert!(
            std::process::Command::new("/usr/bin/grim")
                .arg(file)
                .status()
                .unwrap()
                .success()
        );
    }
    eprintln!("ROWS first=521 t59=430 t60=521 current=731 same_media=true");
    set_old();
    page.refresh_twitch_points(&scope, &urls, start + std::time::Duration::from_secs(120));
    fixture_quiet(90);
    status.document_token = Some("doc-b".into());
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    fixture_wait("changed document discards the late amount", &|| {
        !page.points.running()
    });
    assert_eq!(row(1), "430");
    eprintln!("ROWS stale_document=ignored");
    status.document_token = Some(scope.document_token.clone());
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    page.refresh_twitch_points(&scope, &urls, start + std::time::Duration::from_secs(180));
    fixture_quiet(80);
    page.remember_points(&beta, 1540);
    page.paint_saved_balance(&beta);
    fixture_wait("newer sample takes priority", &|| !page.points.running());
    assert_eq!(row(1), "1.540");
    eprintln!("ROWS newer_sample=preserved");
    page.fixture_hold_chat_balance();
    fixture_wait("hold a sample from account 1", &|| {
        page.fixture_held_chat_balance() == Some(731)
    });
    let second = webkit6::NetworkSession::new_ephemeral();
    page.fixture_account_session(2, second.clone());
    page.refresh_twitch_points(&scope, &urls, start + std::time::Duration::from_secs(240));
    assert!(page.points.running());
    assert!(page.select_account(2));
    assert!(!page.points.running());
    page.fixture_select_stream("twitch", "beta");
    page.fixture_deliver_chat_balance();
    assert_eq!(footer.caption.text(), "beta");
    assert_ne!(footer.status.text(), "Ganho agora", "stale gain leaked to another account");
    let (player_two, chat_two) = page.fixture_default_views().unwrap();
    assert_eq!(player_two.network_session(), Some(second.clone()));
    assert_eq!(chat_two.network_session(), Some(second));
    assert!(player.parent().is_none());
    fixture_wait("second account popout loaded", &|| {
        !chat_two.is_loading()
            && chat_two
                .uri()
                .as_deref()
                .is_some_and(|u| u.contains("/popout/beta/"))
    });
    fixture_quiet(1200);
    assert_eq!(
        page.fixture_balance(),
        None,
        "no proof, no inherited points"
    );
    assert!(unavailable_balance(&page.balance_rows.borrow()[0].0));
    assert!(unavailable_balance(&page.balance_rows.borrow()[1].0));
    eprintln!("DIRECT_ACCOUNT_SWITCH stale_discarded=true no_anonymous_balance=true");
    page.fixture_clear_manual();
    // No chat is on screen. The list must handle both zero and explicit sign-out.
    page.select_account(1);
    page.set_auto_scope(1, Some((&scope.character, &scope.session)));
    let empty = Channel::named(Platform::Twitch, "empty").unwrap();
    let loggedout = Channel::named(Platform::Twitch, "loggedout").unwrap();
    page.set_catalog(&[empty.url(), loggedout.url()], &[], true);
    page.tabs[Platform::Twitch.index() + 1].emit_clicked();
    page.fixture_clear_manual();
    fixture_wait("original session", &|| {
        page.direct_points_session() == Some(session.clone())
    });
    page.remember_points(&empty, 521);
    page.paint_saved_balance(&empty);
    assert_eq!(row(0), "521");
    let now = std::time::Instant::now();
    page.refresh_twitch_points(&scope, &[empty.url()], now);
    assert!(page.points.running());
    fixture_wait("read zero on a closed channel", &|| !page.points.running());
    let zero = row(0);
    assert_eq!(page.historical_balance(&empty), Some(0));
    assert!(!unavailable_balance(&page.balance_rows.borrow()[0].0));
    assert!(page.balance_rows.borrow()[0].1.coin.get_visible());
    page.profile_recheck_fixture.borrow_mut()[0] =
        Some("<header><button data-a-target='login-button'>Log In</button></header>".into());
    page.refresh_twitch_points(
        &scope,
        &[loggedout.url()],
        now + std::time::Duration::from_secs(60),
    );
    fixture_wait("closed chat sign-out", &|| {
        !page.points.running() && !page.fixture_foreground_recheck_running()
    });
    eprintln!(
        "ROWS closed_chat previous=521 zero={zero} after_signout={} confirmed={} logged_out={}",
        row(0),
        page.direct_points_session().is_some(),
        page.twitch_logged_out.get()[0]
    );
    assert_eq!(zero, "0", "a confirmed zero supersedes a saved balance");
    assert_eq!(page.historical_balance(&empty), None, "signed-out rows must be cleared");
    assert!(unavailable_balance(&page.balance_rows.borrow()[0].0));
    let rows = page.balance_rows.borrow();
    assert_eq!(rows[0].1.value.text(), "0 pts");
    assert_eq!(rows[0].1.value.tooltip_text().as_deref(), Some("Saldo indisponível"));
    assert!(!rows[0].1.coin.get_visible());
    drop(rows);
    assert!(page.twitch_logged_out.get()[0]);
    assert!(page.direct_points_session().is_none());
    assert!(page.fixture_default_views().is_none());
    window.close();
}
