#[test]
#[ignore = "private GTK/WebKit, two loopback origins"]
fn idleterino_direct_repeat_releases_rotation() {
    use crate::chrome_lives_auto::{Channel as Stream, Platform as Provider, Scope};
    use std::collections::BTreeSet;

    assert!(idleterino::enabled() && std::env::var_os("FIXTURE_LOCAL_LOADS").is_some());
    gtk::init().unwrap();
    let _drain = DrainWebKit;
    let dir = std::env::temp_dir().join(format!("pk-rotation-{}", gtk::glib::uuid_string_random()));
    crate::private_dir(&dir).unwrap();
    let lock = std::fs::File::create(dir.join("conta-1.lock")).unwrap();
    lock.try_lock().unwrap();
    let scope = Scope {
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
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), Some(&dir));
    page.enable_media(&dir);
    page.fixture_account_session(1, webkit6::NetworkSession::new_ephemeral());
    let window = gtk::Window::builder().child(&page.root).build();
    window.present();
    fixture_wait("Lives mapped", &|| page.root.is_mapped());
    page.set_auto_scope(1, Some((&scope.character, &scope.session)));
    page.auto.set_active(true);
    assert_eq!(page.player.title.text(), "Carregando canais…");
    page.set_catalog(&[], &[], true);
    assert_eq!(page.player.title.text(), "Sem canais ao vivo");
    page.auto.set_active(false);
    assert_eq!(page.player.title.text(), "Nenhuma live selecionada");
    page.auto.set_active(true);
    assert_eq!(page.player.title.text(), "Sem canais ao vivo");
    page.set_catalog(&[], &[], false);
    assert_eq!(page.player.title.text(), "Carregando canais…");
    page.auto.set_active(false);
    fixture_verified_twitch(&page, 1, "fixture_viewer");
    page.points_viewer("fixture_viewer");
    let profile = page.shown_twitch_profile().unwrap();
    assert!(page.set_twitch_option(&profile, |prefs| {
        prefs.favorites.insert("beta".into());
        prefs.favorites.insert("alpha".into());
        prefs.excluded.insert("gamma".into());
    }));
    page.auto.set_active(true);
    assert!(page.auto.is_active());

    let streams = ["alpha", "beta", "gamma"].map(|slug| Stream {
        platform: Provider::Twitch,
        url: format!("https://www.twitch.tv/{slug}"),
    });
    let owner = page.twitch_owner(1).unwrap();
    fixture_twitch_feed(&page, 1, &streams.each_ref().map(|stream| stream.url.clone()));
    let automatic = || {
        let manual = page.auto_manual_url(1);
        let eligible = streams.iter().filter(|s| Some(&s.url) != manual.as_ref()).collect();
        page.choose_twitch_for_owner(&owner, &eligible, &BTreeSet::new(), manual.is_some()).unwrap()
    };
    page.fixture_select_stream("twitch", "alpha");
    assert_eq!(page.auto_manual_url(1).as_ref(), Some(&streams[0].url));
    let beta = page.fixture_existing_stream_button("twitch", "beta");
    beta.emit_clicked();
    assert_eq!(page.auto_manual_url(1).as_ref(), Some(&streams[1].url));
    assert_eq!(automatic(), BTreeSet::from([streams[0].clone()]));
    let (player, _) = page.fixture_default_views().unwrap();
    let other_deadline = page.program.borrow()[0].rotate_after;
    assert_eq!(beta.tooltip_text().as_deref(), Some("Liberar este canal para o rodízio"));
    beta.emit_clicked();
    assert!(page.selected.borrow().is_none() && page.loaded_channel.borrow().is_none());
    assert!(page.auto_manual_url(1).is_none() && player.parent().is_none());
    assert!(!beta.has_css_class("selected") && beta.tooltip_text().is_none());
    assert!(page.selection_resume_timer.borrow().is_none());
    assert_eq!(page.program.borrow()[0].rotate_after, other_deadline);
    assert!(page.program.borrow()[0].saved.prefs.favorites.contains("beta"));
    assert!(page.shown_twitch_profile().as_ref() == Some(&profile));
    assert!(page.auto.is_active());
    assert!(page.twitch_auto_enabled(1));
    assert!(!crate::chrome_restock::live_playback_preference(&dir, 1, &scope.character),
        "slot playback cannot grant a game authorization");
    assert_eq!(automatic(), BTreeSet::from([streams[0].clone(), streams[1].clone()]));

    page.fixture_select_stream("twitch", "alpha");
    let offline_deadline = page.program.borrow()[0].rotate_after;
    assert_eq!(page.auto_manual_url(1).as_ref(), Some(&streams[0].url));
    let mut stale_owner = owner.clone();
    stale_owner.generation += 1;
    assert!(!page.confirm_twitch_offline(&stale_owner, &streams[0].url));
    assert!(page.twitch_candidates(1).contains(&streams[0].url));
    let (ending, _) = page.fixture_default_views().unwrap();
    fixture_wait("current direct Twitch player", &|| !ending.is_loading() && ending.uri().is_some());
    ending.evaluate_javascript(
        r#"document.querySelector('video')?.pause(); document.body.innerHTML='<h2>Canal offline</h2>'; true"#,
        None, None, gtk::gio::Cancellable::NONE, |r| { r.unwrap(); },
    );
    fixture_wait("direct offline notice releases the manual slot", &|| page.selected.borrow().is_none());
    assert!(page.selected.borrow().is_none() && page.loaded_channel.borrow().is_none());
    assert!(page.auto.is_active() && page.twitch_auto_enabled(1));
    assert_eq!(page.twitch_candidates(1), [streams[1].url.clone(), streams[2].url.clone()]);
    let online: Vec<_> = page.twitch_candidates(1).into_iter().map(|url| Stream { platform: Provider::Twitch, url }).collect();
    let eligible: BTreeSet<_> = online.iter().collect();
    let replacement = page.choose_twitch_for_owner(
        &owner,
        &eligible,
        &BTreeSet::from([&streams[0], &streams[1]]),
        false,
    ).unwrap();
    assert_eq!(replacement, BTreeSet::from([streams[1].clone()]), "excluded partner cannot fill a vacancy");
    assert!(page.set_twitch_option(&profile, |prefs| { prefs.excluded.remove("gamma"); }));
    let replacement = page.choose_twitch_for_owner(&owner, &eligible, &BTreeSet::from([&streams[1]]), false).unwrap();
    assert_eq!(replacement, BTreeSet::from([streams[1].clone(), streams[2].clone()]));
    assert_eq!(page.program.borrow()[0].rotate_after, offline_deadline);
    assert!(page.program.borrow()[0].saved.prefs.favorites.contains("alpha"));

    page.auto.set_active(false);
    assert!(!page.auto.is_active() && !page.twitch_auto_enabled(1));
    assert_eq!(page.twitch_owner(1), Some(owner.clone()));
    let beta = page.fixture_existing_stream_button("twitch", "beta");
    beta.emit_clicked();
    let views = page.fixture_default_views().unwrap();
    views.0.set_visible(false);
    beta.emit_clicked();
    assert!(views.0.get_visible());
    assert_eq!(page.auto_manual_url(1).as_ref(), Some(&streams[1].url));
    assert_eq!(page.fixture_default_views(), Some(views.clone()));
    page.auto.set_active(true);
    assert_eq!(beta.tooltip_text().as_deref(), Some("Liberar este canal para o rodízio"));
    page.revoke_twitch_profile(1);
    assert_eq!(beta.tooltip_text().as_deref(), Some("Tentar retomar vídeo do canal"));
    fixture_verified_twitch(&page, 1, "fixture_viewer");
    assert_ne!(page.twitch_owner(1).unwrap().generation, owner.generation);
    assert_eq!(beta.tooltip_text().as_deref(), Some("Liberar este canal para o rodízio"));
    assert_eq!(page.fixture_default_views(), Some(views));
    window.close();
    drop(lock);
    std::fs::remove_dir_all(dir).unwrap();
}
