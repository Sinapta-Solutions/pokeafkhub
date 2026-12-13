#[test]
#[ignore = "private GTK/WebKit, two loopback origins"]
fn idleterino_direct_first_chat_without_manual() {
    use webkit6::{NetworkSession, WebView, prelude::*};
    assert!(idleterino::enabled() && std::env::var_os("FIXTURE_LOCAL_LOADS").is_some());
    gtk::init().unwrap();
    let _drain = DrainWebKit;
    let css = gtk::CssProvider::new();
    css.load_from_data(STYLE);
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let capture = |name: &str| {
        if let Some(dest) = std::env::var_os("FIXTURE_CAPTURE_DIR") {
            let file = std::path::PathBuf::from(dest).join(format!("chat-{name}.png"));
            assert!(std::process::Command::new("/usr/bin/grim").arg(file).status().unwrap().success());
        }
    };
    let dir = std::env::temp_dir().join(format!("pk-chat-{}", gtk::glib::uuid_string_random()));
    crate::private_dir(&dir).unwrap();
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| panic!("official link")), Some(&dir));
    let one = NetworkSession::new_ephemeral();
    let two = NetworkSession::new_ephemeral();
    page.fixture_account_session(1, one.clone());
    page.fixture_account_session(2, two.clone());
    let stage = gtk::Overlay::new();
    let root = gtk::Overlay::new();
    root.set_child(Some(&stage));
    root.add_overlay(&page.root);
    root.set_measure_overlay(&page.root, true);
    page.set_auto_video_parking(stage.clone());
    let window = gtk::Window::builder()
        .default_width(1250)
        .default_height(820)
        .child(&root)
        .build();
    let visible = || page.chat.root.last_child().and_downcast::<WebView>();
    let loading = || {
        let cover = page.chat.root.last_child().and_downcast::<gtk::Label>().unwrap();
        assert_eq!(cover.text(), "Carregando chat…");
        assert!(cover.is_visible() && cover.has_css_class("lives-chat"));
        let view = cover.prev_sibling().and_downcast::<WebView>().unwrap();
        assert!(view.is_visible() && view.is_loading());
        (cover, view)
    };
    let expect_chat = |slug: &str, session: &NetworkSession| {
        let uri = format!("http://127.0.0.1:18766/popout/{slug}/chat.html?darkpopout");
        fixture_wait("only the first chat", &|| {
            visible().is_some_and(|v| {
                v.is_mapped() && v.is_visible() && !v.is_loading() && v.uri().as_deref() == Some(uri.as_str())
            })
        });
        let chat = visible().unwrap();
        assert_eq!(chat.network_session().as_ref(), Some(session));
        assert!(chat.can_target() && chat.is_muted() && !page.composer.is_visible());
        assert!(page.selected.borrow().is_none() && page.loaded_channel.borrow().is_none());
        assert!(page.media.borrow().is_none() && page.auto_manual_url(page.account.get()).is_none());
        chat
    };
    let live = ["alpha", "beta"].map(|slug| format!("https://www.twitch.tv/{slug}"));
    window.present();
    fixture_wait("Lives before catalog", &|| page.root.is_mapped());
    assert!(visible().is_none() && !page.auto.is_active());
    page.show_game_wait(false);
    assert_eq!(page.player.title.text(), "Jogo desconectado");
    assert_eq!(page.auto_state.text(), "Em espera");
    fixture_quiet(120);
    capture("disconnected");
    page.show_game_wait(true);
    assert_eq!(page.player.title.text(), "Confirmando conta…");
    page.set_auto_scope(1, Some(("Demo", "doc-chat")));
    assert_eq!(page.auto_state.text(), "Desligado");
    let empty = page.chat.root.last_child();
    let waiting = Media::new_view(&one);
    stage.add_overlay(&waiting);
    page.register_direct_auto(1, &live[1], &waiting, None);
    page.set_catalog(&live[1..], &[], true);
    assert_eq!(page.chat.root.last_child(), empty, "no competing popout during Auto startup");
    assert!(page.previews[0].loading.is_mapped());
    assert!(page.previews[0].loading.text().contains("beta"));
    assert!(!page.previewing(&waiting));
    let other = Media::new_view(&one);
    stage.add_overlay(&other);
    page.register_direct_auto(1, &live[0], &other, None);
    page.set_catalog(&live, &[], true);
    fixture_quiet(120);
    for (slot, slug) in page.previews.iter().zip(["alpha","beta"]) {
        assert!(slot.loading.is_mapped() && slot.loading.text().contains(slug));
        assert!(!slot.button.is_visible() && !slot.photo.is_visible());
    }
    // Show the real waiting cover before the chat's first document arrives.
    let pending_chat = page.new_direct_chat(1, &one);
    page.chat.root.add_overlay(&pending_chat);
    fixture_quiet(120);
    assert_eq!(page.chat.root.last_child().and_downcast::<gtk::Label>().unwrap().text(), "Carregando chat…");
    capture("pending");
    page.chat.root.remove_overlay(&pending_chat);
    assert_eq!(page.chat.root.last_child(), empty);
    page.set_catalog(&live[1..], &[], true);
    page.unregister_direct_auto(1, &live[0], &other);
    stage.remove_overlay(&other);
    assert!(!page.previews[1].tile.is_visible());
    page.unregister_direct_auto(1, &live[1], &waiting);
    stage.remove_overlay(&waiting);
    let (stale_cover, stale) = loading();
    page.set_catalog(&live, &[], true);
    let (cover, pending) = loading();
    assert!(stale_cover.parent().is_none() && stale.parent().is_none());
    stale.notify("is-loading");
    assert_eq!(loading().0, cover, "an old chat cannot dismiss the new cover");
    let provisional = expect_chat("alpha", &one);
    assert_eq!(pending, provisional);
    assert!(cover.parent().is_none());
    page.set_auto_scope(1, Some(("Demo", "doc-chat")));
    page.fixture_auto_mark_confirmed(1);
    page.points_viewer("first_viewer");
    page.sync_twitch_list();
    let former = expect_chat("alpha", &one);
    assert_ne!(former, provisional);
    page.points_viewer("second_viewer");
    assert!(former.parent().is_none());
    page.sync_twitch_list();
    let first = expect_chat("alpha", &one);
    assert_ne!(first, former);
    page.points_viewer("second_viewer");
    assert_eq!(expect_chat("alpha", &one), first);
    assert!(page.direct_players.borrow().is_empty() && page.watches.borrow().is_empty());
    let content = gtk::glib::MainContext::default()
        .block_on(first.evaluate_javascript_future(
            "document.querySelector('textarea') !== null && !document.querySelector('video') && document.body.innerText.includes('731')",
            None, None,
        ))
        .unwrap();
    assert!(content.to_boolean());
    let scrolled = gtk::glib::MainContext::default()
        .block_on(first.evaluate_javascript_future(
            r#"(() => {
                const sample = document.createElement('div');
                sample.style.cssText = 'height:20px;overflow:auto;width:120px';
                sample.innerHTML = '<div style="height:120px"></div>';
                document.body.append(sample);
                sample.scrollTop = 45;
                const ok = getComputedStyle(sample).scrollbarWidth === 'none' && sample.scrollTop === 45;
                sample.remove();
                return ok;
            })()"#,
            None, None,
        ))
        .unwrap();
    assert!(scrolled.to_boolean(), "chat scroll remains usable without a visible bar");
    let starts = Rc::new(Cell::new(0));
    first.connect_load_changed({
        let starts = starts.clone();
        move |_, event| {
            if event == webkit6::LoadEvent::Started {
                starts.set(starts.get() + 1);
            }
        }
    });
    page.set_catalog(&live, &[], true);
    page.refresh();
    fixture_quiet(100);
    assert_eq!(expect_chat("alpha", &one), first);
    assert_eq!(starts.get(), 0);
    page.update_catalog_with_history(&[], &[], &BTreeMap::new(), true, Some(&live), None);
    assert!(visible().is_none(), "stale rows are not live");
    page.update_catalog_with_history(&live, &[], &BTreeMap::new(), true, None, None);
    expect_chat("alpha", &one);
    page.set_catalog(&live[1..], &[], true);
    let second = expect_chat("beta", &one);
    assert!(first.parent().is_none());
    page.fixture_existing_stream_button("twitch", "beta").emit_clicked();
    let manual = page.fixture_default_views().unwrap();
    assert!(page.previews[0].loading.is_visible());
    assert!(page.previews[0].loading.text().contains("beta"));
    fixture_wait("manual video uncovers after navigation", &|| {
        !manual.0.is_loading() && !page.previews[0].loading.is_visible()
    });
    assert_eq!(manual.1, second, "manual focus reuses the default chat");
    page.set_catalog(&live[..1], &[], true);
    assert_eq!(page.auto_manual_url(1).as_ref(), Some(&live[1]));
    assert_eq!(visible().as_ref(), Some(&manual.1));
    page.selected.take();
    page.show_selection(false);
    expect_chat("alpha", &one);
    assert!(manual.0.parent().is_none() && manual.1.parent().is_none());

    // The watched channel outranks the first live row, even in photo mode.
    page.set_catalog(&live[1..], &[], true);
    let before_auto = expect_chat("beta", &one);
    let reloads = Rc::new(Cell::new(0));
    before_auto.connect_load_changed({
        let reloads = reloads.clone();
        move |_, event| {
            if event == webkit6::LoadEvent::Started {
                reloads.set(reloads.get() + 1);
            }
        }
    });
    let beta = Channel::link(&live[1]).unwrap();
    let routes = beta.direct_routes();
    let player = Media::new_view(&one);
    stage.add_overlay(&player);
    let chat = page.prepare_auto_chat(1, &one, &stage, &routes.chat);
    assert_eq!(chat, before_auto);
    page.register_direct_auto(1, &beta.url(), &player, Some(&chat));
    assert!(page.points.list_changed.get());
    page.sync_twitch_list();
    player.load_uri(&routes.player);
    fixture_wait("first watched preview", &|| page.previewing(&player));
    page.set_catalog(&live, &[], true);
    assert_eq!(expect_chat("beta", &one), chat);
    assert!(!page.previews[0].loading.is_visible());
    let pending_player = Media::new_view(&one);
    stage.add_overlay(&pending_player);
    page.register_direct_auto(1, &live[0], &pending_player, None);
    page.refresh_previews();
    fixture_quiet(100);
    assert_eq!(page.fixture_watching()[0].1.as_ref(), Some(&player));
    assert!(page.previews[1].loading.is_mapped());
    assert!(!page.previewing(&pending_player));
    assert_eq!(expect_chat("beta", &one), chat);
    capture("one-ready");
    page.unregister_direct_auto(1, &live[0], &pending_player);
    stage.remove_overlay(&pending_player);
    assert!(page.direct_chat_parked(&chat) && !page.direct_focused(1, &player));
    page.sync_default_chat(Some(&Channel::link(&live[0]).unwrap()));
    assert_eq!(visible().as_ref(), Some(&chat), "a new first preview preserves the watched chat");
    page.root.set_visible(false);
    assert_eq!(chat.parent().as_ref(), Some(stage.upcast_ref()));
    assert!(!chat.can_target());
    page.root.set_visible(true);
    assert_eq!(expect_chat("beta", &one), chat);
    assert_eq!(reloads.get(), 0, "the Auto chat keeps its document");
    // Same Hub slot, same WebKit session, different confirmed Twitch viewer.
    let player_starts = Rc::new(Cell::new(0));
    player.connect_load_changed({
        let starts = player_starts.clone();
        move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get()+1); }
    });
    page.points_viewer("third_viewer");
    page.sync_twitch_list();
    assert_eq!(loading().1, chat, "cover the previous viewer until reload completes");
    fixture_wait("fresh chat after identity change", &|| reloads.get() == 1 && !chat.is_loading());
    assert_eq!(expect_chat("beta", &one), chat);
    assert_eq!(player_starts.get(), 0);
    assert_eq!(reloads.get(), 1);
    eprintln!("FIRST_CHAT selected=false spare_slots=0 same_viewer_reloads=0 switched_viewer_chat_loads=1 player_loads=0");
    page.park_preview(&player);
    assert_eq!(chat.parent().as_ref(), Some(stage.upcast_ref()));
    page.unregister_direct_auto(1, &beta.url(), &player);
    stage.remove_overlay(&player);
    stage.remove_overlay(&chat);
    // The toolbar consumes the order change on its next tick.
    assert!(page.points.list_changed.get());
    page.sync_twitch_list();
    assert_eq!(page.selection_buttons.borrow()[0].0.name, "alpha");
    let old = expect_chat("alpha", &one);
    assert!(page.select_account(2));
    assert!(old.parent().is_none() && visible().is_none());
    page.set_catalog(&live, &[], true);
    let current = expect_chat("alpha", &two);
    current.reload();
    let (failed_cover, _) = loading();
    let error = gtk::glib::Error::new(webkit6::NetworkError::Transport, "fixture");
    current.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &current.uri().unwrap(), &error]);
    assert!(!current.is_visible() && failed_cover.parent().is_none());
    page.twitch_logged_out.set([false, true, false, false]);
    page.forget_twitch_confirmation(2);
    page.refresh();
    assert!(current.parent().is_none() && visible().is_none());
    window.close();
}
