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
    page.fixture_select_stream("twitch", "alpha");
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
        let chat_uri = format!("http://127.0.0.1:18766/popout/{slug}/chat.html?popout=");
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
        player.evaluate_javascript(r#"{
            const v = document.querySelector('video');
            const before = v.getVideoPlaybackQuality().totalVideoFrames;
            v.addEventListener('timeupdate', () => {
                if (!v.paused && v.currentTime > 0 && v.getVideoPlaybackQuality().totalVideoFrames > before)
                    document.title = 'moving';
            });
        }"#, None, None, gtk::gio::Cancellable::NONE, |r| { r.unwrap(); });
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
    let (player, _) = previous.unwrap();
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
    page.video_resume.emit_clicked();
    fixture_wait("explicit resume", &|| {
        player.title().as_deref() == Some("moving")
    });
    page.fixture_hold_chat_balance();
    fixture_wait("hold a sample from account 1", &|| {
        page.fixture_held_chat_balance() == Some(731)
    });
    let second = webkit6::NetworkSession::new_ephemeral();
    page.fixture_account_session(2, second.clone());
    assert!(page.select_account(2));
    page.fixture_select_stream("twitch", "beta");
    page.fixture_deliver_chat_balance();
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
    eprintln!("DIRECT_ACCOUNT_SWITCH stale_discarded=true no_anonymous_balance=true");
    page.fixture_clear_manual();
    window.close();
}
