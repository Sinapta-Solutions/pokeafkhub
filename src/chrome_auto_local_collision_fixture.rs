#[test]
#[ignore = "Private Sway, WebKit and synthetic Auto profile"]
fn runtime_auto_manual_collision_is_local() {
    use crate::chrome_lives_auto::{Channel, Platform, Player, Scope, StartError};

    gtk::init().unwrap();
    let dir = std::env::temp_dir().join(format!("auto-collision-{}", std::process::id()));
    crate::private_dir(&dir).unwrap();
    let host = std::fs::File::create(dir.join("conta-1.lock")).unwrap();
    host.try_lock().unwrap();
    let scope = Scope {
        account: 1,
        character: "Fixture".into(),
        session: format!("{}:1", std::process::id()),
        document_href: "https://pokeafk.io/".into(),
        document_token: "old-doc".into(),
    };
    let mut status = Status::default();
    status.connected = true;
    status.character = Some(scope.character.clone());
    status.session = Some(scope.session.clone());
    status.document_href = Some(scope.document_href.clone());
    status.document_token = Some(scope.document_token.clone());
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    crate::chrome_restock::save_live_playback_preference(
        &dir,
        1,
        &scope.character,
        &scope.session,
        true,
    )
    .unwrap();

    let app = gtk::Application::new(None::<&str>, gtk::gio::ApplicationFlags::NON_UNIQUE);
    app.register(gtk::gio::Cancellable::NONE).unwrap();
    let game = gtk::ApplicationWindow::new(&app);
    game.set_default_size(1024, 760);
    game.present();
    build(&app, &dir, None);
    let h = CURRENT.with(|value| value.borrow_mut().take().unwrap());
    h.lives.fixture_auto_html(1, "<title>synthetic</title><h1>Profile Settings</h1><label id='l' for='u'>Username</label><input id='u' aria-labelledby='l' value='fixture_twitch' disabled>");

    let wait = |name: &str, ready: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(15);
        while !ready() && Instant::now() < end {
            while gtk::glib::MainContext::default().pending() {
                gtk::glib::MainContext::default().iteration(false);
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(ready(), "timeout {name}");
    };
    wait("current synthetic account proof", &|| {
        h.lives.auto_twitch_confirmation(&dir, 1).is_some()
    });
    h.nav
        .iter()
        .find(|(route, _)| *route == "lives")
        .unwrap()
        .1
        .emit_clicked();
    wait("Lives", &|| h.lives.root.is_mapped());
    h.lives.fixture_select_alpha();
    let (manual, chat) = h.lives.fixture_default_views().unwrap();
    wait("manual player and chat loaded", &|| {
        !manual.is_loading()
            && !chat.is_loading()
            && manual.title().as_deref() == Some("video-neutral")
    });
    let channel = |name| Channel {
        platform: Platform::Twitch,
        url: format!("https://www.twitch.tv/{name}"),
    };

    let mut player = AutoRuntimePlayer {
        lives: Rc::downgrade(&h.lives),
        dir: dir.clone(),
        stage_available: true,
        retry_after: Default::default(),
        fail_close: Rc::new(Cell::new(false)),
    };
    assert!(matches!(
        player.start(&scope, &channel("alpha")),
        Err(StartError::LocalNoEffect(()))
    ));
    assert!(TEST_RUNTIME_MEDIA.with(|events| events.borrow().is_empty()));
    let mut beta = player
        .start(&scope, &channel("beta"))
        .expect("unrelated channel can mount");
    wait("beta player loaded", &|| {
        !beta.view.is_loading() && beta.view.title().as_deref() == Some("video-neutral")
    });
    assert_ne!(beta.view, manual);
    assert!(h.lives.fixture_view_uses_slot_session(1, &beta.view));

    player.stage_available = false;
    assert!(matches!(
        player.start(&scope, &channel("gamma")),
        Err(StartError::Unavailable(()))
    ));
    player.stage_available = true;
    status.document_token = Some("another-document".into());
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    assert!(matches!(
        player.start(&scope, &channel("gamma")),
        Err(StartError::Unavailable(()))
    ));
    assert_eq!(h.lives.fixture_default_views().unwrap(), (manual, chat));
    assert_eq!(TEST_RUNTIME_MEDIA.with(|events| events.borrow().len()), 1);
    player.close(&mut beta).unwrap();
    eprintln!(
        "AUTO_LOCAL_GTK selected_alpha=local_refusal beta=started stage=blocked document=blocked new_views=1 manual_same=true"
    );
    for window in app.windows() {
        window.close();
    }
    host.unlock().unwrap();
}

#[test]
#[ignore = "Private Sway, WebKit and synthetic Auto sessions"]
fn runtime_auto_manual_collision_matrix_is_local() {
    use crate::chrome_lives_auto::{Auto, AutoError, Channel, Platform, Scope, SessionConfirmation, Snapshot};
    use serde_json::Value;
    use std::collections::BTreeSet;

    gtk::init().unwrap();
    TEST_RUNTIME_MEDIA.with(|events| events.borrow_mut().clear());
    TEST_KICK_CONFIRMATION.with(|proof| proof.replace(None));
    let dir = std::env::temp_dir().join(format!("auto-collision-matrix-{}", std::process::id()));
    crate::private_dir(&dir).unwrap();
    let host = std::fs::File::create(dir.join("conta-1.lock")).unwrap();
    host.try_lock().unwrap();
    let scope = Scope {
        account: 1,
        character: "Fixture".into(),
        session: format!("{}:1", std::process::id()),
        document_href: "https://pokeafk.io/".into(),
        document_token: "old-doc".into(),
    };
    let mut status = Status::default();
    status.connected = true;
    status.character = Some(scope.character.clone());
    status.session = Some(scope.session.clone());
    status.document_href = Some(scope.document_href.clone());
    status.document_token = Some(scope.document_token.clone());
    let status_path = dir.join("conta-1-status.json");
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    crate::chrome_restock::save_live_playback_preference(
        &dir, 1, &scope.character, &scope.session, true,
    ).unwrap();

    let app = gtk::Application::new(None::<&str>, gtk::gio::ApplicationFlags::NON_UNIQUE);
    app.register(gtk::gio::Cancellable::NONE).unwrap();
    let game = gtk::ApplicationWindow::new(&app);
    game.set_default_size(1024, 760);
    game.present();
    build(&app, &dir, None);
    let h = CURRENT.with(|value| value.borrow_mut().take().unwrap());
    h.lives.fixture_auto_html(1, "<title>synthetic</title><h1>Profile Settings</h1><label id='l' for='u'>Username</label><input id='u' aria-labelledby='l' value='fixture_twitch' disabled>");

    let wait = |name: &str, ready: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(18);
        while !ready() && Instant::now() < end {
            while gtk::glib::MainContext::default().pending() {
                gtk::glib::MainContext::default().iteration(false);
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(ready(), "timeout {name}");
    };
    let sample = |view: &webkit6::WebView| -> Value {
        let result = Rc::new(RefCell::new(None));
        let pending = result.clone();
        view.evaluate_javascript(
            "JSON.stringify((()=>{const v=document.querySelector('video');return {stream:document.body.dataset.stream||'',time:v.currentTime,frames:v.getVideoPlaybackQuality().totalVideoFrames,paused:v.paused,origin:performance.timeOrigin}})())",
            None, None, gtk::gio::Cancellable::NONE,
            move |value| { pending.replace(Some(value.unwrap().to_str().to_string())); },
        );
        wait("stream identity and playback sample", &|| result.borrow().is_some());
        serde_json::from_str(&result.borrow_mut().take().unwrap()).unwrap()
    };
    let wait_playing = |view: &webkit6::WebView, name: &str| {
        wait(name, &|| {
            let data = sample(view);
            data["frames"].as_u64().unwrap_or(0) > 5 && data["paused"] == false
        });
    };
    let active_auto = |account: u8| TEST_RUNTIME_MEDIA.with(|events| events.borrow().iter()
        .filter(|event| event.0 && event.1 == account && !event.2.starts_with("manual:"))
        .filter_map(|event| event.3.upgrade().map(|view| (event.2.clone(), view)))
        .filter(|(_, view)| view.parent().is_some() && view.uri().as_deref() != Some("about:blank"))
        .collect::<Vec<_>>());
    let event_counts = |account: u8| TEST_RUNTIME_MEDIA.with(|events| (
        events.borrow().iter().filter(|event| event.0 && event.1 == account && !event.2.starts_with("manual:")).count(),
        events.borrow().iter().filter(|event| !event.0 && event.1 == account && !event.2.starts_with("manual:")).count(),
    ));
    let trace_events = |case: &str, account: u8, cursor: &mut usize, auto_before: usize, manual_before: usize| {
        let events = TEST_RUNTIME_MEDIA.with(|items| items.borrow().iter().filter(|event| event.1 == account).skip(*cursor)
            .map(|event| (event.0, event.2.clone(), event.3.clone())).collect::<Vec<_>>());
        let mut active = auto_before;
        let mut manual = manual_before;
        for (started, url, view) in &events {
            if url.starts_with("manual:") {
                if *started { manual += 1; } else { manual = manual.saturating_sub(1); }
            } else if *started { active += 1; } else { active = active.saturating_sub(1); }
            let parented = view.upgrade().is_some_and(|view| view.parent().is_some());
            eprintln!("AUTO_LOCAL_MATRIX event={} case={case} url={url} auto={active} manual={manual} total={} parented={parented}", if *started {"mount"} else {"drop"}, active + manual);
        }
        *cursor += events.len();
        active
    };
    let trace_manual_drop = |case: &str, cursor: &mut usize| {
        trace_events(case, 1, cursor, active_auto(1).len(), 1);
    };
    let observe = |case: &str, manual: Option<(&webkit6::WebView, &str)>| -> (Vec<String>, usize, usize) {
        let autos = active_auto(1);
        let mut identities = Vec::new();
        if let Some((view, expected)) = manual {
            wait_playing(view, "manual fixture frames");
            let data = sample(view);
            assert_eq!(data["stream"].as_str(), Some(expected), "manual stream identity for {case}");
            assert!(data["frames"].as_u64().unwrap() > 5 && !data["paused"].as_bool().unwrap());
            assert!(h.lives.fixture_view_uses_slot_session(1, view));
            identities.push(expected.to_owned());
        }
        for (url, view) in &autos {
            let expected = url.strip_prefix("https://www.twitch.tv/").map(|name| format!("twitch/{name}"))
                .or_else(|| url.strip_prefix("https://kick.com/").map(|name| format!("kick/{name}")))
                .expect("Auto URL must name a fixture stream");
            wait_playing(view, "Auto fixture frames");
            let data = sample(view);
            assert_eq!(data["stream"].as_str(), Some(expected.as_str()), "served identity for {url}");
            assert!(data["frames"].as_u64().unwrap() > 5 && !data["paused"].as_bool().unwrap());
            assert!(h.lives.fixture_view_uses_slot_session(1, view));
            identities.push(expected);
        }
        let twitch = identities.iter().filter(|identity| identity.starts_with("twitch/")).count();
        let kick = identities.iter().filter(|identity| identity.starts_with("kick/")).count();
        let unique = identities.iter().collect::<BTreeSet<_>>().len();
        eprintln!("AUTO_LOCAL_MATRIX checkpoint={case} account=1 manual={} auto={} total={} twitch={twitch} kick={kick} unique={unique} identities={identities:?} session={} document={}", manual.is_some() as usize, autos.len(), identities.len(), scope.session, scope.document_token);
        (identities, twitch, kick)
    };
    let load_manual = |provider: &str, name: &str, previous: Option<(&webkit6::WebView, &str, &str)>| -> (webkit6::WebView, webkit6::WebView) {
        h.lives.fixture_select_stream(provider, name);
        wait("manual selection mounted", &|| h.lives.fixture_current_channel().as_deref() == Some(name)
            && h.lives.fixture_default_views().is_some_and(|(view, _)| previous.map_or(true, |old| &view != old.0)));
        let (manual, chat) = h.lives.fixture_default_views().unwrap();
        if let Some((old, old_provider, old_name)) = previous {
            wait("previous manual views dropped", &|| old.parent().is_none());
            super::fixture_manual_media_event(false, 1, &format!("https://{}/{}", if old_provider == "twitch" { "www.twitch.tv" } else { "kick.com" }, old_name), old);
        }
        super::fixture_manual_media_event(true, 1, &format!("https://{}/{}", if provider == "twitch" { "www.twitch.tv" } else { "kick.com" }, name), &manual);
        wait("manual player and chat loaded", &|| !manual.is_loading() && !chat.is_loading()
            && manual.title().as_deref() == Some("video-neutral"));
        manual.load_uri(&format!("http://127.0.0.1:18765/player.html?stream={provider}/{name}"));
        wait("manual server identity loaded", &|| !manual.is_loading() && manual.title().as_deref() == Some("video-neutral"));
        eprintln!("AUTO_LOCAL_MATRIX event=manual_mount provider={provider} channel={name} player_parented={} chat_parented={} selected={:?}", manual.parent().is_some(), chat.parent().is_some(), h.lives.fixture_current_channel());
        (manual, chat)
    };
    let wait_auto = |account: u8, count: usize, name: &str| {
        wait(name, &|| active_auto(account).len() == count && active_auto(account).iter().all(|(_, view)|
            !view.is_loading() && view.title().as_deref() == Some("video-neutral")));
    };
    let off_and_preserved = |auto: &Rc<RefCell<Auto<AutoRuntimePlayer>>>, case: &str, at: u64,
        manual: &webkit6::WebView, chat: &webkit6::WebView, provider: &str, name: &str, cursor: &mut usize| {
        let before_auto = active_auto(1).len();
        let (_, closes_before) = event_counts(1);
        auto.borrow_mut().reconcile(1, None, at).unwrap();
        wait("Auto OFF closes only Auto views", &|| active_auto(1).is_empty() && event_counts(1).1 >= closes_before + before_auto);
        let traced = trace_events(case, 1, cursor, before_auto, 1);
        assert_eq!(traced, 0);
        assert_eq!(h.lives.fixture_default_views().unwrap(), (manual.clone(), chat.clone()));
        assert_eq!(h.lives.fixture_current_channel().as_deref(), Some(name));
        assert!(manual.parent().is_some() && chat.parent().is_some());
        let data = sample(manual);
        assert_eq!(data["stream"].as_str(), Some(format!("{provider}/{name}").as_str()));
        assert!(h.lives.fixture_view_uses_slot_session(1, manual));
        eprintln!("AUTO_LOCAL_MATRIX checkpoint={case}_OFF manual_preserved=true same_player=true same_chat=true auto=0 identity={:?}", data["stream"]);
    };

    wait("synthetic Twitch proof", &|| h.lives.auto_twitch_confirmation(&dir, 1).is_some());
    h.nav.iter().find(|(route, _)| *route == "lives").unwrap().1.emit_clicked();
    wait("Lives page", &|| h.lives.root.is_mapped());
    let now = UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
    let deadline = now + 300_000;
    TEST_KICK_CONFIRMATION.with(|proof| proof.replace(Some(SessionConfirmation {
        scope: scope.clone(), platform: Platform::Kick, valid_until: deadline,
    })));
    let channels = [
        (Platform::Twitch, "https://www.twitch.tv/alpha"),
        (Platform::Twitch, "https://www.twitch.tv/beta"),
        (Platform::Twitch, "https://www.twitch.tv/gamma"),
        (Platform::Kick, "https://kick.com/alpha"),
        (Platform::Kick, "https://kick.com/beta"),
        (Platform::Kick, "https://kick.com/gamma"),
    ].into_iter().map(|(platform, url)| Channel { platform, url: url.into() }).collect();
    let mut snapshot = Snapshot {
        current: scope.clone(), catalog_scope: scope.clone(), preference_enabled: true,
        bridge_valid_until: deadline, twitch_catalog_valid_until: Some(deadline), kick_catalog_valid_until: Some(deadline),
        twitch_session: Some(SessionConfirmation { scope: scope.clone(), platform: Platform::Twitch, valid_until: deadline }),
        kick_session: Some(SessionConfirmation { scope: scope.clone(), platform: Platform::Kick, valid_until: deadline }),
        channels,
        manual: None,
    };
    let mut catalog = LiveCatalogAccount::default();
    catalog.sync_scope(&dir, LiveListScope::current(1, &status));
    let urls = |platform| snapshot.channels.iter()
        .filter(|channel| channel.platform == platform).map(|channel| channel.url.clone()).collect();
    assert!(catalog.merge(LiveDiscoveryResult {
        id: "manual-capacity".into(), account: 1, session: scope.session.clone(),
        expires: deadline / 1_000, document_href: scope.document_href.clone(),
        document_token: scope.document_token.clone(), status: LiveDiscoveryStatus::Complete,
        restored: true, twitch: urls(Platform::Twitch), kick: urls(Platform::Kick), viewers: Default::default(),
        platform_captured_at: crate::chrome_restock::LiveCatalogTimes { twitch: Some(now), kick: Some(now) },
    }));
    let snapshot_manual = |provider: &str, name: &str| {
        let current = auto_snapshot(&dir, 1, &catalog, &h.lives, now).expect("current native scope and catalog");
        let manual = current.manual.expect("mapped manual selection must be visible to Auto");
        let expected = if provider == "twitch" {
            (Platform::Twitch, format!("https://www.twitch.tv/{name}"))
        } else {
            (Platform::Kick, format!("https://kick.com/{name}"))
        };
        assert_eq!((manual.platform, &manual.url), (expected.0, &expected.1));
        assert_eq!(current.current, scope);
        eprintln!("AUTO_LOCAL_MATRIX checkpoint=manual_snapshot provider={provider} channel={name} scope=current");
        Some(manual)
    };
    assert!(auto_snapshot(&dir, 1, &catalog, &h.lives, now).unwrap().manual.is_none());
    let fail_close = Rc::new(Cell::new(false));
    let auto = Rc::new(RefCell::new(Auto::new(AutoRuntimePlayer {
        lives: Rc::downgrade(&h.lives),
        dir: dir.clone(),
        stage_available: true,
        retry_after: Default::default(),
        fail_close: fail_close.clone(),
    })));
    let admission_auto = auto.clone();
    let admission_dir = dir.clone();
    h.lives.set_auto_manual_admission(move |account, twitch, url| {
        let status = crate::chrome_restock::load_lives_status(&admission_dir, account);
        let scope = LiveListScope::current(account, &status).map(|scope| Scope {
            account, character: scope.character, session: scope.session,
            document_href: scope.href, document_token: scope.token,
        });
        let channel = Channel {
            platform: if twitch { Platform::Twitch } else { Platform::Kick },
            url: url.to_owned(),
        };
        admission_auto.borrow_mut().prepare_manual(account, scope.as_ref(), &channel)
            .map_err(|error| format!("{error:?}"))
    });

    let scope_b = Scope {
        account: 2, character: "FixtureB".into(), session: format!("{}:2", std::process::id()),
        document_href: "https://pokeafk.io/".into(), document_token: "doc-b".into(),
    };
    let host_b = std::fs::File::create(dir.join("conta-2.lock")).unwrap();
    host_b.try_lock().unwrap();
    let mut status_b = Status::default();
    status_b.connected = true; status_b.character = Some(scope_b.character.clone());
    status_b.session = Some(scope_b.session.clone()); status_b.document_href = Some(scope_b.document_href.clone());
    status_b.document_token = Some(scope_b.document_token.clone());
    crate::chrome_restock::fixture_write_live_document(&dir, 2, &status_b).unwrap();
    crate::chrome_restock::save_live_playback_preference(&dir, 2, &scope_b.character, &scope_b.session, true).unwrap();
    h.lives.fixture_auto_html(2, "<title>synthetic</title><h1>Profile Settings</h1><label id='l' for='u'>Username</label><input id='u' aria-labelledby='l' value='fixture_beta' disabled>");
    let statuses: [_; 4] = std::array::from_fn(|index| crate::chrome_restock::load_lives_status(&dir, index as u8 + 1));
    wait("Twitch verification queue idle", &|| h.lives.fixture_auto_work().is_none() && !h.lives.fixture_foreground_recheck_running());
    h.lives.fixture_auto_due(2);
    h.lives.fixture_auto_cursor(2);
    h.lives.tick_auto_twitch(&dir, &statuses, true);
    wait("synthetic account B Twitch proof", &|| h.lives.auto_twitch_confirmation(&dir, 2).is_some());
    let mut snapshot_b = snapshot.clone();
    snapshot_b.current = scope_b.clone(); snapshot_b.catalog_scope = scope_b.clone();
    snapshot_b.channels.retain(|channel| channel.platform == Platform::Twitch);
    snapshot_b.kick_session = None; snapshot_b.kick_catalog_valid_until = None;
    snapshot_b.twitch_session = Some(SessionConfirmation { scope: scope_b.clone(), platform: Platform::Twitch, valid_until: deadline });
    let mut violations = Vec::new();
    let mut cursor_a = 0usize;
    let mut cursor_b = 0usize;

    auto.borrow_mut().reconcile(2, Some(&snapshot_b), now).unwrap();
    wait_auto(2, 2, "account B has two independent Twitch views");
    assert!(active_auto(2).iter().all(|(_, view)| h.lives.fixture_view_uses_slot_session(2, view)));
    trace_events("account_B_start", 2, &mut cursor_b, 0, 0);

    // Manual A before Auto reserves one Twitch slot before reconciliation.
    let (manual_a, chat_a) = load_manual("twitch", "alpha", None);
    snapshot.manual = snapshot_manual("twitch", "alpha");
    let mut local_refusals = 0usize;
    for attempt in 0..3u64 {
        let before_auto = active_auto(1).len();
        let outcome = auto.borrow_mut().reconcile(1, Some(&snapshot), now + attempt);
        let local = matches!(outcome, Err(AutoError::LocalNoEffect(())));
        if local { local_refusals += 1; }
        let active_after = trace_events("manual_A_before_Auto", 1, &mut cursor_a, before_auto, if attempt == 0 { 0 } else { 1 });
        eprintln!("AUTO_LOCAL_MATRIX reconcile=manual_A_before_Auto attempt={} local_refusal={local} auto={active_after} manual=1 total={}", attempt + 1, active_after + 1);
    }
    wait_auto(1, 3, "manual A plus one Twitch and two Kick Auto views");
    let (ids, twitch, kick) = observe("manual_A_before_Auto", Some((&manual_a, "twitch/alpha")));
    if local_refusals > 1 { violations.push(format!("manual A retry repeated local refusal {local_refusals} times")); }
    if twitch != 2 || kick != 2 || ids.len() != 4 { violations.push("manual A before Auto did not stay at 2+2".into()); }
    off_and_preserved(&auto, "manual_A_before_Auto", now + 4, &manual_a, &chat_a, "twitch", "alpha", &mut cursor_a);
    assert_eq!(active_auto(2).len(), 2, "account A OFF must not close account B");

    // Manual C before Auto excludes C from the Auto candidates and still fills only one Twitch slot.
    let (manual_c, chat_c) = load_manual("twitch", "gamma", Some((&manual_a, "twitch", "alpha")));
    snapshot.manual = snapshot_manual("twitch", "gamma");
    wait("previous manual A detached", &|| manual_a.parent().is_none() && chat_a.parent().is_none()
        && manual_a.uri().as_deref() == Some("about:blank"));
    let before_auto = active_auto(1).len();
    auto.borrow_mut().reconcile(1, Some(&snapshot), now + 5).unwrap();
    let started = trace_events("manual_C_before_Auto", 1, &mut cursor_a, before_auto, 1);
    wait_auto(1, 3, "manual C plus one Twitch and two Kick Auto views");
    let (ids, twitch, kick) = observe("manual_C_before_Auto", Some((&manual_c, "twitch/gamma")));
    if twitch != 2 || kick != 2 || ids.len() != 4 { violations.push(format!("manual C before Auto violated 2+2: {} videos (Twitch={twitch}, Kick={kick})", ids.len())); }
    assert_eq!(started, 3);
    off_and_preserved(&auto, "manual_C_before_Auto", now + 6, &manual_c, &chat_c, "twitch", "gamma", &mut cursor_a);

    // Auto before manual A closes the duplicate Auto handle before creating manual A.
    let cleared_c = h.lives.fixture_clear_manual().unwrap();
    wait("manual C dropped before Auto-first", &|| cleared_c.0.parent().is_none() && cleared_c.1.parent().is_none()
        && cleared_c.0.uri().as_deref() == Some("about:blank"));
    assert!(h.lives.fixture_default_views().is_none() && h.lives.fixture_current_channel().is_none());
    super::fixture_manual_media_event(false, 1, "https://www.twitch.tv/gamma", &cleared_c.0);
    trace_manual_drop("manual_C_clear", &mut cursor_a);
    snapshot.manual = None;
    let before_auto = active_auto(1).len();
    auto.borrow_mut().reconcile(1, Some(&snapshot), now + 7).unwrap();
    let started = trace_events("Auto_before_manual_A", 1, &mut cursor_a, before_auto, 0);
    wait_auto(1, 4, "Auto-first A case has four Auto views");
    let (auto_ids, _, _) = observe("Auto_before_manual_A_before_selection", None);
    assert_eq!(auto_ids.len(), 4);
    let (manual_after_auto_a, chat_after_auto_a) = load_manual("twitch", "alpha", None);
    let after_admission = trace_events("Auto_before_manual_A_admission", 1, &mut cursor_a, active_auto(1).len() + 1, 0);
    assert_eq!(after_admission, 3);
    snapshot.manual = snapshot_manual("twitch", "alpha");
    auto.borrow_mut().reconcile(1, Some(&snapshot), now + 8).unwrap();
    let (ids, twitch, kick) = observe("Auto_before_manual_A", Some((&manual_after_auto_a, "twitch/alpha")));
    let unique = ids.iter().collect::<BTreeSet<_>>().len();
    if twitch != 2 || kick != 2 || ids.len() != 4 { violations.push(format!("Auto before manual A violated 2+2: {} videos (Twitch={twitch}, Kick={kick})", ids.len())); }
    if unique != ids.len() { violations.push(format!("Auto before manual A duplicated identity: {ids:?}")); }
    assert_eq!(started, 4);
    assert_eq!(active_auto(2).len(), 2, "manual reservation on A must preserve B's views");
    off_and_preserved(&auto, "Auto_before_manual_A", now + 9, &manual_after_auto_a, &chat_after_auto_a, "twitch", "alpha", &mut cursor_a);

    // Auto before manual C frees one Twitch slot before the manual player is published.
    let cleared_a = h.lives.fixture_clear_manual().unwrap();
    wait("manual A dropped before Auto-first C", &|| cleared_a.0.parent().is_none() && cleared_a.1.parent().is_none()
        && cleared_a.0.uri().as_deref() == Some("about:blank"));
    super::fixture_manual_media_event(false, 1, "https://www.twitch.tv/alpha", &cleared_a.0);
    trace_manual_drop("manual_A_clear", &mut cursor_a);
    snapshot.manual = None;
    let before_auto = active_auto(1).len();
    auto.borrow_mut().reconcile(1, Some(&snapshot), now + 10).unwrap();
    let started = trace_events("Auto_before_manual_C", 1, &mut cursor_a, before_auto, 0);
    wait_auto(1, 4, "Auto-first C case has four Auto views");
    let (auto_ids, _, _) = observe("Auto_before_manual_C_before_selection", None);
    assert_eq!(auto_ids.len(), 4);
    let (manual_after_auto_c, chat_after_auto_c) = load_manual("twitch", "gamma", None);
    let after_admission = trace_events("Auto_before_manual_C_admission", 1, &mut cursor_a, active_auto(1).len() + 1, 0);
    assert_eq!(after_admission, 3);
    snapshot.manual = snapshot_manual("twitch", "gamma");
    auto.borrow_mut().reconcile(1, Some(&snapshot), now + 11).unwrap();
    let (ids, twitch, kick) = observe("Auto_before_manual_C", Some((&manual_after_auto_c, "twitch/gamma")));
    if twitch != 2 || kick != 2 || ids.len() != 4 { violations.push(format!("Auto before manual C violated 2+2: {} videos (Twitch={twitch}, Kick={kick})", ids.len())); }
    assert_eq!(started, 4);
    off_and_preserved(&auto, "Auto_before_manual_C", now + 12, &manual_after_auto_c, &chat_after_auto_c, "twitch", "gamma", &mut cursor_a);

    // The inverse provider obeys the same cap and preserves the same manual player/chat on OFF.
    let cleared_gamma = h.lives.fixture_clear_manual().unwrap();
    wait("manual C dropped before Kick order", &|| cleared_gamma.0.parent().is_none() && cleared_gamma.1.parent().is_none());
    super::fixture_manual_media_event(false, 1, "https://www.twitch.tv/gamma", &cleared_gamma.0);
    trace_manual_drop("manual_C_clear_for_Kick", &mut cursor_a);
    snapshot.manual = None;
    auto.borrow_mut().reconcile(1, Some(&snapshot), now + 13).unwrap();
    let kick_started = trace_events("Auto_before_manual_Kick", 1, &mut cursor_a, 0, 0);
    assert_eq!(kick_started, 4);
    let (manual_kick, chat_kick) = load_manual("kick", "gamma", None);
    let kick_after_admission = trace_events("Auto_before_manual_Kick_admission", 1, &mut cursor_a, active_auto(1).len() + 1, 0);
    assert_eq!(kick_after_admission, 3);
    snapshot.manual = snapshot_manual("kick", "gamma");
    auto.borrow_mut().reconcile(1, Some(&snapshot), now + 14).unwrap();
    let (kick_ids, twitch, kick) = observe("Auto_before_manual_Kick", Some((&manual_kick, "kick/gamma")));
    assert_eq!((twitch, kick, kick_ids.len()), (2, 2, 4));
    assert_eq!(kick_ids.iter().collect::<BTreeSet<_>>().len(), kick_ids.len());
    off_and_preserved(&auto, "Auto_before_manual_Kick", now + 15, &manual_kick, &chat_kick, "kick", "gamma", &mut cursor_a);

    // A failed close leaves its WebView tracked and visible; neither manual admission nor Auto OFF can start over it.
    let cleared_kick = h.lives.fixture_clear_manual().unwrap();
    wait("manual Kick dropped before close uncertainty", &|| cleared_kick.0.parent().is_none() && cleared_kick.1.parent().is_none());
    super::fixture_manual_media_event(false, 1, "https://kick.com/gamma", &cleared_kick.0);
    trace_manual_drop("manual_Kick_clear", &mut cursor_a);
    snapshot.manual = None;
    auto.borrow_mut().reconcile(1, Some(&snapshot), now + 16).unwrap();
    trace_events("close_uncertainty_start", 1, &mut cursor_a, 0, 0);
    let starts_before_close_failure = event_counts(1).0;
    fail_close.set(true);
    h.lives.fixture_select_stream("twitch", "alpha");
    assert!(h.lives.fixture_current_channel().is_none() && h.lives.fixture_default_views().is_none(), "manual selection must wait for a confirmed Auto close");
    assert_eq!(active_auto(1).len(), 4);
    assert_eq!(auto.borrow_mut().reconcile(1, None, now + 17), Err(AutoError::Close(())));
    assert_eq!(auto.borrow_mut().reconcile(2, Some(&snapshot_b), now + 17), Ok(()), "account B remains independent");
    assert_eq!(active_auto(1).len(), 4);
    assert_eq!(event_counts(1).0, starts_before_close_failure, "no new Auto mount under close lock");
    fail_close.set(false);
    auto.borrow_mut().reconcile(1, None, now + 18).unwrap();
    wait_auto(1, 0, "confirmed close retry clears Auto handles");
    trace_events("close_uncertainty_recovered", 1, &mut cursor_a, 4, 0);

    // A document swap before the next timer refuses manual admission against uncertain Auto ownership.
    auto.borrow_mut().reconcile(1, Some(&snapshot), now + 19).unwrap();
    trace_events("document_swap_start", 1, &mut cursor_a, 0, 0);
    let starts_before_swap = event_counts(1).0;
    status.document_token = Some("new-doc".into());
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    h.lives.fixture_select_stream("twitch", "alpha");
    assert!(h.lives.fixture_current_channel().is_none() && h.lives.fixture_default_views().is_none(), "stale Auto scope must not authorize manual admission");
    assert_eq!(active_auto(1).len(), 4, "scope uncertainty preserves the current safe presentation");
    assert_eq!(event_counts(1).0, starts_before_swap, "scope uncertainty cannot publish a competing view");
    auto.borrow_mut().reconcile(1, None, now + 20).unwrap();
    wait_auto(1, 0, "document swap closes old scoped views");
    trace_events("document_swap_close", 1, &mut cursor_a, 4, 0);
    assert_eq!(active_auto(2).len(), 2, "document swap on A must not disturb B");

    auto.borrow_mut().reconcile(2, None, now + 21).unwrap();
    wait_auto(2, 0, "account B closes independently");
    trace_events("account_B_OFF", 2, &mut cursor_b, 2, 0);

    let final_status: Status = serde_json::from_slice(&std::fs::read(&status_path).unwrap()).unwrap();
    assert_eq!(final_status.document_token.as_deref(), Some("new-doc"), "document swap is observed before an Auto timer");
    let media_views = TEST_RUNTIME_MEDIA.with(|events| events.borrow().iter()
        .filter_map(|event| event.3.upgrade()).collect::<Vec<_>>());
    wait("fixture WebViews finish their blank close", &|| media_views.iter().all(|view|
        view.parent().is_none() && !view.is_loading() && view.uri().as_deref() == Some("about:blank")));
    drop(media_views);
    super::fixture_stop_auto_tick();
    wait("Auto timer releases its Lives page", &super::fixture_auto_tick_stopped);
    TEST_KICK_CONFIRMATION.with(|proof| proof.replace(None));
    for window in app.windows() {
        window.set_child(gtk::Widget::NONE);
        app.remove_window(&window);
        window.close();
    }
    host.unlock().unwrap();
    host_b.unlock().unwrap();
    drop((h, game, auto));
    eprintln!("AUTO_LOCAL_MATRIX result={} violations={violations:?} local_refusals={local_refusals} orders=5 account_b=true document_swap=true close_uncertainty=true runner_isolated=true", if violations.is_empty() { "GREEN" } else { "RED" });
    assert!(violations.is_empty(), "L6 manual/Auto limit contract failed: {violations:?}");
}
