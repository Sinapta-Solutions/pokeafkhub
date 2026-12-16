#[test]
#[ignore = "isolated Sway and loopback video; platform confirmations are synthetic"]
fn runtime_auto_two_platforms_same_account() {
    use crate::chrome_lives_auto::{Channel, Platform, Scope, SessionConfirmation};
    use serde_json::{Value, json};

    gtk::init().unwrap();
    let dir = std::env::temp_dir().join(format!("runtime-auto-2x2-{}", std::process::id()));
    crate::private_dir(&dir).unwrap();
    let host = fs::File::create(dir.join("conta-1.lock")).unwrap();
    host.try_lock().unwrap();
    let mut status = Status::default();
    status.connected = true;
    status.character = Some("Alpha".into());
    status.session = Some(format!("{}:1", std::process::id()));
    status.document_href = Some("https://pokeafk.io/".into());
    status.document_token = Some("doc-1".into());
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    let set_enabled = |enabled| {
        crate::chrome_restock::save_live_playback_preference(
            &dir,
            1,
            "Alpha",
            status.session.as_deref().unwrap(),
            enabled,
        )
        .unwrap();
    };
    set_enabled(true);

    let app = gtk::Application::new(None::<&str>, gtk::gio::ApplicationFlags::NON_UNIQUE);
    app.register(gtk::gio::Cancellable::NONE).unwrap();
    let game = gtk::ApplicationWindow::new(&app);
    game.set_title(Some("neutral-auto-game"));
    game.set_decorated(false);
    let game_area = gtk::DrawingArea::new();
    game_area.set_draw_func(|_, context, width, height| {
        context.set_source_rgb(0.0, 0.65, 0.15);
        context.rectangle(0.0, 0.0, f64::from(width), f64::from(height));
        context.fill().unwrap();
    });
    game.set_child(Some(&game_area));
    game.set_default_size(1024, 760);
    game.present();
    build(&app, &dir, None);
    let h = CURRENT.with(|value| value.borrow_mut().take().unwrap());
    assert!(!h.lives.root.is_mapped());
    h.lives.fixture_auto_html(1, "<title>synthetic</title><h1>Profile Settings</h1><label id='l' for='u'>Username</label><input id='u' aria-labelledby='l' value='fixture_twitch' disabled>");

    let captured = status.clone();
    TEST_AFTER_FOCUSED_TICK.with(|hook| {
        hook.replace(Some(Box::new(move |catalog| {
            let now = UNIX_EPOCH.elapsed().unwrap();
            let result = serde_json::from_value(json!({
                "id": "fixture-2+2", "account": 1, "session": captured.session,
                "expires": now.as_secs() + 60, "document_href": captured.document_href,
                "document_token": captured.document_token, "status": "complete", "restored": true,
                "twitch": ["https://www.twitch.tv/alpha", "https://www.twitch.tv/beta", "https://www.twitch.tv/gamma"],
                "kick": ["https://kick.com/alpha", "https://kick.com/beta", "https://kick.com/gamma"],
                "viewers": {}, "platform_captured_at": {"twitch": now.as_millis() as u64, "kick": now.as_millis() as u64}
            })).unwrap();
            assert!(catalog.merge(result));
            catalog.next_scan = Some(Instant::now() + Duration::from_secs(30));
        })));
    });
    let step = || {
        while gtk::glib::MainContext::default().pending() {
            gtk::glib::MainContext::default().iteration(false);
        }
        thread::sleep(Duration::from_millis(5));
    };
    let wait = |name: &str, ready: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(15);
        while !ready() && Instant::now() < end {
            step();
        }
        assert!(ready(), "timeout {name}");
    };
    let request_log = || {
        let capture = std::env::var("FIXTURE_CAPTURE_DIR").expect("fixture capture directory");
        let path = std::path::Path::new(&capture).parent().unwrap().join("server-a.log");
        fs::read_to_string(path).expect("loopback request log")
    };
    let count = |started: bool, kick: bool| {
        TEST_RUNTIME_MEDIA.with(|events| {
            events
                .borrow()
                .iter()
                .filter(|event| {
                    assert_eq!(
                        event.1, 1,
                        "starts and stops must belong to the same Hub account"
                    );
                    event.0 == started && event.2.starts_with("https://kick.com/") == kick
                })
                .count()
        })
    };
    let nav = |name| {
        h.nav
            .iter()
            .find(|(route, _)| *route == name)
            .unwrap()
            .1
            .emit_clicked()
    };
    nav("jogo");
    wait("game visible before initial discovery", &|| game.is_mapped() && !h.page.is_mapped());
    if let Some(swaymsg) = std::env::var_os("FIXTURE_FOCUS_GAME") {
        // GTK can report a mapped window before Sway receives its first buffer.
        wait("game accepted by Sway", &|| {
            let tree = Command::new(&swaymsg).args(["-r", "-t", "get_tree"]).output().unwrap();
            tree.status.success() && String::from_utf8_lossy(&tree.stdout).contains("neutral-auto-game")
        });
        let command = Command::new(swaymsg).args(["-r", "[title=neutral-auto-game] focus"]).output().unwrap();
        assert!(command.status.success(), "could not focus the synthetic game");
    }
    wait("game initially focused", &|| game.is_active());
    wait("two Twitch approved", &|| count(true, false) == 2);
    wait("Twitch documents before Kick confirmation", &|| {
        let log = request_log();
        log.contains("DOCUMENT twitch/alpha -> twitch/alpha")
            && log.contains("DOCUMENT twitch/beta -> twitch/beta")
    });
    let verified = h.lives.twitch_owner(1).unwrap();
    status.busy = true;
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    let until = Instant::now() + Duration::from_millis(2300);
    while Instant::now() < until {
        step();
    }
    assert!(!h.lives.root.is_mapped() && !h.page.is_mapped() && game.is_active());
    assert_eq!(h.lives.twitch_owner(1), Some(verified));
    assert_eq!((count(true, false), count(false, false)), (2, 0));
    status.busy = false;
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    assert_eq!(count(true, true), 0, "catalog cannot authorize Kick");
    let before_kick_confirmation = request_log();
    assert!(!before_kick_confirmation.contains("DOCUMENT kick/"), "Kick must not be requested before session confirmation");

    let proof = SessionConfirmation {
        scope: Scope {
            account: 1,
            character: "Alpha".into(),
            session: status.session.clone().unwrap(),
            document_href: status.document_href.clone().unwrap(),
            document_token: status.document_token.clone().unwrap(),
        },
        platform: Platform::Kick,
        valid_until: UNIX_EPOCH.elapsed().unwrap().as_millis() as u64 + 90000,
    };
    TEST_KICK_CONFIRMATION.with(|entry| entry.replace(Some(proof.clone())));
    wait("Twitch and Kick simultaneously", &|| count(true, true) == 2);
    assert_eq!(count(true, false), 2);
    wait("Kick requests after confirmation", &|| {
        let log = request_log();
        log.contains("DOCUMENT kick/alpha -> kick/alpha")
            && log.contains("DOCUMENT kick/beta -> kick/beta")
    });
    let after_kick_confirmation = request_log();
    assert!(after_kick_confirmation.contains("DOCUMENT kick/alpha -> kick/alpha"));
    assert!(after_kick_confirmation.contains("DOCUMENT kick/beta -> kick/beta"));
    let consumed = Rc::new(Cell::new(false));
    let expired = consumed.clone();
    TEST_AFTER_FOCUSED_TICK.with(|hook| {
        hook.replace(Some(Box::new(move |catalog| {
            assert!(catalog.fresh_until.iter().all(|at| at.is_some_and(|v| v > Instant::now())));
            catalog.cached.as_mut().unwrap().1.expires = UNIX_EPOCH.elapsed().unwrap().as_secs();
            expired.set(true);
        })));
    });
    wait("expired request with fresh channels", &|| consumed.get());
    assert_eq!(count(false, false) + count(false, true), 0, "a consumed discovery request cannot stop fresh players");
    assert_eq!(count(true, false) + count(true, true), 4);
    eprintln!("AUTO_CONSUMED_REQUEST players=4 stops=0 reloads=0");
    let views = TEST_RUNTIME_MEDIA.with(|events| {
        events
            .borrow()
            .iter()
            .filter(|event| event.0)
            .map(|event| (event.2.clone(), event.3.upgrade().expect("live view")))
            .collect::<std::collections::BTreeMap<_, _>>()
    });
    assert_eq!(views.len(), 4);
    wait("loopback video documents", &|| {
        views
            .values()
            .all(|view| !view.is_loading() && view.title().as_deref() == Some("video-neutral"))
    });
    assert!(views.values().all(|view| {
        view.is_mapped()
            && view.is_muted()
            && !view.can_target()
            && !view.can_focus()
            && h.lives.fixture_view_uses_slot_session(1, view)
    }));
    let loads = Rc::new(Cell::new(0));
    for view in views.values() {
        let loads = loads.clone();
        view.connect_load_changed(move |_, event| {
            if event == webkit6::LoadEvent::Started {
                loads.set(loads.get() + 1);
            }
        });
    }
    let sample = |view: &webkit6::WebView| -> Value {
        let value = Rc::new(RefCell::new(None));
        let pending = value.clone();
        view.evaluate_javascript(
            "JSON.stringify((()=>{const v=document.querySelector('video');return {time:v.currentTime,frames:v.getVideoPlaybackQuality().totalVideoFrames,origin:performance.timeOrigin,paused:v.paused,stream:document.body.dataset.stream}})())",
            None, None, gtk::gio::Cancellable::NONE,
            move |result| { pending.replace(Some(result.unwrap().to_str().to_string())); },
        );
        wait("sample media", &|| value.borrow().is_some());
        serde_json::from_str(&value.take().unwrap()).unwrap()
    };
    wait("all videos have decoded frames", &|| {
        views
            .values()
            .all(|view| sample(view)["frames"].as_u64().unwrap_or(0) > 5)
    });
    let samples = || views.values().map(sample).collect::<Vec<_>>();
    let initial = samples();
    #[cfg(feature = "dev-logs")]
    if crate::chrome_lives::idleterino::enabled() {
        // A persisted Auto account must publish in Summary before the user ever opens Lives.
        nav("resumo");
        wait("summary before Lives", &|| h.page.is_mapped() && h.pages.visible_child_name().as_deref() == Some("resumo"));
        assert!(!h.lives.root.is_mapped());
        let status = &h.lives.twitch_overview;
        wait("Auto scope in Summary before opening Lives", &|| {
            status.button.is_visible() && status.playing.text() == "2" && status.total.text() == "/3"
                && status.button.tooltip_text().is_some_and(|t| t.contains("Auto ligado")
                    && t.contains("alpha  ·  731 pts") && t.contains("beta  ·  521 pts"))
        });
        assert_eq!(loads.get(), 0);
        assert!(!h.lives.root.is_mapped());
        eprintln!("TWITCH_STARTUP before_lives=true status={}{} loads=0", status.playing.text(), status.total.text());
    }
    for name in ["lives", "alertas", "ajustes", "resumo", "jogo"] {
        nav(name);
        if name == "jogo" {
            wait("game focus", &|| !h.page.is_mapped() && game.is_active());
        } else {
            wait("Hub page", &|| {
                h.page.is_mapped() && h.pages.visible_child_name().as_deref() == Some(name)
            });
        }
        assert!(
            views
                .values()
                .all(|view| view.is_mapped() && !view.can_target())
        );
    }
    let observed = Instant::now() + Duration::from_millis(10500);
    while Instant::now() < observed {
        step();
    }
    let after = samples();
    for (before, after) in initial.iter().zip(&after) {
        assert_eq!(before["origin"], after["origin"]);
        assert_eq!(
            before["stream"], after["stream"],
            "channel changed in-place"
        );
        assert_eq!(after["paused"], false);
        assert!(after["time"].as_f64().unwrap() > before["time"].as_f64().unwrap() + 8.0);
        assert!(after["frames"].as_u64().unwrap() > before["frames"].as_u64().unwrap() + 100);
    }
    assert_eq!(loads.get(), 0);
    let direct = crate::chrome_lives::idleterino::enabled();
    let (alpha, beta) = if direct { (731, 521) } else { (710, 510) };
    assert_eq!(h.lives.fixture_auto_twitch_balance(1, "alpha"), Some(alpha));
    assert_eq!(h.lives.fixture_auto_twitch_balance(1, "beta"), Some(beta));
    assert_eq!(h.lives.fixture_auto_twitch_balance(2, "alpha"), None);
    eprintln!("AUTO_NATIVE_BALANCES popout={direct} separate_channels=true account_2=none");
    assert!(game.is_active());
    eprintln!(
        "AUTO_SAME_ACCOUNT urls={:?} before={initial:?} after={after:?} reloads=0 game_focus=true",
        views.keys().collect::<Vec<_>>()
    );

    let channels = [
        Channel { platform: Platform::Twitch, url: "https://www.twitch.tv/alpha".into() },
        Channel { platform: Platform::Twitch, url: "https://www.twitch.tv/beta".into() },
        Channel { platform: Platform::Kick, url: "https://kick.com/alpha".into() },
        Channel { platform: Platform::Kick, url: "https://kick.com/beta".into() },
    ];
    for channel in channels {
        let destination = channel.destination().expect("validated fixture channel");
        let fixture_uri = format!("http://127.0.0.1:18765/player.html?stream={}", destination.fixture_stream_id());
        assert_eq!(views[&channel.url].uri().as_deref(), Some(fixture_uri.as_str()));
        assert_eq!(sample(&views[&channel.url])["stream"], destination.fixture_stream_id());
    }
    let requests = request_log();
    for stream in ["twitch/alpha", "twitch/beta", "kick/alpha", "kick/beta"] {
        assert_eq!(requests.matches(&format!("DOCUMENT {stream} -> {stream}")).count(), 1,
            "each validated channel must navigate to one top-level fixture document");
    }

    if direct && std::env::var_os("FIXTURE_MANUAL_MOUNT_RECOVERY").is_none() {
        nav("lives");
        wait("Lives ready to focus Auto", &|| h.lives.root.is_mapped());
        let mut first_chat = None;
        let mut second_chat = None;
        let (modes, photos, links) = h.lives.fixture_preview_mode();
        let check_modes = |video: [bool; 2]| {
            for (index, mode) in modes.iter().enumerate() {
                assert!(mode.is_mapped() && links[index].is_mapped());
                assert_eq!(mode.is_active(), video[index]);
                assert_eq!(photos[index].is_mapped(), !video[index]);
                let action = if video[index] { "Ver foto" } else { "Ver vídeo" };
                assert_eq!(mode.tooltip_text().as_deref(), Some(action));
            }
            assert_eq!(loads.get(), 0);
        };
        assert!(modes.iter().all(|mode| !mode.is_active()));
        let mut captures = 0;
        let snapshot = |frame: usize, tiles: [gtk::graphene::Rect; 2]| {
            let snapshot = gtk::Snapshot::new();
            let root = &h.lives.root;
            root.parent().unwrap().snapshot_child(root, &snapshot);
            let render = snapshot.to_node().unwrap();
            let image = h.page.renderer().unwrap().render_texture(&render, None);
            let path = PathBuf::from(std::env::var_os("FIXTURE_CAPTURE_DIR").unwrap());
            image.save_to_png(path.join(format!("watch-{frame}.png"))).unwrap();
            // A detached WebView can keep decoding while the slot stays black.
            // Compare actual pixels from inside each tile, excluding its label.
            tiles.map(|rect| {
                let tile = h.page.renderer().unwrap().render_texture(&render, Some(&rect));
                let stride = tile.width() as usize * 4;
                let mut pixels = vec![0; stride * tile.height() as usize];
                tile.download(&mut pixels, stride);
                pixels
            })
        };
        let mut elapsed = std::collections::BTreeMap::new();
        let mut first_photos = None;
        for slug in ["alpha", "beta", "alpha"] {
            let url = format!("https://www.twitch.tv/{slug}");
            let old = &views[&url];
            let origin = sample(old)["origin"].clone();
            if first_chat.is_none() {
                h.lives.fixture_select_stream("twitch", slug);
            } else {
                let [_, (preview, source)] = h.lives.fixture_watching();
                assert_eq!(source.as_ref(), Some(old));
                assert!(preview.is_mapped());
                if modes[1].is_active() {
                    preview.emit_clicked();
                } else {
                    assert!(photos[1].is_mapped());
                    photos[1].emit_clicked();
                }
            }
            let (player, chat) = h.lives.fixture_default_views().expect("Auto channel in focus");
            assert_eq!(&player, old);
            if slug == "alpha" { assert_eq!(first_chat.get_or_insert_with(|| chat.clone()), &chat); }
            else { second_chat = Some(chat.clone()); }
            assert!(chat.can_target());
            assert_eq!(player.can_target(), modes[0].is_active());
            if captures == 4 {
                check_modes([true, false]);
                modes[1].emit_clicked();
                check_modes([true, true]);
            }
            wait("focused chat", &|| !chat.is_loading() && chat.uri().as_deref() == Some(
                format!("http://127.0.0.1:18766/popout/{slug}/chat.html?darkpopout").as_str()));
            let end = Instant::now() + Duration::from_millis(2200);
            while Instant::now() < end { step(); }
            let other = if slug == "alpha" { "beta" } else { "alpha" };
            let other_view = &views[&format!("https://www.twitch.tv/{other}")];
            let [(first, primary), (second, secondary)] = h.lives.fixture_watching();
            assert!(!first.is_visible() && primary.is_none());
            assert_eq!(secondary.as_ref(), Some(other_view));
            assert!(second.is_mapped());
            let [center, top, bottom] = h.lives.fixture_watching_geometry();
            for (mode, link) in modes.iter().zip(&links) {
                let tile = mode.parent().unwrap();
                let left = mode.compute_bounds(&tile).unwrap();
                let right = link.compute_bounds(&tile).unwrap();
                assert_eq!((left.width(), left.height()), (24., 24.));
                assert_eq!((right.width(), right.height()), (24., 24.));
                assert_eq!(left.y(), right.y());
                assert!(left.x() < right.x() && right.x() > tile.width() as f32 / 2.);
            }
            let footers = h.lives.fixture_watch_info();
            for ((name, state, seconds, rect), (expected, video)) in footers.iter().zip([(slug, top), (other, bottom)]) {
                assert_eq!(name, expected);
                assert!(matches!(state.as_str(), "Ativo" | "Lendo saldo" | "Sem ganho"), "{name} {state}");
                assert!(*seconds > 0 && *seconds >= *elapsed.entry(expected).or_insert(0));
                elapsed.insert(expected, *seconds);
                assert!(rect.y() >= video.y() + video.height() - 1.);
                assert!(rect.y() + rect.height() <= center.y() + center.height() + 1.);
                assert!((rect.x() - video.x()).abs() <= 2.0);
                eprintln!("WATCH_INFO channel={name} state={state} elapsed={seconds} caption={rect:?}");
            }
            assert!(footers[0].3.y() + footers[0].3.height() <= bottom.y() + 1.);
            eprintln!("TWITCH_COLUMN chat={center:?} top={top:?} bottom={bottom:?}");
            if !modes[0].is_active() {
                check_modes([false, false]);
                assert!([&player, other_view].iter().all(|v| v.is_mapped() && v.opacity() == 0.0 && !v.can_target()));
                // The 5-minute CDN bucket can change during a swap. Compare the
                // channel-specific pixels, not the addresses of refreshed textures.
                let [a, b] = h.lives.fixture_photos().map(|p| {
                    let texture = p.expect("photo for watched channel").downcast::<gtk::gdk::Texture>().unwrap();
                    assert_eq!((texture.width(), texture.height()), (1, 1));
                    let mut pixel = [0u8; 4];
                    texture.download(&mut pixel, 4);
                    pixel
                });
                assert_ne!(a, b);
                if captures == 0 {
                    first_photos = Some([a, b]);
                } else {
                    assert_eq!(first_photos, Some([b, a]), "photos follow the channel after a swap");
                }
                let initial = snapshot(10 + captures, [top, bottom]);
                let readings = [sample(&player), sample(other_view)];
                let end = Instant::now() + Duration::from_millis(700);
                while Instant::now() < end { step(); }
                let photos_now = snapshot(11 + captures, [top, bottom]);
                for (index, (old, new)) in readings.iter().zip([sample(&player), sample(other_view)]).enumerate() {
                    assert_eq!(old["origin"], new["origin"]);
                    assert!(new["time"].as_f64().unwrap() > old["time"].as_f64().unwrap());
                    assert!(new["frames"].as_u64().unwrap() > old["frames"].as_u64().unwrap());
                    let changed = initial[index].iter().zip(&photos_now[index]).filter(|(a,b)| a != b).count();
                    assert!(changed < 64, "photo changed while video ran: {changed}");
                    eprintln!("TWITCH_PHOTO slot={index} changed_bytes={changed} frames={}..{}",old["frames"],new["frames"]);
                }
                if captures == 0 {
                    let [primary,secondary] = h.lives.fixture_audio();
                    assert!(primary.is_mapped() && secondary.is_mapped());
                    secondary.emit_clicked();
                    wait("sound follows the lower photo only", &|| !other_view.is_muted() && player.is_muted());
                    primary.emit_clicked();
                    wait("sound moved to the upper photo", &|| other_view.is_muted() && !player.is_muted());
                    primary.emit_clicked();
                    assert!(other_view.is_muted() && player.is_muted());
                    eprintln!("TWITCH_AUDIO lower=1 upper=1 exclusive=true muted=true");
                }
                modes[0].emit_clicked();
                check_modes([true, false]);
                assert_eq!((player.opacity(), other_view.opacity()), (1.0, 0.0));
                modes[0].emit_clicked();
                check_modes([false, false]);
                modes[1].emit_clicked();
                check_modes([false, true]);
                assert_eq!((player.opacity(), other_view.opacity()), (0.0, 1.0));
                assert_eq!(h.lives.fixture_current_channel().as_deref(), Some(slug));
                assert_eq!(h.lives.fixture_default_views(), Some((player.clone(), chat.clone())));
                modes[0].emit_clicked();
                check_modes([true, true]);
                assert!(player.can_target() && !other_view.can_target());
                let end = Instant::now() + Duration::from_millis(700);
                while Instant::now() < end { step(); }
            }
            let previous = snapshot(captures, [top, bottom]);
            assert!(top.width() > 100.0 && bottom.width() > 100.0);
            assert!(center.width() > 1.75 * top.width().max(bottom.width()));
            assert!(center.x() + center.width() < top.x().min(bottom.x()));
            assert!((top.x() - bottom.x()).abs() <= 2.0);
            assert!((top.width() - bottom.width()).abs() <= 2.0);
            assert!(top.y() + top.height() <= bottom.y());
            let before = [sample(&player), sample(other_view)];
            let end = Instant::now() + Duration::from_millis(450);
            while Instant::now() < end { step(); }
            let current = snapshot(captures + 1, [top, bottom]);
            for (index, (before, after)) in previous.iter().zip(&current).enumerate() {
                let changes = before.iter().zip(after).filter(|(a,b)| a != b).count();
                assert!(changes > 64, "visible Twitch tile {index} stayed still: {changes}");
                eprintln!("TWITCH_PAINT slot={index} changed_bytes={changes}");
            }
            captures += 2;
            for (old, new) in before.iter().zip([sample(&player), sample(other_view)]) {
                assert_eq!(old["origin"], new["origin"]);
                assert!(new["time"].as_f64().unwrap() > old["time"].as_f64().unwrap());
                assert!(new["frames"].as_u64().unwrap() > old["frames"].as_u64().unwrap());
            }
            let state = sample(&player);
            assert_eq!(state["origin"], origin);
            assert_eq!(state["paused"], false);
            assert_eq!(loads.get(), 0);
            assert_eq!(count(true, false), 2);
            assert_eq!(count(false, false), 0);
            assert_eq!(views.values().filter(|v| v.can_target()).count(), 1);
            assert!(views.values().all(|v| v.parent().is_some()));
            if captures == 2 {
                for mode in &modes { mode.emit_clicked(); }
                check_modes([false, false]);
            } else if captures == 4 {
                // The lower video must follow alpha into the upper tile on selection.
                modes[0].emit_clicked();
                check_modes([false, true]);
            }
        }
        // A second click releases only the manually selected channel. The other
        // Auto document must keep playing in place without another navigation.
        let selected_row = h.lives.fixture_existing_stream_button("twitch", "alpha");
        let other = &views["https://www.twitch.tv/beta"];
        let before_release = sample(other);
        assert!(h.lives.auto_manual_url(1).is_some());
        selected_row.emit_clicked();
        assert!(h.lives.auto_manual_url(1).is_none());
        assert!(h.lives.fixture_current_channel().is_none());
        wait("peer still decoding after release", &|| {
            sample(other)["frames"].as_u64().unwrap() > before_release["frames"].as_u64().unwrap()
        });
        assert_eq!(sample(other)["origin"], before_release["origin"]);
        assert_eq!((loads.get(), count(true, false), count(false, false)), (0, 2, 0));
        h.lives.fixture_existing_stream_button("twitch", "alpha").emit_clicked();
        let (refocused, same_chat) = h.lives.fixture_default_views().unwrap();
        assert_eq!(refocused, views["https://www.twitch.tv/alpha"]);
        assert_eq!(Some(&same_chat), first_chat.as_ref());
        eprintln!("TWITCH_RELEASE manual=none peer_frames=advanced player_loads=0 same_chat=true");
        h.lives.fixture_video_toggle().emit_clicked();
        modes[0].emit_clicked();
        check_modes([false, true]);
        modes[1].emit_clicked();
        check_modes([false, false]);
        #[cfg(feature = "dev-logs")]
        {
            assert!(!h.lives.start_twitch_trial(2),"another account cannot count this pair");
            wait("two playing Twitch partners for the timed measurement", &|| h.lives.playing_pair(1,true).is_some());
            let observed=std::time::Instant::now();
            assert!(!h.lives.fixture_keep_awake(2,true,observed));
            assert!(h.lives.fixture_keep_awake(1,true,observed));
            assert!(!h.lives.fixture_keep_awake(1,true,observed+std::time::Duration::from_secs(4)));
            assert!(!h.lives.fixture_keep_awake(1,false,observed));
            assert!(!h.lives.fixture_keep_awake(2,false,observed));
            eprintln!("TWITCH_POWER active=true other_slot=false stale_video=false disabled=false");
            assert!(h.lives.start_twitch_trial(1));
            assert!(!h.lives.start_twitch_trial(1));
        }
        // A selected Auto channel leaves the page with its peer. Test changes while
        // each destination is still open. Returning to Lives must not produce the evidence.
        let pair = [
            ("alpha", first_chat.as_ref().unwrap(), 731),
            ("beta", second_chat.as_ref().unwrap(), 521),
        ];
        for (_, chat, _) in pair {
            let loads = loads.clone();
            chat.connect_load_changed(move |_, event| {
                if event == webkit6::LoadEvent::Started { loads.set(loads.get() + 1); }
            });
        }
        let desktop=std::env::var_os("FIXTURE_DESKTOP_TRANSITIONS").map(PathBuf::from);
        let mut routes=vec!["resumo", "alertas", "ajustes", "jogo"];
        if desktop.is_some() {routes.extend(["workspace","minimized"]);}
        for (i, phase) in routes.into_iter().enumerate() {
            let transition = desktop.as_ref().filter(|_|matches!(phase,"workspace"|"minimized"));
            let route=if transition.is_some() {"resumo"} else {phase};
            nav(route);
            wait("park both Twitch videos", &|| !h.lives.root.is_mapped()
                && h.lives.fixture_watching().iter().all(|(_, v)| v.is_none())
                && views.values().all(|v| v.is_mapped() && !v.can_target()));
            let current_route = || if route == "jogo" { !h.page.is_mapped() && game.is_active() }
                else { h.page.is_mapped() && h.pages.visible_child_name().as_deref() == Some(route) };
            wait("background destination", &current_route);
            if let Some(dir)=transition {
                fs::write(dir.join(format!("{phase}.ready")),b"ready").unwrap();
                wait(phase,&||dir.join(format!("{phase}.start")).is_file());
            }
            let begin = Instant::now();
            let before = pair.map(|(slug, _, _)| sample(&views[&format!("https://www.twitch.tv/{slug}")]));
            let gain = 10 * (i as u64 + 1);
            for (_, chat, base) in pair {
                chat.evaluate_javascript(
                    &format!(r#"document.querySelector('[data-test-selector="copo-balance-string"]').textContent='{}'"#, base + gain),
                    None, None, gtk::gio::Cancellable::NONE, |result| { result.unwrap(); });
            }
            let until = Instant::now() + Duration::from_millis(6200);
            while Instant::now() < until
                && pair.iter().any(|(slug, _, base)| h.lives.fixture_auto_twitch_balance(1, slug) != Some(base + gain)) {
                step();
            }
            let until = Instant::now() + Duration::from_millis(650);
            while Instant::now() < until { step(); }
            if transition.is_some() {
                while begin.elapsed()<Duration::from_secs(5) {step();}
            }
            assert!(current_route() && !h.lives.root.is_mapped());
            for ((slug, chat, base), old) in pair.into_iter().zip(before) {
                let player = &views[&format!("https://www.twitch.tv/{slug}")];
                let new = sample(player);
                let points = h.lives.fixture_auto_twitch_balance(1, slug);
                eprintln!("TWITCH_BACKGROUND route={phase} channel={slug} frames={}..{} t={}..{} same_doc={} chat_mapped={} points={points:?} loads={}",
                    old["frames"], new["frames"], old["time"], new["time"], old["origin"] == new["origin"], chat.is_mapped(), loads.get());
                assert_eq!(old["origin"], new["origin"]);
                assert_eq!(new["paused"], false);
                assert_eq!(old["stream"], new["stream"]);
                assert!(new["frames"].as_u64().unwrap() > old["frames"].as_u64().unwrap());
                assert_ne!(new["time"], old["time"]);
                assert_eq!(points, Some(base + gain), "{slug} in {route}");
                assert_eq!(h.lives.fixture_auto_twitch_balance(2, slug), None);
                assert!(!chat.can_target() && !chat.can_focus() && chat.is_mapped());
                assert_eq!(loads.get(), 0);
            }
            #[cfg(feature = "dev-logs")]
            if phase == "resumo" {
                let status = &h.lives.twitch_overview;
                let tab = &h.nav.iter().find(|(name,_)| *name == "lives").unwrap().1;
                let details = || tab.tooltip_text().unwrap_or_default().to_string();
                eprintln!("TWITCH_HOME initial={}{} tooltip={:?}", status.playing.text(), status.total.text(), details());
                wait("current Twitch balances in Summary", &|| {
                    status.button.is_mapped() && status.playing.text() == "2" && status.total.text() == "/3" &&
                    details().contains("alpha  ·  741 pts") && details().contains("beta  ·  531 pts")
                });
                assert_eq!(status.button.tooltip_text(), tab.tooltip_text());
                assert!(details().starts_with("Twitch · Conta 1\n"));
                assert!(!details().contains("Kick"));
                assert_eq!(status.gain.text(), "+20 hoje");
                assert!(details().contains("Renovação de bônus desligada"));
                // The same reader now sees the third, unopened channel (417).
                wait("all three balances including the unopened chat", &|| status.balance.text() == "1.689 pts");
                assert!(details().contains("Saldos atuais 3/3"));
                status.button.emit_clicked();
                wait("Twitch activity opens Lives", &|| h.lives.root.is_mapped());
                nav("resumo");
                wait("back to Summary", &|| current_route() && status.button.is_mapped());
                let settle = Instant::now() + Duration::from_millis(240);
                while Instant::now() < settle { step(); }
                assert_eq!(loads.get(), 0);
                for field in [&status.playing, &status.total, &status.balance, &status.gain] {
                    assert!(field.is_mapped() && !field.layout().is_ellipsized(), "summary clipped at {}", h.pages.width());
                }
                let root=h.pages.child_by_name("resumo").unwrap();
                let snap=gtk::Snapshot::new();
                h.pages.snapshot_child(&root, &snap);
                let img=h.page.renderer().unwrap().render_texture(&snap.to_node().unwrap(), None);
                let path = PathBuf::from(std::env::var_os("FIXTURE_CAPTURE_DIR").unwrap());
                img.save_to_png(path.join("summary-twitch.png")).unwrap();
                eprintln!("TWITCH_HOME width={} playing={}{} balance={} gain={} points_and_frames_in_background=true",
                    root.width(), status.playing.text(), status.total.text(), status.balance.text(), status.gain.text());
            }
            #[cfg(feature = "dev-logs")]
            if phase == "alertas" {
                let (feed, menu) = h.lives.fixture_alert_links();
                let open = |index| {
                    let row = feed.row_at_index(index).unwrap();
                    assert!(row.is_activatable() && row.is_mapped());
                    feed.emit_by_name::<()>("row-activated",&[&row]);
                };
                wait("alert rows", &||feed.row_at_index(2).is_some_and(|r|r.is_mapped()&&r.height()>0));
                let until = Instant::now() + Duration::from_millis(280);
                while Instant::now() < until {step();}
                let snap=gtk::Snapshot::new();
                h.pages.parent().unwrap().snapshot_child(&h.pages,&snap);
                let image=h.page.renderer().unwrap().render_texture(&snap.to_node().unwrap(),None);
                let path=PathBuf::from(std::env::var_os("FIXTURE_CAPTURE_DIR").unwrap());
                image.save_to_png(path.join("twitch-alerts.png")).unwrap();
                open(3);
                let pop=menu.popover().unwrap();
                wait("store linked from Alerts",&||pop.is_mapped() && h.lives.root.is_mapped());
                let stack=pop.child().unwrap().last_child().unwrap().downcast::<gtk::Stack>().unwrap();
                assert_eq!(stack.visible_child_name().as_deref(),Some("bonus"));
                let mut body=stack.visible_child().unwrap();
                while !body.is::<gtk::Box>() {body=body.first_child().unwrap();}
                assert_eq!(body.first_child().unwrap().downcast::<gtk::Label>().unwrap().text(),"LOJA · beta");
                assert_eq!(h.lives.fixture_current_channel().as_deref(),Some("alpha"));
                menu.popdown();
                wait("close store",&|| !pop.is_mapped());
                nav("alertas");
                wait("return to Alerts",&||current_route() && feed.is_mapped());
                for (i,slug,chat) in [(1,"beta",second_chat.as_ref().unwrap()),(2,"alpha",first_chat.as_ref().unwrap())] {
                    open(i);
                    wait("chat linked from Alerts",&|| h.lives.root.is_mapped() && chat.is_mapped() && chat.can_target());
                    assert_eq!(h.lives.fixture_current_channel().as_deref(),Some(slug));
                    assert!(!menu.is_active());
                    nav("alertas");
                    wait("next alert",&||current_route() && feed.is_mapped());
                }
                let old = feed.row_at_index(1).unwrap();
                h.lives.fixture_alert_links();
                assert!(old.parent().is_none());
                feed.emit_by_name::<()>("row-activated",&[&old]);
                assert!(current_route() && !menu.is_active());
                assert_eq!(loads.get(),0);
                eprintln!("TWITCH_ALERTS store=beta selected=alpha chat=beta..alpha replaced_row=ignored reloads=0");
            }
            if let Some(dir)=transition {
                fs::write(dir.join(format!("{phase}.done")),b"done").unwrap();
                wait("restored desktop",&||dir.join(format!("{phase}.restored")).is_file());
            }
        }
        nav("lives");
        wait("restore the two original Twitch players", &|| h.lives.root.is_mapped()
            && h.lives.fixture_watching()[1].1.as_ref() == Some(&views["https://www.twitch.tv/beta"])
            && h.lives.fixture_default_views().is_some_and(|(player, chat)|
                player == views["https://www.twitch.tv/alpha"] && Some(chat) == first_chat));
        let chat = first_chat.as_ref().unwrap();
        assert!(chat.is_mapped() && chat.can_focus() && chat.can_target());
        assert_eq!(loads.get(), 0, "navigation must preserve both players and chats");
        check_modes([false, false]);
        assert_eq!(views.values().filter(|v| v.can_target()).count(), 0);
        photos[0].emit_clicked();
        check_modes([true, false]);
        assert!(views["https://www.twitch.tv/alpha"].can_target());
        assert_eq!(loads.get(), 0);
        #[cfg(feature = "dev-logs")]
        {
            assert!(h.lives.fixture_trial_running(1));
            eprintln!("TWITCH_MEASUREMENT active=true account_2=false two_channels=true all_pages=true");
        }
        h.lives.fixture_clear_manual();
        assert!(views.values().all(|v| !v.can_target() && v.parent().is_some()));
        eprintln!("DIRECT_AUTO_FOCUS same_document=true loads=0 players=4");
        #[cfg(feature = "dev-logs")]
        {
            nav("resumo");
            wait("away before losing one Auto video", &|| !h.lives.root.is_mapped());
            let good = &views["https://www.twitch.tv/alpha"];
            let stuck = &views["https://www.twitch.tv/beta"];
            let before = sample(good);
            let old = sample(stuck);
            stuck.evaluate_javascript(
                "document.querySelector('video').remove();document.title='missing'",
                None, None, gtk::gio::Cancellable::NONE, |r| { r.unwrap(); },
            );
            wait("Auto lost one stream", &|| h.lives.fixture_stalled(stuck));
            wait("only the stalled player reloads", &|| {
                loads.get() == 1 && !stuck.is_loading() && stuck.title().as_deref() == Some("video-neutral")
            });
            wait("frames after Auto restart", &|| sample(stuck)["frames"].as_u64().unwrap_or(0) > 6);
            let after=sample(good);
            assert_ne!(sample(stuck)["origin"],old["origin"]);
            assert_eq!(after["origin"],before["origin"]);
            assert_ne!(after["time"],before["time"]);
            assert_eq!(loads.get(),1,"the other video and both chats must stay put");
            assert!(!h.lives.root.is_mapped());
            assert_eq!(count(true,false),2);
            assert_eq!(count(false,false),0);
            assert!(h.lives.fixture_auto_twitch_balance(1, "beta").is_some());
            eprintln!("TWITCH_AUTO_STALL background=true beta_reloads=1 alpha_continues=true chat_loads=0 players_replaced=0");
        }
    }

    if std::env::var_os("FIXTURE_MANUAL_MOUNT_RECOVERY").is_some() {
        let alpha = "https://www.twitch.tv/alpha";
        let old_alpha = &views[alpha];
        nav("lives");
        wait("mapped Lives for manual selection", &|| h.lives.root.is_mapped());
        use crate::chrome_lives::FIXTURE_REFUSE_MANUAL_MOUNT;
        FIXTURE_REFUSE_MANUAL_MOUNT.with(|refuse| refuse.set(true));
        h.lives.fixture_select_stream("twitch", "alpha");
        assert_eq!(h.lives.fixture_current_channel().as_deref(), Some("alpha"));
        assert!(h.lives.fixture_default_views().is_none(), "fixture must refuse mounting");
        assert!(h.lives.auto_manual_url(1).is_none(), "failed selection does not own a player");
        assert!(old_alpha.parent().is_none(), "real admission releases the duplicate first");
        assert_eq!(count(false, false), 1);
        assert_eq!(count(false, true), 0);
        assert!(views.iter().filter(|(url, _)| url.as_str() != alpha).all(|(_, view)| view.parent().is_some()));

        wait("ordinary Auto tick refills released slot", &|| count(true, false) == 3);
        let alpha_replacement = TEST_RUNTIME_MEDIA.with(|events| {
            events.borrow().iter().rev().find(|event| event.0 && event.2 == alpha)
                .unwrap().3.upgrade().unwrap()
        });
        assert_ne!(&alpha_replacement, old_alpha);
        wait("replacement Auto player decoded", &|| {
            !alpha_replacement.is_loading() && sample(&alpha_replacement)["frames"].as_u64().unwrap_or(0) > 5
        });
        assert_eq!(sample(&alpha_replacement)["stream"], "twitch/alpha");
        assert_eq!(count(true, true), 2, "no other provider start");
        assert!(views.iter().filter(|(url, _)| url.as_str() != alpha).all(|(_, view)| view.parent().is_some()));
        eprintln!("AUTO_MANUAL_MOUNT_FAILED recovered_by_timer=true other_players_preserved=true");

        let retry = h.lives.fixture_existing_stream_button("twitch", "alpha");
        assert!(retry.is_mapped(), "retry must use the existing visible row");
        assert!(h.lives.fixture_default_views().is_none());
        assert!(alpha_replacement.parent().is_some());
        FIXTURE_REFUSE_MANUAL_MOUNT.with(|refuse| refuse.set(false));
        retry.emit_clicked();
        assert_eq!(h.lives.fixture_existing_stream_button("twitch", "alpha"), retry);
        assert!(h.lives.fixture_default_views().is_some(), "direct retry must mount from the same row");
        assert_eq!(h.lives.auto_manual_url(1).as_deref(), Some(alpha));
        assert!(alpha_replacement.parent().is_none(), "manual retry must release Auto before mounting");
        assert_eq!(count(false, false), 2);
        assert_eq!(count(false, true), 0);
        assert_eq!(count(true, false), 3);
        assert_eq!(count(true, true), 2);
        assert!(views.iter().filter(|(url, _)| url.as_str() != alpha).all(|(_, view)| view.parent().is_some()));
        eprintln!("AUTO_MANUAL_MOUNT_RETRY passed=true no_duplicate=true other_players_preserved=true");
        set_enabled(false);
        assert!(h.lives.set_twitch_auto_enabled(1, false));
        wait("Auto disabled before fixture cleanup", &|| count(false, false) == 3 && count(false, true) == 2);
        super::fixture_stop_auto_tick();
        wait("fixture timer stopped", &super::fixture_auto_tick_stopped);
        TEST_KICK_CONFIRMATION.with(|entry| entry.replace(None));
        for window in app.windows() {
            window.set_child(gtk::Widget::NONE);
            app.remove_window(&window);
            window.close();
        }
        host.unlock().unwrap();
        return;
    }

    TEST_KICK_CONFIRMATION.with(|entry| entry.replace(None));
    wait("Kick alone revoked", &|| count(false, true) == 2);
    assert_eq!(count(false, false), 0);
    assert!(
        views
            .iter()
            .all(|(url, view)| view.parent().is_some() != url.starts_with("https://kick.com/"))
    );

    let mut failed_twitch = views["https://www.twitch.tv/alpha"].clone();
    if direct {
        nav("lives");
        wait("Lives visible before the third manual pick", &|| h.lives.root.is_mapped());
        let click = |slug| h.lives.fixture_existing_stream_button("twitch", slug).emit_clicked();
        click("alpha");
        assert_eq!(h.lives.fixture_default_views().unwrap().0, failed_twitch);
        let beta = &views["https://www.twitch.tv/beta"];
        let before = sample(beta);
        click("gamma");
        let gamma = h.lives.fixture_default_views().unwrap().0;
        assert_eq!(h.lives.auto_manual_url(1).as_deref(), Some("https://www.twitch.tv/gamma"));
        assert!(beta.parent().is_some(), "clicking gamma retired the unfocused Twitch video");
        assert!(failed_twitch.parent().is_none());
        wait("new manual video loaded", &|| gamma.title().as_deref() == Some("video-neutral"));
        let end = Instant::now() + Duration::from_millis(2200);
        while Instant::now() < end { step(); }
        assert_eq!(beta.uri().as_deref(),Some("http://127.0.0.1:18765/player.html?stream=twitch/beta"));
        let after = sample(beta);
        assert_eq!(before["origin"], after["origin"]);
        assert_ne!(before["time"], after["time"]);
        assert_eq!(h.lives.fixture_watching()[1].1.as_ref(), Some(beta));
        assert_eq!(count(true,false), 2);
        assert_eq!(count(false,false), 1);
        assert!(crate::chrome_restock::live_playback_preference(&dir, 1, "Alpha"));
        assert!(sample(&gamma)["frames"].as_u64().unwrap_or(0)>0);
        h.lives.fixture_clear_manual();
        wait("Auto fills the released manual slot", &|| count(true,false)==3);
        // The priority list, not the old focus, chooses who takes the vacancy.
        let (url, replacement) = TEST_RUNTIME_MEDIA.with(|events| {
            let events = events.borrow();
            let start = events.iter().rev().find(|e| e.0 && e.2.starts_with("https://www.twitch.tv/")).unwrap();
            (start.2.clone(), start.3.upgrade().unwrap())
        });
        assert!(matches!(url.as_str(), "https://www.twitch.tv/alpha" | "https://www.twitch.tv/gamma"));
        assert_ne!(replacement, failed_twitch);
        assert_ne!(replacement, gamma);
        failed_twitch = replacement;
        wait("new Auto player ready", &|| failed_twitch.title().as_deref()==Some("video-neutral"));
        let expected = format!("twitch/{}", url.rsplit('/').next().unwrap());
        assert_eq!(sample(&failed_twitch)["stream"], expected);
        assert!(beta.parent().is_some());
        eprintln!("TWITCH_THIRD_PICK auto=true beta_continues=true gamma_moving=true slot_refilled=true");
    }
    let retired = usize::from(direct);
    failed_twitch.load_uri("about:blank");
    wait("changed Twitch document retires Auto view", &|| count(false, false) == retired + 1);
    assert!(failed_twitch.parent().is_none());
    #[cfg(feature = "dev-logs")]
    {
        h.lives.tick_twitch_trials();
        assert!(!h.lives.fixture_trial_running(1), "a changed player must stop the measurement");
    }
    let starts_after_failure = count(true, false);
    let retry_window = Instant::now() + Duration::from_millis(2300);
    while Instant::now() < retry_window {
        step();
    }
    assert_eq!(count(true, false), starts_after_failure, "failed Twitch route must not be restarted immediately");

    nav("jogo");
    wait("game foreground before outage", &|| !h.page.is_mapped() && game.is_active());
    let owner = h.lives.twitch_owner(1).unwrap();
    let beta = &views["https://www.twitch.tv/beta"];
    let before = sample(beta);
    status.connected = false;
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    h.lives.fixture_twitch_live(1, &["https://www.twitch.tv/beta".into()]);
    TEST_KICK_CONFIRMATION.with(|entry| entry.replace(Some(proof)));
    let until = Instant::now() + Duration::from_millis(3200);
    while Instant::now() < until { step(); }
    let after = sample(beta);
    assert_eq!(h.lives.twitch_owner(1), Some(owner));
    assert_eq!(before["origin"], after["origin"]);
    assert!(after["frames"].as_u64().unwrap() > before["frames"].as_u64().unwrap());
    assert!(after["time"].as_f64().unwrap() > before["time"].as_f64().unwrap());
    assert_eq!(count(false, false), retired + 1);
    assert_eq!(count(true, true), 2, "late game proof cannot restart Kick");
    assert!(game.is_active() && !h.lives.root.is_mapped());
    h.lives.fixture_twitch_live(1, &[]);
    wait("confirmed offline retires beta", &|| count(false, false) == retired + 2);
    assert!(beta.parent().is_none());
    assert_eq!(count(true, false), starts_after_failure);
    eprintln!("AUTO_SAME_ACCOUNT_REVOCATION kick_only=true game_outage=preserved offline=retired new_starts=0");
    super::fixture_stop_auto_tick();
    wait("fixture timer stopped", &super::fixture_auto_tick_stopped);
    TEST_KICK_CONFIRMATION.with(|entry| entry.replace(None));
    drop(views);
    for window in app.windows() {
        window.set_child(gtk::Widget::NONE);
        app.remove_window(&window);
        window.close();
    }
    host.unlock().unwrap();
}
