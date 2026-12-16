fn twitch_action(root: &impl IsA<gtk::Widget>, title: &str) -> gtk::Button {
    let mut pending = vec![root.as_ref().clone()];
    while let Some(w) = pending.pop() {
        if let Some(b) = w.downcast_ref::<gtk::Button>().filter(|b| b.tooltip_text().as_deref() == Some(title)) {
            return b.clone();
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            child = c.next_sibling();
            pending.push(c);
        }
    }
    panic!("Missing action {title}")
}

#[test]
#[ignore = "private GTK/WebKit, local document"]
fn idleterino_direct_preserves_single_video_wait() {
    use webkit6::prelude::*;
    gtk::init().unwrap();
    let _drain = DrainWebKit;
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
    page.tabs[2].emit_clicked();
    assert!(!page.twitch_pair.get());
    let session = webkit6::NetworkSession::new_ephemeral();
    let view = Media::new_view(&session);
    page.attach_video(&view, 1);
    view.set_visible(true);
    view.load_html("<!doctype html><title>ready</title>", None);
    assert!(view.is_loading());
    page.refresh_previews();
    assert!(page.single_video_cover.is_pending());
    fixture_wait("local video document", &|| !view.is_loading());
    assert!(!page.single_video_cover.is_pending());
    page.player.root.remove_overlay(&view);
}

#[test]
#[ignore = "private GTK/WebKit, two loopback origins"]
fn idleterino_direct_switches_channels() {
    use webkit6::prelude::*;
    gtk::init().unwrap();
    let _drain = DrainWebKit;
    let css = gtk::CssProvider::new();
    css.load_from_data(STYLE);
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let session = webkit6::NetworkSession::new_ephemeral();
    let dir = std::env::temp_dir().join(format!("pk-direct-{}/automacao", std::process::id()));
    crate::private_dir(&dir).unwrap();
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), Some(&dir));
    page.enable_media(&dir);
    page.fixture_account_session(1, session.clone());
    let stage = gtk::Overlay::new();
    let parked = gtk::Box::new(gtk::Orientation::Vertical, 0);
    stage.set_child(Some(&parked));
    let root = gtk::Overlay::new();
    root.set_child(Some(&stage));
    root.add_overlay(&page.root);
    root.set_measure_overlay(&page.root,true);
    page.set_video_parking(parked);
    page.set_auto_video_parking(stage);
    let window = gtk::Window::builder()
        .default_width(1250)
        .default_height(820)
        .child(&root)
        .build();
    window.present();
    fixture_wait("allocated panels", &|| page.player.root.width() >= 160);
    eprintln!("TWITCH_PANELS page={} video={}", page.root.width(), page.player.root.width());
    fixture_confirm_twitch(&page, "fixture_viewer");
    let owner = page.twitch_owner(1).unwrap();
    let channels = ["alpha", "beta", "gamma"].map(|name| format!("https://www.twitch.tv/{name}"));
    fixture_twitch_feed(&page, 1, &channels);
    page.fixture_auto_html(1, "<h1>Profile Settings</h1><label id='label' for='field'>Username</label><input id='field' aria-labelledby='label' value='fixture_viewer' disabled>");
    let recheck = || {
        page.recheck_twitch_profile();
        fixture_wait("same verified Twitch profile", &|| !page.fixture_foreground_recheck_running()
            && page.twitch_owner(1).as_ref() == Some(&owner));
    };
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
    let ([switch, peer], _, [link, other_link]) = page.fixture_preview_mode();
    assert!(switch.is_mapped() && !peer.is_mapped());
    assert!(link.is_mapped() && !other_link.is_mapped());
    assert_eq!(switch.tooltip_text().as_deref(), Some("Ver vídeo"));
    assert!(!switch.is_active());
    switch.emit_clicked();
    assert_eq!(switch.tooltip_text().as_deref(), Some("Ver foto"));
    let mut previous: Option<(webkit6::WebView, webkit6::WebView)> = None;
    for (slug, balance) in [("alpha", 731), ("beta", 521), ("alpha", 731)] {
        if previous.is_some() {
            page.fixture_existing_stream_button("twitch", slug)
                .emit_clicked();
            assert_eq!(page.fixture_balance(), None);
            assert_eq!(switch.is_active(), slug == "alpha", "mode follows each channel");
            if !switch.is_active() {
                switch.emit_clicked();
            }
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
        if let Some(old) = &previous {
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
        if previous.is_none() && slug == "alpha" {
            let i = Platform::Twitch.index();
            let mut suspended = page.balance_login_suspended.get();
            suspended[i] = true;
            page.balance_login_suspended.set(suspended);
            page.refresh();
            assert!(!page.channel_tools.refresh.is_sensitive());
            let mut pending = page.balance_resume_revision.get();
            pending[i] = Some((1, page.chat_balance_revision.get().wrapping_sub(1)));
            page.balance_resume_revision.set(pending);
            page.resume_balance_after_chat_load(1, &chat);
            page.sync_twitch_list();
            assert!(page.channel_tools.refresh.is_sensitive());
            assert!(twitch_action(&page.list, "Fixar alpha").is_mapped());
        }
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
        footer.root.is_mapped() && footer.status.text() == "Ativo" && footer.elapsed() > 0
    });
    assert_eq!(footer.caption.text(), "alpha");
    page.watch_balance(2, &Channel::link("https://www.twitch.tv/alpha").unwrap(), 999);
    page.watch_balance(1, &Channel::link("https://www.twitch.tv/beta").unwrap(), 999);
    page.show_selection(false);
    assert_eq!(footer.status.text(), "Ativo");
    chat.evaluate_javascript(
        r#"document.querySelector('[data-test-selector="copo-balance-string"]').textContent='741'"#,
        None, None, gtk::gio::Cancellable::NONE, |result| { result.unwrap(); },
    );
    fixture_wait("only an observed balance increase resets the ring", &|| {
        page.fixture_balance() == Some(741)
            && footer.elapsed() <= 2
            && footer.metrics.text().contains("+10 pts")
    });
    assert!(footer.elapsed() <= 2);
    assert!(footer.metrics.text().contains("+10 pts"));
    assert!(!page.twitch_details.borrow()["alpha"].text().contains("+10 pts"));
    chat.evaluate_javascript(
        r#"document.querySelector('[data-test-selector="copo-balance-string"]').textContent='731'"#,
        None, None, gtk::gio::Cancellable::NONE, |result| { result.unwrap(); },
    );
    fixture_wait("balance decreased", &|| page.fixture_balance() == Some(731));
    assert!(!footer.metrics.text().contains("+10 pts"));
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
    fixture_wait("resume observed by tile before next click", &|| {
        footer.status.text() == "Ativo"
    });
    // In photo mode the tile owns the pointer, but the toolbar still controls the stream.
    switch.emit_clicked();
    assert!(!player.can_target() && page.previews[0].photo.is_mapped());
    fixture_wait("photo controls ready",&||footer.sound.is_mapped() && footer.pause.is_sensitive());
    footer.sound.emit_clicked();
    fixture_wait("only this stream has audio enabled",&||!player.is_muted() && chat.is_muted());
    footer.sound.emit_clicked();
    assert!(player.is_muted());
    footer.pause.emit_clicked();
    fixture_wait("photo pause",&||footer.status.text()=="Pausado");
    fixture_quiet(1350);
    assert_eq!(footer.status.text(),"Pausado");
    footer.pause.emit_clicked();
    fixture_wait("play the same video",&||footer.status.text()=="Ativo");
    eprintln!("TWITCH_CONTROLS audio=on..off chat_muted=true photo=pause..play");
    recheck();
    for (target, status) in [
        ("video-ad-label", "Intervalo"),
        ("content-classification-gate-overlay-start-watching-button", "Ver aviso"),
        ("player-overlay-mature-accept", "Ver aviso"),
    ] {
        player.evaluate_javascript(
            &format!("document.querySelector('button[data-a-target]')?.remove(); var b=document.createElement('button'); b.dataset.aTarget='{target}'; b.textContent='official notice'; b.onclick=()=>document.title='unexpected'; document.body.append(b); true"),
            None, None, gtk::gio::Cancellable::NONE, |r| {r.unwrap();},
        );
        fixture_wait(status, &|| footer.status.text()==status);
        assert!(!footer.pause.is_sensitive());
        assert_ne!(player.title().as_deref(),Some("unexpected"));
    }
    player.evaluate_javascript(
        "document.querySelector('button[data-a-target]').remove();true",
        None, None, gtk::gio::Cancellable::NONE, |r| {r.unwrap();},
    );
    fixture_wait("video still advancing after notice", &|| footer.status.text() == "Ativo");
    eprintln!("TWITCH_NOTICES interval=true action=true unrequested_click=false resumed=true");
    let loads = Rc::new(Cell::new(0));
    let chat_loads = Rc::new(Cell::new(0));
    for (view, count) in [(&player, loads.clone()), (&chat, chat_loads.clone())] {
        view.connect_load_changed(move |_, event| {
            if event == webkit6::LoadEvent::Started {
                count.set(count.get() + 1);
            }
        });
    }
    // A title notification cannot confirm that the video was removed from this player.
    let check_video = |step: &str, script: &str| {
        let result = Rc::new(RefCell::new(None));
        let reply = result.clone();
        player.evaluate_javascript(script, None, None, gtk::gio::Cancellable::NONE, move |r| {
            reply.replace(Some(r));
        });
        fixture_wait(step, &|| result.borrow().is_some());
        let value = result.take().unwrap().expect(step);
        assert!(value.is_boolean() && value.to_boolean(), "{step}");
    };
    let remove_video = "document.querySelector('video').remove(); !document.querySelector('video')";
    let restored_video = "document.querySelectorAll('video').length === 1";
    check_video("missing video behind photo", remove_video);
    page.video_resume.emit_clicked();
    page.invalidate_video_visibility();
    fixture_quiet(350);
    assert_eq!(loads.get(), 0, "ignore a stale recovery result");
    page.video_resume.emit_clicked();
    fixture_wait("resume the current player behind its photo", &|| {
        loads.get() == 1 && !player.is_loading()
    });
    fixture_wait("frames after recovery", &|| {
        footer.elapsed() > 0 && footer.status.text() == "Ativo"
    });
    check_video("video restored behind photo", restored_video);
    assert_eq!(chat_loads.get(), 0);
    assert_eq!(loads.get(), 1);
    assert_eq!(page.fixture_balance(), Some(731));
    assert!(!switch.is_active() && !player.can_target());
    switch.emit_clicked();
    assert!(player.can_target());
    assert!(player.is_mapped() && player.opacity() == 1.0);
    check_video("visible player scrolls without a scrollbar", r#"(() => {
        const root = document.scrollingElement;
        const before = root.scrollTop;
        const spacer = document.createElement('div');
        spacer.style.height = 'calc(100vh + 90px)';
        document.body.append(spacer);
        try {
            root.scrollTop = before + 45;
            return getComputedStyle(document.documentElement).scrollbarWidth === 'none'
                && root.scrollTop === before + 45;
        } finally {
            root.scrollTop = before;
            spacer.remove();
        }
    })()"#);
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
        // Seed the same last observation in both the UI and the restored profile.
        let mut accounts = page.program.borrow_mut();
        let live = accounts[0].channels.get_mut("beta").unwrap();
        live.balance = Some(430);
        live.balance_at = Some(at);
        drop(accounts);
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
    assert!(!page.points.running(), "saved points do not reopen the chat");
    page.points.request_channel(1, &beta);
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
    page.balance_history.borrow_mut().clear();
    page.program.borrow_mut()[0].channels.get_mut("beta").unwrap().balance_at = None;
    page.paint_saved_balance(&beta);
    assert_eq!(row(1), "521", "display retains the last balance even when proof has expired");
    assert!(page.program.borrow()[0].channels["beta"].recent_balance(start).is_none());
    page.refresh_twitch_points(&scope, &urls, start + std::time::Duration::from_secs(59));
    assert!(!page.points.running(), "too early");
    assert_eq!(row(1), "521");
    page.points.request_refresh();
    page.refresh_twitch_points(&scope, &urls, start + std::time::Duration::from_secs(60));
    assert!(page.points.running(), "manual refresh requested");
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
    let tools = &page.channel_tools;
    let chevron = tools.disclosure.child().unwrap().last_child().unwrap();
    let bounds = |w: &gtk::Widget| w.compute_bounds(&page.root).unwrap();
    let arrow = bounds(&chevron);
    let list = bounds(page.list.upcast_ref());
    for slug in ["alpha", "beta"] {
        let [pin, skip, trash] = ["Fixar", "Pular", "Remover"].map(|action| {
            let button = twitch_action(&page.list, &format!("{action} {slug}"));
            let rect = bounds(button.upcast_ref());
            assert_eq!((rect.width(), rect.height()), (24., 24.));
            assert!(rect.x() >= list.x() && rect.x() + rect.width() <= list.x() + list.width());
            rect
        });
        assert!(pin.x() + 24. <= skip.x() && skip.x() + 24. <= trash.x());
        assert_eq!((pin.y(), skip.y()), (trash.y(), trash.y()));
        assert_eq!(arrow.x() + arrow.width() / 2., trash.x() + 12.);
    }
    eprintln!("ROWS first=521 t59=521 manual=521 current=731 same_media=true");
    set_old();
    page.points.request_refresh();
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
    page.points.request_refresh();
    page.refresh_twitch_points(&scope, &urls, start + std::time::Duration::from_secs(180));
    fixture_quiet(80);
    page.remember_points(&beta, 1540);
    page.paint_saved_balance(&beta);
    fixture_wait("newer sample takes priority", &|| !page.points.running());
    assert_eq!(row(1), "1.540");
    eprintln!("ROWS newer_sample=preserved");
    // Manual chat observes Twitch independently of game authority.
    recheck();
    page.auto.set_active(true);
    assert!(page.twitch_auto_enabled(1));
    assert!(page.current_auto_balance_scope(1).is_none());
    assert!(page.direct_players.borrow().is_empty());
    page.park_selected_video();
    page.root.set_visible(false);
    fixture_wait("manual owner remains on stage", &|| chat.is_mapped() && player.is_mapped());
    assert!(!chat.can_target() && !chat.can_focus());
    let set_points = |value: u64| chat.evaluate_javascript(
        &format!(r#"document.querySelector('[data-test-selector="copo-balance-string"]').textContent='{value}'"#),
        None, None, gtk::gio::Cancellable::NONE, |r| { r.unwrap(); });
    set_points(751);
    fixture_wait("manual balance while away", &|| page.fixture_auto_twitch_balance(1,"alpha")==Some(751));
    assert!(!page.root.is_mapped());
    status.document_token=Some("stale".into());
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    set_points(799);
    fixture_wait("same Twitch balance after game navigation", &|| page.fixture_auto_twitch_balance(1,"alpha")==Some(799));
    assert_eq!(page.twitch_owner(1).as_ref(), Some(&owner));
    assert!(page.current_auto_balance_scope(1).is_none());
    set_points(731);
    status.document_token=Some(scope.document_token.clone());
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    fixture_wait("current document can report manual balance", &|| page.fixture_auto_twitch_balance(1,"alpha")==Some(731));
    // The player still answers after losing its stream in a background tab.
    page.fixture_twitch_live(1, &[]);
    assert!(page.twitch_candidates(1).is_empty());
    check_video("missing in the background", remove_video);
    status.document_token=Some("stale".into());
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    fixture_wait("confirmed loss of video", &|| page.fixture_stalled(&player));
    fixture_quiet(1400);
    assert_eq!(loads.get(),1, "no retry without a current Twitch observation");
    status.document_token=Some(scope.document_token.clone());
    status.paused=true;
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    fixture_quiet(1400);
    assert_eq!(loads.get(),1, "a paused game cannot authorize a retry");
    status.paused=false;
    page.fixture_account_session(1, webkit6::NetworkSession::new_ephemeral());
    assert!(page.twitch_owner(1).is_none());
    page.fixture_twitch_live(1, &channels);
    status.document_token = Some("unrelated".into());
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    fixture_quiet(1400);
    assert_eq!(loads.get(),1, "no retry for a different account session");
    page.fixture_account_session(1, session.clone());
    assert_eq!(page.twitch_owner(1).as_ref(), Some(&owner));
    fixture_wait("missing video in the restored Twitch session", &|| page.fixture_stalled(&player));
    fixture_wait("background player reload without visiting Lives", &|| {
        loads.get()==2 && !player.is_loading()
    });
    fixture_wait("frames restored under photo", &|| page.advancing_twitch(1,"alpha",std::time::Instant::now()));
    check_video("video restored in the background", restored_video);
    assert_eq!(chat_loads.get(),0);
    assert_eq!(loads.get(),2);
    assert!(!page.root.is_mapped());
    assert_eq!(page.fixture_auto_twitch_balance(1,"alpha"), Some(731));
    eprintln!("TWITCH_STALL background=true reload=1 frames_restored=true chat_loads=0");
    status.document_token = Some(scope.document_token.clone());
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    page.root.set_visible(true);
    page.restore_selected_video();
    fixture_wait("same chat again", &|| chat.is_mapped() && chat.can_focus() && chat.can_target());
    if let Ok(width) = std::env::var("FIXTURE_WIDTH") {
        let width = width.parse::<i32>().unwrap();
        window.set_default_size(width, window.height());
        fixture_wait("footer at requested page width", &|| page.root.width() == width);
    }
    fixture_wait("restored footer allocated", &|| footer.root.is_mapped() && footer.root.width() > 0);
    assert_eq!(page.fixture_default_views(),Some((player.clone(), chat.clone())));
    eprintln!("TWITCH_MANUAL_PARKED balance=751 game_navigation=799 returned=731");
    recheck();
    let profile=page.shown_twitch_profile().expect("current viewer in the same profile");
    assert_eq!(page.program.borrow()[0].saved.prefs.limit,2);
    page.twitch_partners(1,Some((scope.clone(),&urls)));
    {
        let mut states=page.program.borrow_mut();
        let data=states[0].channels.entry("alpha".into()).or_default();
        data.offers=store::decode(r#"[{"kind":"xp","hours":1,"title":"pokeAFK +10% XP · 1h","cost":300,"available":true},{"kind":"capture","hours":1,"title":"pokeAFK +10% Captura · 1h","cost":450,"available":true}]"#).unwrap();
        let mut current=data.offers.clone();
        current[0].cost=350;
        assert!(data.replace_offers(current,std::time::Instant::now()).is_some());
        data.watched=std::time::Duration::from_secs(91);
        data.balance=Some(731);
        data.balance_at=Some(std::time::Instant::now());
        states[0].saved.prefs.sleep_mode=true;
    }
    page.track_points(1, "alpha", 391);
    assert_eq!(page.program.borrow()[0].outside.len(),1);
    assert!(page.program.borrow()[0].saved.ledger.entries.is_empty());
    page.update_twitch_details();
    {
        let details=page.twitch_details.borrow();
        let detail=details["alpha"].tooltip_text().unwrap();
        assert!(detail.contains("300 → 350 pts") && detail.contains("1 min de vídeo"),"{detail}");
        assert!(details["alpha"].text().contains("Novo preço"));
        assert!(!details["alpha"].text().contains("min de vídeo"));
        assert_eq!(footer.metrics.tooltip_text().as_deref(), Some("1 min de vídeo"));
        assert_eq!(footer.metrics.text(), if footer.root.width() < 206 { "1 min" } else { "1 min de vídeo" });
        let title = page.fixture_existing_stream_button("twitch", "alpha").child().unwrap();
        assert_eq!(title.tooltip_text().as_ref(), Some(&detail));
        assert!(!details["beta"].text().contains("Novo preço"));
        eprintln!("TWITCH_PRICE_UPDATE channel=alpha 300..350 other_channel=unchanged");
    }
    let previous_tier = {
        let mut states = page.program.borrow_mut();
        let data = states[0].channels.get_mut("alpha").unwrap();
        data.gain_shown = 10;
        let tier = std::mem::take(&mut data.tier);
        states[0].saved.prefs.target = Some(program::Package { kind: program::Kind::Xp, hours: 1 });
        tier
    };
    page.update_twitch_detail("alpha");
    let full = "Faltam 309 pts · ~155 min\n+10 pts · 1 min de vídeo";
    assert_eq!(footer.metrics.tooltip_text().as_deref(), Some(full));
    // Mapping the restored chat precedes allocation of the footer.
    let clock = footer.root.frame_clock().unwrap();
    let frame = clock.frame_counter();
    fixture_wait("restored footer and metrics allocated", &|| {
        clock.frame_counter() > frame && footer.root.is_mapped() && footer.root.width() > 0
            && footer.metrics.is_mapped() && footer.metrics.width() > 0 && footer.metrics.height() > 0
    });
    let bounds = footer.root.compute_bounds(&page.root).unwrap();
    let width = bounds.width().round() as i32;
    let height = bounds.height().round() as i32;
    let request = footer.root.measure(gtk::Orientation::Horizontal, -1).0;
    let requested_height = footer.root.measure(gtk::Orientation::Vertical, width).0;
    let metrics = footer.metrics.layout();
    let (text_width, text_height) = metrics.pixel_size();
    eprintln!("TWITCH_FOOTER allocated={width}x{height} request={request}x{requested_height} metrics={}x{} text={text_width}x{text_height} lines={}",
        footer.metrics.width(), footer.metrics.height(), metrics.line_count());
    let tile = page.previews[0].tile.compute_bounds(&page.root).unwrap();
    let column = page.previews[0].tile.parent().unwrap().parent().unwrap();
    let available = column.compute_bounds(&page.root).unwrap();
    eprintln!("TWITCH_CONTROLS column={} tile={} footer={}", available.width(), tile.width(), width);
    let name = footer.caption.compute_bounds(&page.root).unwrap();
    let status_bounds = footer.status.compute_bounds(&page.root).unwrap();
    let detail = footer.metrics.compute_bounds(&page.root).unwrap();
    assert!(status_bounds.x() + status_bounds.width() <= name.x(), "status_bounds must precede channel name");
    assert!(status_bounds.y() >= name.y() && status_bounds.y() + status_bounds.height() <= name.y() + name.height(),
        "status_bounds must share the channel-name line: {status_bounds:?} vs {name:?}");
    assert!(detail.y() >= name.y() + name.height());
    let mut end = name.x() + name.width();
    for button in [&footer.pause, &footer.sound] {
        let rect = button.compute_bounds(&page.root).unwrap();
        assert!(button.is_mapped() && rect.width() >= 24. && rect.height() >= 24.);
        assert!(rect.x() >= end && rect.y() == name.y() && rect.y() + rect.height() <= detail.y(),
            "control outside heading: {rect:?} vs {name:?}");
        assert!(rect.x() >= available.x() && rect.x() + rect.width() <= available.x() + available.width(),
            "control outside video column: {rect:?} vs {available:?}");
        end = rect.x() + rect.width();
    }
    assert!(request <= width && tile.width() <= available.width());
    assert!(status_bounds.x() >= bounds.x() && status_bounds.x() + status_bounds.width() <= bounds.x() + bounds.width());
    assert!(name.x() >= bounds.x() && name.x() + name.width() <= bounds.x() + bounds.width());
    assert!(!footer.caption.layout().is_ellipsized() && !footer.status.layout().is_ellipsized(),
        "footer title: {} / {}", footer.caption.text(), footer.status.text());
    assert_eq!((requested_height, height), (54, 54));
    if page.root.width() >= 1750 {
        assert!(footer.root.width() >= 350, "desktop footer too narrow: {width}");
    }
    if footer.root.width() >= 350 {
        assert_eq!(metrics.line_count(), 1);
        assert_eq!(footer.metrics.text(), "Faltam 309 pts · ~155 min · +10 pts · 1 min de vídeo");
    } else {
        assert_eq!(metrics.line_count(), 2);
        let full_width = footer.metrics.create_pango_layout(Some(full)).pixel_size().0;
        let compact = footer.root.width() < 206 || full_width > footer.metrics.width();
        assert_eq!(footer.metrics.text(), if compact { "309 pts · ~155m\n+10 pts · 1 min" } else { full });
    }
    assert!(!metrics.is_ellipsized() && text_width <= footer.metrics.width() && text_height <= footer.metrics.height());
    if let Some(dest) = std::env::var_os("FIXTURE_CAPTURE_DIR") {
        fixture_quiet(100);
        let file = std::path::PathBuf::from(dest).join("twitch-footer.png");
        assert!(std::process::Command::new("/usr/bin/grim").arg(file).status().unwrap().success());
    }
    let narrow = watch::Footer::new();
    narrow.root.set_visible(true);
    narrow.root.set_size_request(231, -1); // 221 px of content plus the two 5 px insets
    narrow.status.set_label("Ativo");
    narrow.status.set_css_classes(&["lives-watch-state", "active"]);
    let long_name = "channel_name_that_is_longer_than_a_221px_card";
    narrow.caption.set_max_width_chars(5);
    narrow.caption.set_label(long_name);
    narrow.caption.set_tooltip_text(Some(long_name));
    narrow.pause.set_icon_name("media-playback-pause-symbolic");
    narrow.sound.set_icon_name("audio-volume-muted-symbolic");
    let narrow_window = gtk::Window::builder()
        .default_width(221)
        .default_height(72)
        .resizable(false)
        .child(&narrow.root)
        .build();
    narrow_window.present();
    fixture_wait("221px footer allocated", &|| {
        narrow.root.width() == 221
            && narrow.metrics.parent().is_some_and(|parent| parent.width() > 0)
    });
    narrow.set_metrics(full, "309 pts · ~155m\n+10 pts · 1 min");
    fixture_wait("221px footer metrics allocated", &|| {
        narrow.metrics.is_mapped() && narrow.metrics.width() > 0 && narrow.metrics.height() > 0
    });
    let compact_status = narrow.status.compute_bounds(&narrow.root).unwrap();
    let compact_name = narrow.caption.compute_bounds(&narrow.root).unwrap();
    let compact_dial = narrow.root.first_child().unwrap();
    let compact_ring = compact_dial.compute_bounds(&narrow.root).unwrap();
    let compact_metrics = narrow.metrics.compute_bounds(&narrow.root).unwrap();
    assert_eq!(narrow.root.width(), 221);
    assert!(narrow.root.measure(gtk::Orientation::Horizontal, -1).0 <= 231);
    assert!(compact_ring.x() >= 0. && compact_ring.x() + compact_ring.width() <= 221.);
    assert!(compact_status.x() + compact_status.width() <= compact_name.x());
    assert!(compact_status.y() >= compact_name.y()
        && compact_status.y() + compact_status.height() <= compact_name.y() + compact_name.height());
    assert!(!narrow.status.layout().is_ellipsized() && narrow.caption.layout().is_ellipsized());
    assert_eq!(narrow.caption.tooltip_text().as_deref(), Some(long_name));
    let fits = narrow.metrics.create_pango_layout(Some(full)).pixel_size().0 <= narrow.metrics.width();
    assert_eq!(narrow.metrics.text(), if fits { full } else { "309 pts · ~155m\n+10 pts · 1 min" });
    assert!(!narrow.metrics.layout().is_ellipsized());
    assert_eq!(narrow.metrics.layout().line_count(), 2);
    assert!(compact_metrics.x() >= 0. && compact_metrics.x() + compact_metrics.width() <= 221.);
    for button in [&narrow.pause, &narrow.sound] {
        let rect = button.compute_bounds(&narrow.root).unwrap();
        assert!(rect.x() >= compact_name.x() + compact_name.width());
        assert!(rect.x() + rect.width() <= 221. && rect.width() >= 24. && rect.height() >= 24.);
    }
    narrow_window.close();
    {
        let mut states = page.program.borrow_mut();
        states[0].saved.prefs.target = None;
        let data = states[0].channels.get_mut("alpha").unwrap();
        data.gain_shown = 0;
        data.tier = previous_tier;
    }
    page.update_twitch_detail("alpha");
    assert!(page.twitch_menu.grab_focus());
    page.twitch_menu.popup();
    let pop=page.twitch_menu.popover().unwrap();
    fixture_wait("Twitch options are readable", &||pop.is_mapped() && pop.width()>300);
    let stack=pop.child().unwrap().last_child().unwrap().downcast::<gtk::Stack>().unwrap();
    let child=|page_id:&str|{
        let mut v=stack.child_by_name(page_id).unwrap();
        while !v.is::<gtk::Box>() {v=v.first_child().unwrap();}
        v.downcast::<gtk::Box>().unwrap()
    };
    let controls=child("auto");
    let picker=controls.first_child().unwrap().next_sibling().unwrap().last_child().unwrap().downcast::<gtk::DropDown>().unwrap();
    assert!(picker.is_mapped());
    picker.set_selected(0);
    assert_eq!(page.program.borrow()[0].saved.prefs.limit,1);
    picker.set_selected(1);
    let save_menu=|id:&str|{
        stack.set_visible_child_name(id);
        fixture_quiet(220);
        assert!(stack.visible_child().unwrap().is_mapped());
        if let Some(dest)=std::env::var_os("FIXTURE_CAPTURE_DIR"){
            let file=std::path::PathBuf::from(dest).join(format!("options-{id}.png"));
            assert!(std::process::Command::new("/usr/bin/grim").arg(file).status().unwrap().success());
        }
    };
    save_menu("auto");
    assert!(stack.child_by_name("channels").is_none());
    assert!(stack.child_by_name("history").is_none());
    let menu_button=|pane:&gtk::Box,name:&str| {
        let mut stack=vec![pane.clone().upcast::<gtk::Widget>()];
        while let Some(widget)=stack.pop() {
            if let Some(b)=widget.downcast_ref::<gtk::Button>().filter(|b|b.label().as_deref()==Some(name)){return b.clone();}
            let mut c=widget.first_child();
            while let Some(v)=c{c=v.next_sibling();stack.push(v);}
        }
        panic!("Missing {name}")
    };
    save_menu("bonus");
    let bonus = child("bonus");
    menu_button(&bonus,"Ver lojas em sequência").emit_clicked();
    fixture_quiet(120);
    let heading=||bonus.first_child().unwrap().downcast::<gtk::Label>().unwrap().text().to_string();
    assert_eq!(heading(),"LOJA · alpha");
    assert!(bonus.last_child().unwrap().downcast::<gtk::Box>().unwrap().last_child().unwrap()
        .downcast::<gtk::Label>().unwrap().text().contains("450 pts"));
    if let Some(dest)=std::env::var_os("FIXTURE_CAPTURE_DIR"){
        assert!(std::process::Command::new("/usr/bin/grim").arg(std::path::PathBuf::from(dest).join("stores.png")).status().unwrap().success());
    }
    menu_button(&bonus,"Próxima (1)").emit_clicked();
    fixture_quiet(100);
    assert_eq!(heading(),"LOJA · beta");
    menu_button(&bonus,"Voltar aos bônus").emit_clicked();
    fixture_quiet(100);
    assert!(menu_button(&bonus,"Ver lojas em sequência").is_mapped());
    assert!(!menu_button(&bonus,"Ver selecionadas").is_sensitive());
    menu_button(&bonus,"Marcar todos").emit_clicked();
    assert!(menu_button(&bonus,"Ver selecionadas").is_sensitive());
    menu_button(&bonus,"Ver selecionadas").emit_clicked();
    fixture_quiet(100);
    assert_eq!(heading(),"LOJA · alpha");
    menu_button(&bonus,"Voltar aos bônus").emit_clicked();
    fixture_quiet(100);
    eprintln!("TWITCH_SLEEP current_stores=1 skipped_without_price=1 sends=0");
    assert!(page.rewards.waiting.borrow().is_empty() && page.rewards.sends.get()==0);
    assert_eq!(page.fixture_default_views(),Some((player.clone(),chat.clone())));
    eprintln!("TWITCH_STORES first=alpha second=beta player_and_chat_retained=true sends=0");
    assert!(page.program.borrow()[0].all_offers(std::time::Instant::now()).len()==2);
    assert!(page.program.borrow()[0].saved.prefs.authorized.is_empty());
    assert!(!page.program.borrow()[0].saved.prefs.automatic);
    page.twitch_menu.popdown();
    fixture_wait("Twitch menu closed", &||!pop.is_mapped());
    page.refresh();
    fixture_quiet(120);
    let pin = twitch_action(&page.list, "Fixar alpha");
    assert!(pin.grab_focus());
    pin.emit_clicked();
    assert!(page.program.borrow()[0].saved.prefs.favorites.contains("alpha"));
    assert_eq!(page.fixture_default_views(),Some((player.clone(),chat.clone())));
    {
        let states=page.program.borrow();
        let estimate=&states[0].outside[0];
        assert_eq!((estimate.slug.as_str(),estimate.spent),("alpha",340));
        assert_eq!(estimate.packages,[program::Package { kind: program::Kind::Xp, hours: 1 }]);
        assert!(states[0].saved.ledger.entries.is_empty());
    }
    assert_eq!(page.rewards.sends.get(),0);
    eprintln!("TWITCH_OUTSIDE account=1 price=350 drop=340 hint=xp1 confirmed=0 sends=0");
    assert_eq!(page.program.borrow()[0].saved.prefs.limit,2);
    eprintln!("TWITCH_OPTIONS viewer=bound limit=1..2 favorite=alpha unchanged_media=true");
    let listed = |slug:&str| page.selection_buttons.borrow().iter().any(|(c,_)| c.platform==Platform::Twitch && c.name == slug);
    page.input.set_text("https://www.twitch.tv/extra");
    page.add();
    assert!(listed("extra"));
    assert!(!page.program.borrow()[0].partners.contains("extra"));
    fixture_quiet(120);
    twitch_action(&page.list, "Remover beta").emit_clicked();
    assert!(!listed("beta") && listed("extra"));
    let live=["alpha","beta"].map(|slug|format!("https://www.twitch.tv/{slug}"));
    page.set_catalog(&live, &[], true);
    page.twitch_partners(1,Some((scope.clone(),&live)));
    assert!(!listed("beta") && !page.program.borrow()[0].partners.contains("beta"));
    assert_eq!(page.counts[1].label(), "1");
    assert_eq!(page.fixture_default_views(),Some((player.clone(),chat.clone())));
    let restore = |title: &str| {
        page.channel_tools.restore.popup();
        let removed=page.channel_tools.restore.popover().unwrap();
        fixture_wait("restore list", &||removed.is_mapped());
        twitch_action(&removed,title).emit_clicked();
        fixture_wait("restored from list", &||!removed.is_mapped());
    };
    restore("Restaurar beta");
    assert!(listed("beta") && listed("extra"));
    let restored=program::Account::load(&dir,1,&scope.character,&scope.session,"fixture_viewer").unwrap();
    assert!(restored.saved.prefs.added.contains("extra") && !restored.saved.prefs.removed.contains("beta"));
    eprintln!("TWITCH_CUSTOM extra=manual beta=removed_then_restored catalog=unchanged media=same");
    page.fixture_hold_chat_balance();
    fixture_wait("hold a sample from account 1", &|| {
        page.fixture_held_chat_balance() == Some(731)
    });
    status.connected = false;
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    assert_eq!(page.twitch_owner(1).as_ref(), Some(&owner));
    let overview = &page.twitch_overview;
    player.evaluate_javascript(
        "document.querySelector('video').pause(); document.title='paused-summary'",
        None,
        None,
        gtk::gio::Cancellable::NONE,
        |r| { r.unwrap(); },
    );
    fixture_wait("offline game slot drops a paused video without a points sweep", &|| {
        player.title().as_deref() == Some("paused-summary") && overview.playing.text() == "0"
    });
    player.evaluate_javascript(
        "document.querySelector('video').play(); true",
        None,
        None,
        gtk::gio::Cancellable::NONE,
        |r| { r.unwrap(); },
    );
    fixture_wait("summary counts the resumed video", &|| overview.playing.text() == "1");

    let beta_url = beta.url();
    let beta_target = beta.direct_routes().player;
    let beta_player = Media::new_view(&session);
    let parking = page.auto_video_parking.borrow().as_ref().unwrap().clone();
    idleterino::park(&beta_player, &parking, 320, 180);
    page.register_direct_auto(1, &beta_url, &beta_player, None);
    idleterino::start(&page, 1, &beta_url, &beta_player, &beta_target);
    fixture_wait("second parked Twitch player is loaded", &|| {
        beta_player.uri().as_deref() == Some(beta_target.as_str()) && !beta_player.is_loading()
    });
    beta_player.evaluate_javascript(
        "document.querySelector('video').pause(); document.title='paused-summary'",
        None,
        None,
        gtk::gio::Cancellable::NONE,
        |r| { r.unwrap(); },
    );
    fixture_wait("paused peer does not inflate the summary", &|| {
        beta_player.title().as_deref() == Some("paused-summary") && overview.playing.text() == "1"
    });
    page.sample_video(&beta_player, "starting");
    page.refresh_twitch_overview();
    assert_eq!(overview.playing.text(), "1", "starting playback is not counted");
    beta_player.evaluate_javascript(
        r#"{
            const v = document.querySelector('video');
            const before = v.getVideoPlaybackQuality().totalVideoFrames;
            v.addEventListener('timeupdate', () => {
                if (!v.paused && v.currentTime > 0 && v.getVideoPlaybackQuality().totalVideoFrames > before)
                    document.title = 'moving';
            });
            v.play(); true;
        }"#,
        None,
        None,
        gtk::gio::Cancellable::NONE,
        |r| { r.unwrap(); },
    );
    fixture_wait("parked peer has advancing video frames", &|| {
        beta_player.title().as_deref() == Some("moving")
    });
    fixture_wait("summary counts two advancing videos", &|| overview.playing.text() == "2");
    beta_player.evaluate_javascript(
        "document.querySelector('video').pause(); document.title='paused-summary'",
        None,
        None,
        gtk::gio::Cancellable::NONE,
        |r| { r.unwrap(); },
    );
    fixture_wait("summary removes a newly paused video", &|| {
        beta_player.title().as_deref() == Some("paused-summary") && overview.playing.text() == "1"
    });
    page.unregister_direct_auto(1, &beta_url, &beta_player);
    status.connected = true;
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    parking.remove_overlay(&beta_player);
    beta_player.load_uri("about:blank");
    assert!(overview.button.tooltip_text().is_some_and(|t| t.contains("Conta 1")));
    let overview_cleared = || {
        !overview.button.get_visible()
            && overview.button.tooltip_text().is_none()
            && [&overview.playing, &overview.total, &overview.balance, &overview.gain]
                .iter().all(|value| value.text().is_empty())
    };
    let second = webkit6::NetworkSession::new_ephemeral();
    page.fixture_account_session(2, second.clone());
    page.points.request_refresh();
    page.refresh_twitch_points(&scope, &urls, start + std::time::Duration::from_secs(240));
    assert!(page.points.running());
    assert!(page.select_account(2));
    assert!(overview_cleared(), "changing the account clears its playback summary immediately");
    assert!(page.program.borrow()[1].outside.is_empty());
    assert!(overview_cleared());
    assert!(!listed("extra"));
    assert!(!page.set_twitch_option(&profile,|p|p.limit=1));
    assert_eq!(page.program.borrow()[1].saved.prefs.limit,2);
    assert!(!page.points.running());
    page.fixture_select_stream("twitch", "beta");
    page.fixture_deliver_chat_balance();
    assert!(overview_cleared());
    eprintln!("TWITCH_HOME selection_changed=true delayed_balance_rejected=true");
    assert_eq!(footer.caption.text(), "beta");
    assert!(footer.metrics.text().is_empty() && !footer.metrics.is_visible());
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
    fixture_wait("second account has no inherited gain", &|| {
        page.fixture_watch_gain(&player_two) == Some(None)
    });
    assert_eq!(
        page.fixture_balance(),
        None,
        "no proof, no inherited points"
    );
    assert!(unavailable_balance(&page.balance_rows.borrow()[0].0));
    assert!(unavailable_balance(&page.balance_rows.borrow()[1].0));
    eprintln!("DIRECT_ACCOUNT_SWITCH stale_discarded=true no_anonymous_balance=true");
    page.fixture_clear_manual();
    // The previous WebKit session is cached while the profile for A is checked again.
    page.profile_recheck_fixture.borrow_mut()[0] = Some(
        "<title>Profile Settings</title><h1>Profile Settings</h1><label id='label' for='field'>Username</label><input id='field' aria-labelledby='label' value='fixture_viewer' disabled>".into());
    page.profile_recheck_hold.set(true);
    page.select_account(1);
    page.set_auto_scope(1, Some((&scope.character, &scope.session)));
    let empty = Channel::named(Platform::Twitch, "empty").unwrap();
    let loggedout = Channel::named(Platform::Twitch, "loggedout").unwrap();
    page.set_catalog(&[empty.url(), loggedout.url()], &[], true);
    page.tabs[Platform::Twitch.index() + 1].emit_clicked();
    page.fixture_clear_manual();
    fixture_wait("old session and delayed current profile", &|| {
        page.direct_points_session() == Some(session.clone())
            && page.profile_recheck_delivery.borrow().is_some()
    });
    assert!(page.points.viewer.borrow().is_none());
    page.refresh_twitch_points(&scope, &[empty.url()], std::time::Instant::now());
    assert!(!page.points.running(), "do not start a list sweep before the viewer has been rebound");
    let confirmed = page.profile_recheck_delivery.borrow_mut().take().unwrap();
    confirmed();
    fixture_wait("profile revalidated after account switch", &|| {
        !page.fixture_foreground_recheck_running()
            && page.points.viewer.borrow().as_deref()==Some("fixture_viewer")
    });
    page.sync_twitch_list();
    assert!(listed("extra"), "the original profile restored its list");
    let rebound=page.shown_twitch_profile().expect("fresh profile");
    let before_sleep = page.twitch_owner(1).unwrap();
    page.recheck_twitch_profile();
    let pre_sleep=page.profile_recheck_generation.get();
    assert!(page.fixture_foreground_recheck_running());
    page.twitch_after_sleep();
    assert_ne!(pre_sleep,page.profile_recheck_generation.get(),"a pre-sleep answer must be retired");
    assert!(page.fixture_foreground_recheck_running());
    fixture_wait("fresh visible Twitch profile after wake", &|| !page.fixture_foreground_recheck_running()
        && page.shown_twitch_profile().is_some_and(|profile| profile.account == rebound.account && profile.file == rebound.file));
    let awake = page.twitch_owner(1).unwrap();
    assert_eq!(awake.viewer, before_sleep.viewer);
    assert_ne!(awake.generation, before_sleep.generation);
    assert!(!page.set_twitch_option(&rebound, |prefs| prefs.limit = 1), "a pre-sleep selection is stale");
    // This standalone page has no toolbar tick to rebind the channel buttons.
    page.sync_twitch_list();
    assert!(listed("extra"));
    eprintln!("TWITCH_WAKE visible=confirmed manual_list=preserved");
    twitch_action(&page.list, "Remover extra").emit_clicked();
    assert!(!listed("extra"));
    restore("Restaurar extra");
    assert!(listed("extra") && !page.program.borrow()[0].partners.contains("extra"));
    twitch_action(&page.list, "Remover extra").emit_clicked();
    assert!(!listed("extra"));
    assert!(!page.set_twitch_option(&profile,|p|p.limit=1),"retired account selection");
    page.remember_points(&empty, 521);
    page.paint_saved_balance(&empty);
    assert_eq!(row(0), "521");
    let now = std::time::Instant::now();
    page.points.request_refresh();
    page.refresh_twitch_points(&scope, &[empty.url()], now);
    assert!(page.points.running());
    fixture_wait("read zero on a closed channel", &|| !page.points.running());
    let zero = row(0);
    assert_eq!(page.historical_balance(&empty), Some(0));
    assert_eq!(page.balance_rows.borrow()[0].0.tooltip_text().as_deref(),
        Some("Último saldo observado: 0 pontos; pode ter mudado"));
    assert_eq!(page.balance_rows.borrow()[0].1.value.text(), "0 pts");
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
    assert_eq!(rows[0].1.value.text(), "—");
    assert_eq!(rows[0].1.value.tooltip_text().as_deref(), Some("Saldo indisponível"));
    assert!(!rows[0].1.coin.get_visible());
    drop(rows);
    assert!(page.twitch_logged_out.get()[0]);
    assert!(page.twitch_owner(1).is_none());
    assert!(page.direct_points_session().is_none());
    assert!(page.fixture_default_views().is_none());
    window.close();
}


#[test]
#[ignore = "private GTK and two disposable WebKit profiles, no network"]
fn idleterino_direct_disconnects_only_the_current_twitch_profile() {
    use webkit6::{NetworkSession,WebsiteDataTypes,prelude::*};
    gtk::init().unwrap();
    let _drain=DrainWebKit;
    let dir=std::env::temp_dir().join(format!("pk-logout-{}/automacao",std::process::id()));
    crate::private_dir(&dir).unwrap();
    let page=build(Rc::new(Cell::new(1)),Rc::new(|_,_,_|{}),Some(&dir));
    let one=Media::new_session(&dir,1).unwrap();
    let two=Media::new_session(&dir,2).unwrap();
    assert!(one!=two);
    // Only disposable origin names and test data, using the real WebKit storage API.
    let domains=|session:&NetworkSession| {
        gtk::glib::MainContext::default().block_on(session.website_data_manager().unwrap()
            .fetch_future(WebsiteDataTypes::LOCAL_STORAGE)).unwrap().into_iter()
            .filter_map(|d|d.name().map(|n|n.to_string())).collect::<std::collections::BTreeSet<_>>()
    };
    for (session,site) in [(&one,"www.twitch.tv"),(&one,"nottwitch.tv"),(&two,"www.twitch.tv")] {
        let view=Media::new_view(session);
        view.load_html("<script>localStorage.setItem('demo','ok');document.title='stored';</script>",Some(&format!("https://{site}/")));
        fixture_wait("synthetic origin stored",&||view.title().as_deref()==Some("stored"));
        // End the synthetic origin before it can enter WebKit's process cache.
        // libtest tears that cache down on a different thread from GTK.
        assert!(domains(session).iter().any(|name|site==name || site==format!("www.{name}")));
        let ended=Rc::new(Cell::new(false));
        view.connect_web_process_terminated({let ended=ended.clone(); move|_,_|ended.set(true)});
        view.terminate_web_process();
        fixture_wait("synthetic process ended",&||ended.get());
    }
    let first=domains(&one);
    assert_eq!(first.len(),2);
    assert!(first.contains("nottwitch.tv")&&first.contains("twitch.tv"));
    assert_eq!(domains(&two).len(),1);
    let window=gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
    let css=gtk::CssProvider::new();
    css.load_from_data(STYLE);
    gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(),&css,gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    window.present();
    fixture_wait("visible profile",&||page.twitch_menu.is_mapped() && page.twitch_menu.width()>0 && window.is_active());
    fixture_quiet(160);
    // Install both disposable sessions after the initial map. Otherwise startup
    // opens an extra profile verifier outside this storage-only fixture.
    assert!(page.profile_recheck.borrow().is_none());
    page.enable_media(&dir);
    page.fixture_account_session(1,one.clone());
    page.fixture_account_session(2,two.clone());
    page.set_auto_scope(1,Some(("Treinador A","test-session")));
    fixture_verified_twitch(&page, 1, "fixture_a");
    fixture_verified_twitch(&page, 2, "fixture_b");
    let second = page.twitch_owner(2).unwrap();
    page.points_viewer("fixture_a");
    let key=page.shown_twitch_profile().unwrap();
    let controls=||{
        assert!(page.twitch_menu.grab_focus());

        page.twitch_menu.popup();
        let pop=page.twitch_menu.popover().unwrap();
        fixture_wait("profile options",&||pop.is_mapped()&&pop.width()>300);
        let stack=pop.child().unwrap().last_child().unwrap().downcast::<gtk::Stack>().unwrap();
        let scroll=stack.child_by_name("auto").unwrap().downcast::<gtk::ScrolledWindow>().unwrap();
        let mut v=scroll.child().unwrap();
        while !v.is::<gtk::Box>() {v=v.first_child().unwrap();}
        let expand=v.last_child().unwrap().downcast::<gtk::Expander>().unwrap();
        assert!(!expand.is_expanded());
        (scroll,expand)
    };
    let (scroll,expand)=controls();
    let adjustment=scroll.vadjustment();
    fixture_quiet(200);
    adjustment.set_value(adjustment.upper());
    fixture_quiet(220);
    if let Some(dest)=std::env::var_os("FIXTURE_CAPTURE_DIR"){
        assert!(std::process::Command::new("/usr/bin/grim").arg(std::path::PathBuf::from(dest).join("welcome.png")).status().unwrap().success());
    }
    let done=expand.prev_sibling().unwrap().prev_sibling().unwrap().downcast::<gtk::Button>().unwrap();
    assert_eq!(done.label().as_deref(),Some("Entendi"));
    done.emit_clicked();
    fixture_wait("dismissed", &||!page.twitch_menu.is_active() && page.twitch_menu.popover().unwrap().child().is_none());
    fixture_quiet(200);
    assert_eq!(page.program.borrow()[0].saved.prefs.intro_version,crate::chrome_activity::HUB_VERSION);
    drop(scroll);
    let (scroll,expand)=controls();
    assert!(!expand.prev_sibling().unwrap().prev_sibling().unwrap().downcast::<gtk::Button>().ok()
        .is_some_and(|b|b.label().as_deref()==Some("Entendi")));
    expand.set_expanded(true);
    let confirm=expand.child().unwrap().last_child().unwrap().downcast::<gtk::Button>().unwrap();
    fixture_wait("explicit confirmation",&||confirm.is_mapped());
    fixture_quiet(200);
    let adjustment=scroll.vadjustment();
    adjustment.set_value(adjustment.upper());
    fixture_quiet(220);
    if let Some(dest)=std::env::var_os("FIXTURE_CAPTURE_DIR"){
        assert!(std::process::Command::new("/usr/bin/grim").arg(std::path::PathBuf::from(dest).join("sign-out.png")).status().unwrap().success());
    }
    page.twitch_menu.popdown();
    fixture_quiet(300);
    confirm.emit_clicked();
    assert_eq!(page.direct_points_session(),Some(one.clone()),"dismissal cancels the action");
    let mut wrong=key.clone();wrong.account=2;
    page.disconnect_twitch(&wrong);
    assert_eq!(domains(&one),first);
    assert!(!page.twitch_logged_out.get()[0]);
    page.rewards.busy.set(true);
    page.disconnect_twitch(&key);
    assert!(page.twitch_disconnecting.get().is_none());
    page.rewards.busy.set(false);
    let (_scroll,expand)=controls();
    expand.set_expanded(true);
    let confirm=expand.child().unwrap().last_child().unwrap().downcast::<gtk::Button>().unwrap();
    fixture_wait("new confirmation",&||confirm.is_mapped());
    confirm.emit_clicked();
    assert_eq!(page.twitch_disconnecting.get(),Some(1));
    assert!(!page.twitch_logged_out.get()[1]);
    assert!(page.direct_points_session().is_none());
    page.open_login(Platform::Twitch);
    assert!(page.login_window.borrow().is_none());
    fixture_wait("scoped cleanup",&||page.twitch_disconnecting.get().is_none());
    assert_eq!(domains(&one),["nottwitch.tv".to_string()].into());
    assert_eq!(domains(&two),["twitch.tv".to_string()].into());
    assert_eq!(page.confirmed_twitch_sessions.borrow()[1],Some(two));
    assert!(page.twitch_owner(1).is_none());
    assert_eq!(page.twitch_owner(2), Some(second));
    assert!(!page.set_twitch_option(&key,|p|p.limit=1));
    eprintln!("TWITCH_DISCONNECT actual_webkit=true slot1=removed slot2=preserved other_site=preserved cancelled=no_action busy=no_action stale=ignored");
    window.close();
}
