use super::*;
use webkit6::prelude::*;

#[test]
#[ignore = "private GTK/WebKit compositor only"]
fn channel_pilot_selects_twitch_and_keeps_kick_fallback_on_refusal() {
    gtk::init().unwrap();
    let css = gtk::CssProvider::new();
    css.load_from_data(&format!("{STYLE}\n{}", crate::chrome_pages::TOAST_STYLE));
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
    let session = webkit6::NetworkSession::new_ephemeral();
    page.fixture_account_session(1, session.clone());
    let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
    window.present();
    let pump = || {
        let context = gtk::glib::MainContext::default();
        while context.pending() { context.iteration(false); }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let until = |ready: &dyn Fn() -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !ready() && std::time::Instant::now() < deadline { pump(); }
        assert!(ready(), "channel selection fixture timed out");
    };
    until(&|| page.root.is_mapped() && page.player.root.width() > 200 && page.chat.root.width() > 100);
    page.fixture_select_alpha();
    until(&|| page.channel_pilot.borrow().as_ref().is_some_and(|p| p.accepted.is_some()));
    let twitch = page.channel_pilot.borrow().as_ref().unwrap().view.clone();
    let (player, chat) = page.fixture_default_views().unwrap();
    assert_eq!(twitch.network_session(), Some(session));
    assert!(!player.is_visible() && !chat.is_visible());
    let check = Rc::new(RefCell::new(None));
    twitch.evaluate_javascript(
        "String(!!document.querySelector('.persistent-player video') && !!document.querySelector('.chat-shell textarea') && !!document.getElementById('pk-twitch-channel-fit'))",
        None, None, gtk::gio::Cancellable::NONE, {
            let check = check.clone();
            move |result| {
                check.replace(Some(result.unwrap().to_str().to_string()));
            }
        },
    );
    until(&|| check.borrow().is_some());
    assert_eq!(check.borrow().as_deref(), Some("true"));
    eprintln!("TWITCH_SELECTION player_and_chat=mounted session=current");
    twitch.evaluate_javascript("history.pushState({}, '', '/other'); 'ok'", None, None, gtk::gio::Cancellable::NONE, |_| {});
    until(&|| twitch.parent().is_none() && player.is_visible() && chat.is_visible());
    eprintln!("TWITCH_SELECTION route_changed fallback=restored");
    let starts = page.fixture_media_load_count().0;
    assert!(std::env::var_os("POKEHUB_DEV_KICK_PAGE").is_none());
    page.fixture_select_kick();
    assert_eq!(page.fixture_media_load_count().0, starts, "Kick selection must also try the official page first");
    until(&|| page.channel_pilot_stable_count.get() == u8::MAX);
    assert_eq!(page.fixture_media_load_count().0, starts + 1);
    let ticket = page.channel_pilot_ticket.get();
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(350);
    while std::time::Instant::now() < deadline { pump(); }
    assert_eq!(page.channel_pilot_ticket.get(), ticket);
    assert!(page.channel_pilot.borrow().is_none());
    let (player, chat) = page.fixture_default_views().unwrap();
    assert!(player.is_visible() && chat.is_visible());
    eprintln!("KICK_REFUSAL attempts=1 fallback=visible");
    window.close();
}

#[test]
#[ignore = "private GTK/WebKit compositor only"]
fn manual_twitch_tries_official_before_starting_the_embed() {
    gtk::init().unwrap();
    let css = gtk::CssProvider::new();
    css.load_from_data(&format!("{STYLE}\n{}", crate::chrome_pages::TOAST_STYLE));
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
    let session = webkit6::NetworkSession::new_ephemeral();
    page.fixture_account_session(1, session.clone());
    let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
    window.present();
    let pump = || {
        let context = gtk::glib::MainContext::default();
        while context.pending() { context.iteration(false); }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let until = |ready: &dyn Fn() -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !ready() && std::time::Instant::now() < deadline { pump(); }
        assert!(ready(), "channel selection fixture timed out");
    };
    until(&|| page.root.is_mapped() && page.player.root.width() > 200 && page.chat.root.width() > 100);
    assert!(std::env::var_os("POKEHUB_DEV_TWITCH_PAGE").is_none());
    page.fixture_select_alpha();
    assert_eq!(page.fixture_media_load_count().0, 0, "selection must not start the embed ahead of the official document");
    until(&|| page.published_channel());
    assert_eq!(page.fixture_media_load_count().0, 0);
    let native = page.channel_pilot.borrow().as_ref().unwrap().view.clone();
    let (player, _) = page.fixture_default_views().unwrap();
    assert!(!player.is_visible());
    assert_eq!(native.network_session(), Some(session));
    page.video_resume.emit_clicked();
    assert_eq!(page.fixture_media_load_count().0, 0);
    let other = "https://www.twitch.tv/other".to_owned();
    page.set_catalog(&["https://www.twitch.tv/alpha".into(), other], &[], true);
    page.fixture_existing_stream_button("twitch", "other").emit_clicked();
    assert!(native.parent().is_none());
    assert_eq!(page.fixture_media_load_count().0, 0, "switching channels must not start the previous fallback");
    page.fixture_existing_stream_button("twitch", "alpha").emit_clicked();
    until(&|| page.published_channel());
    let native = page.channel_pilot.borrow().as_ref().unwrap().view.clone();
    let (player, _) = page.fixture_default_views().unwrap();
    native.evaluate_javascript("history.pushState({}, '', '/other'); 'ok'", None, None,
        gtk::gio::Cancellable::NONE, |_| {});
    until(&|| native.parent().is_none() && player.is_visible() && page.fixture_media_load_count().0 == 1);
    assert_eq!(page.fixture_media_load_count().0, 1);
    eprintln!("TWITCH_FIRST official=accepted parallel_embed_loads=0 revoked_fallback_loads=1");

    page.set_catalog(&["https://www.twitch.tv/refusal".into()], &[], true);
    let button = page.fixture_existing_stream_button("twitch", "refusal");
    button.emit_clicked();
    assert_eq!(page.fixture_media_load_count().0, 1, "new selection should try official before starting its fallback");
    until(&|| page.channel_pilot_stable_count.get() == u8::MAX && page.fixture_media_load_count().0 == 2);
    assert!(page.channel_pilot.borrow().is_none());
    eprintln!("TWITCH_FIRST unavailable_document_fallback_loads=1");
    window.close();
}

#[test]
#[ignore = "private GTK/WebKit compositor only"]
fn native_twitch_keeps_its_document_through_lives_navigation() {
    use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
    gtk::init().unwrap();
    let css = gtk::CssProvider::new();
    css.load_from_data(STYLE);
    gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
    let session = webkit6::NetworkSession::new_ephemeral();
    page.fixture_account_session(1, session.clone());
    let pages = gtk::Stack::new();
    pages.add_named(&page.root, Some("lives"));
    pages.add_named(&gtk::Label::new(Some("Resumo")), Some("resumo"));
    pages.add_named(&gtk::Label::new(Some("Alertas")), Some("alertas"));
    pages.add_named(&gtk::Label::new(Some("Ajustes")), Some("ajustes"));
    let window = gtk::Window::builder().default_width(1024).default_height(760).child(&pages).build();
    window.present();
    let pump = || {
        let context = gtk::glib::MainContext::default();
        while context.pending() { context.iteration(false); }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let until = |name: &str, ready: &dyn Fn() -> bool| {
        let limit = if name == "published" { 32 } else { 8 };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(limit);
        while !ready() && std::time::Instant::now() < deadline { pump(); }
        assert!(ready(), "native navigation: {name}");
    };
    until("Lives mapped", &|| page.root.is_mapped() && page.player.root.width() > 200);
    let late_chat_loss = std::env::var_os("FIXTURE_PARKED_CHAT_LOSS").is_some();
    let want_separate_chat = std::env::var_os("FIXTURE_PARK_NATIVE_WITH_SEPARATE_CHAT").is_some();
    let slug = if want_separate_chat { "nochat" } else { "alpha" };
    page.set_catalog(&[format!("https://www.twitch.tv/{slug}")], &[], true);
    page.fixture_existing_stream_button("twitch", slug).emit_clicked();
    until("published", &|| page.channel_pilot.borrow().as_ref().is_some_and(|owner| owner.accepted.is_some()));
    let view = page.channel_pilot.borrow().as_ref().unwrap().view.clone();
    let (fallback, chat) = page.fixture_default_views().unwrap();
    if late_chat_loss {
        page.fixture_auto_mark_confirmed(1);
        let popout = "https://www.twitch.tv/popout/alpha/chat";
        chat.load_html(
            "<div class='community-points-summary'><span data-test-selector='copo-balance-string'>300</span></div>",
            Some(popout),
        );
        until("fixture popout loaded", &|| chat.uri().as_deref() == Some(popout) && !chat.is_loading());
    }
    let parked = std::env::var_os("FIXTURE_PARK_NATIVE_VIEW").is_some();
    let stage = gtk::Fixed::new();
    stage.set_can_target(false);
    let backing = gtk::Window::new();
    if parked {
        backing.init_layer_shell();
        backing.set_layer(Layer::Background);
        backing.set_keyboard_mode(KeyboardMode::None);
        backing.set_exclusive_zone(-1);
        for edge in [Edge::Top, Edge::Right, Edge::Bottom, Edge::Left] {
            backing.set_anchor(edge, true);
        }
        let mask = gtk::Overlay::new();
        mask.add_css_class("background");
        mask.set_child(Some(&stage));
        let cover = gtk::DrawingArea::new();
        cover.set_draw_func(|_, cr, _, _| {
            cr.set_source_rgb(0.06, 0.07, 0.09);
            cr.paint().unwrap();
        });
        mask.add_overlay(&cover);
        backing.set_child(Some(&mask));
        backing.present();
        until("background mapped", &|| stage.is_mapped());
        page.set_channel_pilot_parking(stage.clone());
    }
    let load_count = Rc::new(Cell::new(0u32));
    for media in [&view, &fallback, &chat] {
        let counter = load_count.clone();
        media.connect_load_changed(move |_, event| {
            if event == webkit6::LoadEvent::Started { counter.set(counter.get() + 1); }
        });
    }
    let read = |script: &str| {
        let slot = Rc::new(RefCell::new(None));
        view.evaluate_javascript(script,
            None, None, gtk::gio::Cancellable::NONE, {
                let slot = slot.clone();
                move |result| { slot.replace(result.ok().map(|value| value.to_str().to_string())); }
            });
        until("sample", &|| slot.borrow().is_some());
        let value = slot.borrow_mut().take().unwrap();
        value
    };
    let sample = || {
        let value = read("JSON.stringify([performance.timeOrigin, document.querySelector('video').currentTime, document.querySelector('video').getVideoPlaybackQuality().totalVideoFrames, Number(document.hidden)])");
        serde_json::from_str::<[f64; 4]>(&value).unwrap()
    };
    until("program playing", &|| sample()[1] > 0.2);
    assert_eq!(page.channel_pilot.borrow().as_ref().unwrap().separate_chat, want_separate_chat);
    if parked && !want_separate_chat && !late_chat_loss {
        page.video_toggle.emit_clicked();
        until("video cover mapped", &|| page.video_cover.is_mapped());
    }
    if late_chat_loss {
        until("native balance before leaving Lives", &|| page.fixture_balance() == Some(650));
        page.fixture_hold_chat_balance();
        assert_eq!(read("document.querySelector('[data-test-selector=copo-balance-string]').textContent = '777'; 'ok'"), "ok");
        until("old native response held", &|| page.fixture_held_chat_balance() == Some(777));
        assert_eq!(page.fixture_balance(), Some(650));
    }
    let initial = sample();
    let mut advanced_while_away = true;
    for route in ["resumo", "jogo", "alertas", "ajustes"] {
        let before = sample();
        page.park_selected_video();
        if route == "jogo" {
            window.set_visible(false);
        } else {
            pages.set_visible_child_name(route);
        }
        until(route, &|| !page.root.is_mapped());
        assert_eq!(page.channel_pilot.borrow().as_ref().map(|owner| &owner.view), Some(&view), "{route} replaced the native document");
        assert_eq!(view.is_mapped(), parked, "{route} mapped-state control");
        if parked {
            assert!(!view.can_target() && !view.can_focus());
            assert_eq!(view.parent().as_ref(), Some(stage.upcast_ref()));
        }
        if late_chat_loss && route == "resumo" {
            assert!(parked && !want_separate_chat);
            let handoff = Rc::new(Cell::new(false));
            view.user_content_manager().unwrap().connect_script_message_received(Some("pokehubChannelFit"), {
                let handoff = handoff.clone();
                move |_, value| {
                    if value.is_string() && value.to_str().as_str() == "applied-separate-chat" {
                        handoff.set(true);
                    }
                }
            });
            assert_eq!(read("document.querySelector('.chat-room textarea').remove(); String(!document.querySelector('.chat-room textarea'))"), "true");
            until("official video refit without native chat", &|| handoff.get());
            eprintln!("PARKED_CHAT_LATE watcher=applied-separate-chat still_published={}", page.published_channel());
            assert!(page.published_channel(), "late chat handoff must preserve the parked video");
            assert_eq!(view.parent().as_ref(), Some(stage.upcast_ref()));
            assert!(!chat.is_mapped() && !fallback.is_visible());
            assert_eq!(page.fixture_balance(), None, "old balance must be cleared while Lives is hidden");
            page.fixture_hold_chat_balance();
        }
        let held = std::time::Instant::now();
        while held.elapsed().as_millis() < 1000 { pump(); }
        page.tick_channel_pilot(); // A frame callback may arrive while the stack child is unmapped.
        assert_eq!(page.channel_pilot.borrow().as_ref().map(|owner| &owner.view), Some(&view), "{route} late frame dropped the owner");
        let during = sample();
        eprintln!("NATIVE_BACKGROUND {route} parked={parked} before={before:?} during={during:?}");
        assert_eq!(during[0], before[0]);
        advanced_while_away &= during[1] > before[1] + 0.25 && during[2] > before[2];
        pages.set_visible_child_name("lives");
        window.set_visible(true);
        page.restore_selected_video();
        until("Lives restored", &|| view.is_mapped() && sample()[1] > during[1]);
        assert_eq!(sample()[0], initial[0]);
        let separate_chat = want_separate_chat || late_chat_loss;
        assert!(!fallback.is_visible() && chat.is_mapped() == separate_chat);
        if late_chat_loss && route == "resumo" {
            assert_eq!(page.fixture_held_chat_balance(), Some(777));
            page.fixture_deliver_chat_balance();
            assert_eq!(page.fixture_balance(), None, "old document may no longer supply the balance");
            until("popout sampled after return", &|| page.fixture_held_chat_balance() == Some(300));
            page.fixture_deliver_chat_balance();
            assert_eq!(page.fixture_balance(), Some(300));
            eprintln!("PARKED_CHAT_BALANCE before=650 hidden=unknown stale=777_rejected visible_popout=300");
        }
        if late_chat_loss {
            assert!(page.owns_visible_chat(1, &chat) && !page.owns_visible_chat(1, &view));
            assert_eq!(chat.network_session(), view.network_session());
            assert_eq!(page.fixture_media_load_count(), (0, 1));
        }
        if parked {
            assert!(view.can_target() && view.can_focus());
            assert_eq!(view.parent().as_ref(), Some(page.channel_pilot_surface.upcast_ref()));
            assert_eq!(page.channel_pilot_surface.first_child(), Some(view.clone().upcast()));
        }
    }
    assert_eq!(load_count.get(), 0, "navigation must not reload the media or chat");
    assert!(advanced_while_away, "fixture video must advance during every route");
    eprintln!("NATIVE_NAVIGATION same_document=true playback_returned=true fallback_hidden=true loads=0");
    if parked {
        page.park_selected_video();
        window.set_visible(false);
        assert_eq!(view.parent().as_ref(), Some(stage.upcast_ref()));
        page.select_account(2);
        assert!(stage.first_child().is_none() && !view.is_mapped(), "account switch must unmount parked media");
        assert!(page.channel_pilot.borrow().is_none());
    }
    backing.close();
    window.close();
}

#[test]
#[ignore = "private GTK/WebKit compositor only"]
fn native_twitch_hides_picture_with_same_player_and_chat() {
    gtk::init().unwrap();
    let css = gtk::CssProvider::new();
    css.load_from_data(STYLE);
    gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
    let session = webkit6::NetworkSession::new_ephemeral();
    page.fixture_account_session(1, session);
    page.fixture_auto_mark_confirmed(1);
    let pages = gtk::Stack::new();
    pages.add_named(&page.root, Some("lives"));
    pages.add_named(&gtk::Label::new(Some("Resumo")), Some("resumo"));
    pages.add_named(&gtk::Label::new(Some("Alertas")), Some("alertas"));
    pages.add_named(&gtk::Label::new(Some("Ajustes")), Some("ajustes"));
    let window = gtk::Window::builder().default_width(1024).default_height(760).child(&pages).build();
    window.present();
    let pump = || {
        let context = gtk::glib::MainContext::default();
        while context.pending() { context.iteration(false); }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let until = |name: &str, ready: &dyn Fn() -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while !ready() && std::time::Instant::now() < deadline { pump(); }
        assert!(ready(), "native navigation: {name}");
    };
    until("Lives mapped", &|| page.root.is_mapped() && page.player.root.width() > 200);
    page.fixture_select_alpha();
    until("published", &|| page.channel_pilot.borrow().as_ref().is_some_and(|owner| owner.accepted.is_some()));
    let view = page.channel_pilot.borrow().as_ref().unwrap().view.clone();
    let (fallback, chat) = page.fixture_default_views().unwrap();
    let load_count = Rc::new(Cell::new(0u32));
    for media in [&view, &fallback, &chat] {
        let counter = load_count.clone();
        media.connect_load_changed(move |_, event| {
            if event == webkit6::LoadEvent::Started { counter.set(counter.get() + 1); }
        });
    }
    let sample = || {
        let slot = Rc::new(RefCell::new(None));
        view.evaluate_javascript("JSON.stringify([performance.timeOrigin, document.querySelector('video').currentTime, document.querySelector('video').getVideoPlaybackQuality().totalVideoFrames, Number(document.hidden)])",
            None, None, gtk::gio::Cancellable::NONE, {
                let slot = slot.clone();
                move |result| { slot.replace(result.ok().map(|value| value.to_str().to_string())); }
            });
        until("sample", &|| slot.borrow().is_some());
        let raw = slot.borrow_mut().take().unwrap();
        serde_json::from_str::<[f64; 4]>(&raw).unwrap()
    };
    until("program playing", &|| sample()[1] > 0.2);
    until("native balance", &|| page.fixture_balance() == Some(650));
    let initial = sample();
    page.video_toggle.emit_clicked();
    assert!(page.video_cover.is_visible());
    assert!(page.published_channel(), "Ocultar vídeo retirou a página oficial publicada");
    assert_eq!(page.channel_pilot.borrow().as_ref().map(|owner| &owner.view), Some(&view));
    assert!(!fallback.is_visible() && !chat.is_visible(), "only the official chat should remain published");
    page.tick_channel_pilot();
    let current = page.selected.borrow().clone().unwrap();
    page.retry_video(&current);
    assert!(page.fixture_default_views().is_some_and(|(video, _)| video == fallback));
    until("cover allocated", &|| {
        let cover = page.video_cover.compute_bounds(&page.root);
        let player = page.player.root.compute_bounds(&page.root);
        page.video_cover.is_mapped() && cover.zip(player).is_some_and(|(cover, player)| {
            cover.width() > 200.0 && cover == player
        })
    });
    let pick_center = |widget: &gtk::Widget| {
        let rect = widget.compute_bounds(&page.root).unwrap();
        page.root.pick(
            f64::from(rect.x() + rect.width() / 2.0),
            f64::from(rect.y() + rect.height() / 2.0),
            gtk::PickFlags::DEFAULT,
        ).unwrap()
    };
    let player_hit = pick_center(page.player.root.upcast_ref());
    assert!(player_hit == page.video_cover.clone().upcast::<gtk::Widget>() || player_hit.is_ancestor(&page.video_cover),
        "video hit {} instead of cover", player_hit.type_().name());
    let chat_hit = pick_center(page.chat.root.upcast_ref());
    assert!(chat_hit == view.clone().upcast::<gtk::Widget>() || chat_hit.is_ancestor(&view));
    let balance = Rc::new(Cell::new(false));
    view.evaluate_javascript("document.querySelector('[data-test-selector=copo-balance-string]').textContent='700'",
        None, None, gtk::gio::Cancellable::NONE, {
            let balance = balance.clone();
            move |result| balance.set(result.is_ok())
        });
    until("updated official balance while picture hidden", &|| balance.get() && page.fixture_balance() == Some(700));
    until("video advances behind the cover", &|| sample()[2] >= initial[2] + 8.0);
    let during = sample();
    assert_eq!(during[0], initial[0]);
    page.video_toggle.emit_clicked();
    assert!(!page.video_cover.is_visible());
    assert!(page.published_channel());
    assert_eq!(sample()[0], initial[0]);
    assert_eq!(load_count.get(), 0);
    eprintln!("NATIVE_HIDE same_document=true playing=true frames={:.0}->{:.0} native_balance=650->700 fallback_hidden=true loads=0", initial[2], during[2]);
    page.video_toggle.emit_clicked();
    view.evaluate_javascript("history.pushState({}, '', '/other'); 'ok'", None, None,
        gtk::gio::Cancellable::NONE, |_| {});
    until("old route revoked", &|| view.parent().is_none());
    assert!(page.video_cover.is_visible());
    assert_eq!(page.video_cover.parent().as_ref(), Some(page.player.root.upcast_ref()));
    assert!(fallback.is_visible() && chat.is_visible());
    window.close();
}

#[test]
#[ignore = "private GTK/WebKit compositor only"]
fn native_twitch_balance_recovers_after_profile_and_revokes_if_renderer_exits() {
    gtk::init().unwrap();
    let css = gtk::CssProvider::new();
    css.load_from_data(&format!("{STYLE}\n{}", crate::chrome_pages::TOAST_STYLE));
    gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
    let session = webkit6::NetworkSession::new_ephemeral();
    page.fixture_account_session(1, session.clone());
    let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
    window.present();
    let until = |name: &str, ready: &dyn Fn() -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !ready() && std::time::Instant::now() < deadline {
            let context = gtk::glib::MainContext::default();
            while context.pending() { context.iteration(false); }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(ready(), "profile-to-channel fixture timed out: {name}");
    };
    until("Lives mapped", &|| page.root.is_mapped() && page.player.root.width() > 200);
    page.fixture_select_alpha();
    until("initial publication", &|| page.channel_pilot.borrow().as_ref().is_some_and(|pilot| pilot.accepted.is_some()));
    let (video, popout) = page.fixture_default_views().unwrap();
    assert!(page.fixture_balance().is_none(), "unconfirmed route cannot supply a balance");
    let popout_loads = Rc::new(Cell::new(0));
    popout.connect_load_changed({
        let popout_loads = popout_loads.clone();
        move |_, phase| if phase == webkit6::LoadEvent::Started { popout_loads.set(popout_loads.get()+1); }
    });
    page.login_controls[Platform::Twitch.index()].emit_clicked();
    let login = page.login_window.borrow().as_ref().unwrap().clone();
    let profile = login.child().unwrap().downcast::<webkit6::WebView>().unwrap();
    until("login mapped", &|| profile.is_mapped() && !profile.is_loading());
    assert!(page.channel_pilot.borrow().is_none());
    assert!(page.balance_login_suspended.get()[Platform::Twitch.index()]);
    profile.load_html("<h1>Profile Settings</h1><label id='label' for='username'>Username</label><input id='username' aria-labelledby='label' value='fixture_viewer' disabled>",
        Some("https://www.twitch.tv/settings/profile"));
    until("profile confirmed", &|| page.login_window.borrow().is_none());
    until("official chat balance", &|| page.fixture_balance() == Some(650));
    assert_eq!(page.balance_rows.borrow()[0].0.text(), "650");
    assert_eq!(popout_loads.get(), 0, "official chat resumes without loading the popout");
    assert!(!video.is_visible() && !popout.is_visible());
    assert!(!page.balance_login_suspended.get()[Platform::Twitch.index()]);
    let published = page.channel_pilot.borrow().as_ref().unwrap().view.clone();
    assert_eq!(published.network_session(), Some(session));

    let prior_twitch = Channel::named(Platform::Twitch, "old").unwrap();
    let prior_kick = Channel::named(Platform::Kick, "old").unwrap();
    let now = std::time::Instant::now();
    page.balance_history.borrow_mut().extend([(prior_twitch, 123, now), (prior_kick.clone(), 44, now)]);
    published.terminate_web_process();
    until("renderer gone", &|| page.channel_pilot.borrow().is_none() && popout.is_visible());
    assert_eq!(page.fixture_balance(), None);
    assert!(!page.balance_history.borrow().iter().any(|(channel, _, _)| channel.platform == Platform::Twitch));
    assert!(page.balance_history.borrow().iter().any(|(channel, value, _)| channel == &prior_kick && *value == 44));
    eprintln!("NATIVE_LOGIN profile=confirmed native_points=650 popout_loads=0 crash=cleared kick_history=preserved");
    window.close();
}

#[test]
#[ignore = "private GTK/WebKit compositor only"]
fn kick_visible_dynamic_geometry_neutral() {
    gtk::init().unwrap();
    let css = gtk::CssProvider::new();
    css.load_from_data(&format!("{STYLE}\n{}", crate::chrome_pages::TOAST_STYLE));
    gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_,_,_| {}), None);
    page.update_catalog(&[], &["https://kick.com/example".into()], &BTreeMap::new(), true);
    let outer = gtk::Overlay::new();
    outer.set_child(Some(&page.root));
    let surface = gtk::Fixed::new();
    outer.add_overlay(&surface);
    outer.set_clip_overlay(&surface, false);
    let session = webkit6::NetworkSession::new_ephemeral();
    page.fixture_account_session(1,session.clone());
    let view = Media::new_view(&session);
    surface.put(&view, 0.0, 0.0);
    let width: i32 = std::env::var("FIXTURE_LOGIN_WIDTH").unwrap().parse().unwrap();
    let window = gtk::Window::builder().default_width(width).default_height(760).child(&outer).build();
    window.present();
    let until = |ready: &dyn Fn() -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let ctx = gtk::glib::MainContext::default();
        while !ready() && std::time::Instant::now() < deadline {
            while ctx.pending() { ctx.iteration(false); }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(ready(), "GTK fixture timed out");
    };
    until(&|| page.root.is_mapped() && page.player.root.width() > 200 && page.chat.root.width() > 100);
    page.fixture_select_kick();
    assert_eq!(page.fixture_current_channel().as_deref(),Some("beta"));
    let (original_player,original_chat)=page.fixture_default_views().unwrap();
    assert_eq!(original_player.network_session(),Some(session.clone()));
    assert_eq!(original_chat.network_session(),Some(session.clone()));
    original_player.stop_loading();original_chat.stop_loading();
    original_player.set_visible(false);original_chat.set_visible(false);
    let settle = std::time::Instant::now() + std::time::Duration::from_millis(800);
    let ctx = gtk::glib::MainContext::default();
    while std::time::Instant::now() < settle { while ctx.pending() {ctx.iteration(false);} std::thread::sleep(std::time::Duration::from_millis(10)); }
    assert_eq!(page.root.width(), width);
    let rect = |widget: &gtk::Overlay| {
        let r = widget.compute_bounds(&outer).unwrap();
        [r.x().round() as i32, r.y().round() as i32, r.width().round() as i32, r.height().round() as i32]
    };
    let video = rect(&page.player.root);
    let chat = rect(&page.chat.root);
    let x = video[0].min(chat[0]);
    let y = video[1].min(chat[1]);
    let vw = (video[0]+video[2]).max(chat[0]+chat[2])-x;
    let vh = (video[1]+video[3]).max(chat[1]+chat[3])-y;
    let local = |r: [i32;4]| [r[0]-x,r[1]-y,r[2],r[3]];
    let v = local(video);
    let c = local(chat);
    assert!(video[0]+video[2] <= chat[0]);
    assert!((video[2]*9 - video[3]*16).abs() <= 16);
    view.set_size_request(vw, vh);
    surface.move_(&view, x.into(), y.into());
    until(&|| view.width()==vw && view.height()==vh);
    let loads=Rc::new(Cell::new(0));
    view.connect_load_changed({let loads=loads.clone();move |_,e| if e==webkit6::LoadEvent::Finished {loads.set(loads.get()+1)} });

    let js=|source:&str| {
        let result=Rc::new(RefCell::new(None));
        view.evaluate_javascript(source,None,None,gtk::gio::Cancellable::NONE,{let result=result.clone();move |r|{result.replace(Some(r.map(|v|v.to_str().to_string())));}});
        until(&||result.borrow().is_some());
        let out=result.borrow_mut().take().unwrap().unwrap();out
    };
    let read=|| {
        let s=js(r#"JSON.stringify((()=>{const p=document.querySelector('#injected-channel-player'),c=document.querySelector('#channel-chatroom'),n=document.querySelector('#outside-notice'),l=document.querySelector('#late'); const r=e=>{let z=e.getBoundingClientRect();return [z.x,z.y,z.width,z.height]};const nr=n?.getBoundingClientRect(),lb=l?.querySelector('button'),lr=lb?.getBoundingClientRect(),guard=window.__kickFitGuard;const video=p.querySelector('video');return {time:video.currentTime,frames:video.getVideoPlaybackQuality().totalVideoFrames,paused:video.paused,animationStates:document.querySelector('nav').getAnimations().map(a=>a.playState),cloneImmediate:window.__cloneImmediate??'',lateTarget:lb?document.elementFromPoint(lr.x+lr.width/2,lr.y+lr.height/2)===lb:false,video:r(p),chat:r(c),origin:performance.timeOrigin,header:getComputedStyle(document.querySelector('nav')).visibility,late:l?getComputedStyle(l).visibility:'absent',outsideTarget:n?document.elementFromPoint(nr.x+nr.width/2,nr.y+nr.height/2)===n.querySelector('button'):false,active:guard?.active??false,reason:guard?.reason??'',cleanupCount:guard?.cleanupCount??0,headerInline:document.querySelector('nav').style.getPropertyValue('visibility'),headerPriority:document.querySelector('nav').style.getPropertyPriority('visibility'),headerBackground:document.querySelector('nav').style.getPropertyValue('background-color'),style:!!document.querySelector('#pk-fit-private'),clicks:window.outsideClicks??0,trusted:window.outsideTrusted??false}})())"#);
        serde_json::from_str::<serde_json::Value>(&s).unwrap()
    };
    let channel=Channel::named(Platform::Kick,"beta").unwrap();
    let official=serde_json::json!({"origin":"https://kick.com","path":"/beta"}).to_string();
    let expected=serde_json::json!({"origin":"http://127.0.0.1:18771","path":"/beta"}).to_string();
    let make_fit=|dims:[i32;10]|{
        let production=kick_visible_script(&channel,dims).expect("valid Kick geometry");
        assert!(production.contains(&official),"production script must retain canonical origin");
        production.replace(&official,&expected)
    };
    let fit=make_fit([vw,vh,v[0],v[1],v[2],v[3],c[0],c[1],c[2],c[3]]);
    let cases=["outside","aria-header","generic-sidebar","attribute-header","text-sidebar","replace-header","replace-sidebar","focus-header","style-color","style-visibility","route-change","original-priority"];
    for (index,case) in cases.iter().enumerate() {
        view.load_uri("http://127.0.0.1:18771/beta");
        until(&||loads.get()==index as i32+1);
        eprintln!("STAGE loaded case={case} loads={}",loads.get());
        if *case=="original-priority" {assert_eq!(js("document.querySelector('nav').style.setProperty('visibility','visible','important'); 'ok'"),"ok");}
        let native=read();
        let applied=js(&fit);
        if *case=="original-priority" {
            assert_eq!(applied,"setup-invalidated","conflicting important visibility must fail closed");
            let refused=read();
            assert_eq!(refused["active"],false);assert_eq!(refused["style"],false);
            assert_eq!(refused["headerInline"],"visible");assert_eq!(refused["headerPriority"],"important");
            assert_eq!(refused["origin"],native["origin"]);assert_eq!(loads.get(),index as i32+1);
            eprintln!("GUARD_REFUSED width={width} case={case} {refused}");
            continue;
        }
        assert_eq!(applied,"applied");
        eprintln!("STAGE applied case={case}");
        let fitted=read();
        assert_eq!(js(&fit),"applied","same geometry update without remount");
        assert_eq!(loads.get(),index as i32+1,"geometry update must not reload");
        assert_eq!(fitted["active"],true,"{case}");
        assert_eq!(fitted["animationStates"],serde_json::json!(["finished"]),"{case} effect must not continue ticking");
        assert_eq!(fitted["video"],serde_json::json!(v),"{case}");
        assert_eq!(fitted["chat"],serde_json::json!(c),"{case}");
        let change=match *case {
            "outside"=>"window.outsideClicks=0;document.body.insertAdjacentHTML('beforeend','<div id=outside-notice><button onclick=\"window.outsideClicks++;window.outsideTrusted=event.isTrusted\">Aviso neutro</button></div>'); 'changed'",
            "aria-header"=>"document.querySelector('nav').insertAdjacentHTML('beforeend','<div id=late role=dialog><button>Aviso neutro</button></div>'); 'changed'",
            "generic-sidebar"=>"document.querySelector('#sidebar-wrapper').insertAdjacentHTML('beforeend','<div id=late><div><button>Aviso sem ARIA</button></div></div>'); 'changed'",
            "attribute-header"=>"document.querySelector('nav input').setAttribute('data-new-content','1'); 'changed'",
            "text-sidebar"=>"document.querySelector('#sidebar-wrapper button').firstChild.data='novo conteúdo'; 'changed'",
            "replace-header"=>"let n=document.querySelector('nav'),c=n.cloneNode(true);n.replaceWith(c);window.__cloneImmediate=getComputedStyle(c).visibility; 'changed'",
            "replace-sidebar"=>"let n=document.querySelector('#sidebar-wrapper'),c=n.cloneNode(true);n.replaceWith(c);window.__cloneImmediate=getComputedStyle(c).visibility; 'changed'",
            "style-color"=>"document.querySelector('nav').style.setProperty('background-color','rgb(18, 52, 86)'); 'changed'",
            "style-visibility"=>"document.querySelector('nav').style.setProperty('visibility','visible'); 'changed'",
            "original-priority"=>"document.querySelector('nav').setAttribute('data-page-update','1'); 'changed'",
            "route-change"=>"history.pushState({},'','/different');history.pushState({},'','/beta'); 'changed'",
            "focus-header"=>"document.querySelector('nav input').dispatchEvent(new FocusEvent('focusin',{bubbles:true})); 'changed'",
            _=>unreachable!(),
        };
        assert_eq!(js(change),"changed");
        let after=read();
        if *case=="outside" {
            assert_eq!(after["active"],true);
            assert_eq!(after["outsideTarget"],true);
            let initial=read();
            until(&||{let now=read();now["time"].as_f64().unwrap_or(0.0)>initial["time"].as_f64().unwrap_or(0.0)+0.4 && now["frames"].as_u64().unwrap_or(0)>initial["frames"].as_u64().unwrap_or(0)});
            let moving=read();
            assert_eq!(moving["paused"],false);
            eprintln!("NEUTRAL_VIDEO width={width} before={initial} after={moving}");
            let rect_now=|widget:&gtk::Overlay|{let r=widget.compute_bounds(&outer).unwrap();[r.x().round() as i32,r.y().round() as i32,r.width().round() as i32,r.height().round() as i32]};
            for requested in [width-96,width] {
                window.set_default_size(requested,760);
                until(&||page.root.width()==requested);
                let resize_deadline=std::time::Instant::now()+std::time::Duration::from_millis(500);
                while std::time::Instant::now()<resize_deadline {while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}std::thread::sleep(std::time::Duration::from_millis(5));}
                let rv=rect_now(&page.player.root);let rc=rect_now(&page.chat.root);
                let ox=rv[0].min(rc[0]);let oy=rv[1].min(rc[1]);
                let sw=(rv[0]+rv[2]).max(rc[0]+rc[2])-ox;let sh=(rv[1]+rv[3]).max(rc[1]+rc[3])-oy;
                view.set_size_request(sw,sh);surface.move_(&view,ox.into(),oy.into());
                until(&||view.width()==sw&&view.height()==sh);
                let dims=[sw,sh,rv[0]-ox,rv[1]-oy,rv[2],rv[3],rc[0]-ox,rc[1]-oy,rc[2],rc[3]];
                let update=make_fit(dims);
                assert_eq!(js(&update),"applied","live geometry update");
                let snapshot=read();
                assert_eq!(snapshot["video"],serde_json::json!([rv[0]-ox,rv[1]-oy,rv[2],rv[3]]));
                assert_eq!(snapshot["chat"],serde_json::json!([rc[0]-ox,rc[1]-oy,rc[2],rc[3]]));
                assert_eq!(snapshot["origin"],initial["origin"]);assert_eq!(loads.get(),index as i32+1);
                eprintln!("LIVE_RESIZE requested={requested} view={sw}x{sh} video={:?} chat={:?} same_document=true loads={}",snapshot["video"],snapshot["chat"],loads.get());
            }
            // Click only a neutral button in this disposable page, never a dialog.
            let point:serde_json::Value=serde_json::from_str(&js(r#"JSON.stringify((()=>{let r=document.querySelector('#outside-notice button').getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})())"#)).unwrap();
            let bounds=view.compute_bounds(&window).unwrap();
            let tree=std::process::Command::new(std::env::var("FIXTURE_SWAYMSG").unwrap()).args(["-t","get_tree"]).output().unwrap();
            assert!(tree.status.success());
            let tree:serde_json::Value=serde_json::from_slice(&tree.stdout).unwrap();
            fn find_pid(v:&serde_json::Value,pid:u32)->Option<&serde_json::Value>{
                if v["pid"].as_u64()==Some(pid.into()) && v["rect"]["width"].as_i64().unwrap_or(0)>0 {return Some(&v["rect"])}
                ["nodes","floating_nodes"].into_iter().flat_map(|k|v[k].as_array().into_iter().flatten()).find_map(|child|find_pid(child,pid))
            }
            let frame=find_pid(&tree,std::process::id()).expect("private GTK window in Sway tree");
            let px=frame["x"].as_i64().unwrap()+(f64::from(bounds.x())+point[0].as_f64().unwrap()).round() as i64;
            let py=frame["y"].as_i64().unwrap()+(f64::from(bounds.y())+point[1].as_f64().unwrap()).round() as i64;
            let bench=std::env::var("FIXTURE_CAPTURE_DIR").unwrap();
            let click=std::path::Path::new(&bench).parent().unwrap().join("click");
            eprintln!("POINTER_SEND x={px} y={py} frame={frame} bounds={bounds:?} dom={point} output={width}x{}",std::env::var("FIXTURE_LOGIN_HEIGHT").unwrap());
            let path=std::path::PathBuf::from(std::env::var_os("FIXTURE_CAPTURE_DIR").unwrap()).join("pointer-before.png");
            let _=std::process::Command::new("/usr/bin/grim").arg(path).status();
            let mut child=std::process::Command::new(click).args([px.to_string(),py.to_string(),width.to_string(),std::env::var("FIXTURE_LOGIN_HEIGHT").unwrap()]).spawn().unwrap();
            let context=gtk::glib::MainContext::default();
            let end=std::time::Instant::now()+std::time::Duration::from_secs(5);
            let status=loop {
                while context.pending(){context.iteration(false);}
                if let Some(status)=child.try_wait().unwrap(){break status;}
                assert!(std::time::Instant::now()<end,"private pointer timed out");
                std::thread::sleep(std::time::Duration::from_millis(5));
            };
            assert!(status.success());
            until(&||read()["clicks"]==1);
            let clicked=read();
            assert_eq!(clicked["trusted"],true);
            assert_eq!(clicked["active"],true);
            eprintln!("OUTSIDE_REAL_POINTER width={width} x={px} y={py} {clicked}");
            assert_eq!(js("window.__kickFitGuard.cleanup('manual'); 'cleaned'"),"cleaned");
        }
        let cleaned=read();
        assert_eq!(cleaned["active"],false,"{case} {cleaned}");
        assert_eq!(cleaned["cleanupCount"],1,"{case}");
        assert_eq!(cleaned["style"],false,"{case}");
        assert_eq!(cleaned["header"],"visible","{case}");
        if *case=="replace-header" || *case=="replace-sidebar" {assert_eq!(cleaned["cloneImmediate"],"visible","clone must be visible even before observer delivery");}
        if *case=="style-color" {assert_eq!(cleaned["headerBackground"],"rgb(18, 52, 86)","unrelated style must survive cleanup");}
        if *case=="style-visibility" {assert_eq!(cleaned["headerInline"],"visible","concurrent page visibility must survive cleanup");assert_eq!(cleaned["headerPriority"],"");}
        if *case=="original-priority" {assert_eq!(cleaned["headerInline"],"visible");assert_eq!(cleaned["headerPriority"],"important","original priority must be restored");}
        assert_eq!(cleaned["video"],native["video"],"{case}");
        assert_eq!(cleaned["chat"],native["chat"],"{case}");
        assert_eq!(cleaned["origin"],native["origin"],"{case}");
        assert_eq!(loads.get(),index as i32+1,"{case} no reload");
        if *case=="aria-header" || *case=="generic-sidebar" {assert_eq!(cleaned["late"],"visible","{case}");assert_eq!(cleaned["lateTarget"],true,"{case} restored notice must be hittable");}
        assert_eq!(js("document.querySelector('nav').setAttribute('data-after-cleanup','1');window.__kickFitGuard.cleanup('stale'); 'done'"),"done");
        if *case=="aria-header" || *case=="generic-sidebar" {
            let ctx=gtk::glib::MainContext::default();
            let end=std::time::Instant::now()+std::time::Duration::from_millis(250);
            while std::time::Instant::now()<end {while ctx.pending(){ctx.iteration(false);} std::thread::sleep(std::time::Duration::from_millis(5));}
            let p=std::path::PathBuf::from(std::env::var_os("FIXTURE_CAPTURE_DIR").unwrap()).join(format!("notice-restored-{case}.png"));
            assert!(std::process::Command::new("/usr/bin/grim").arg(p).status().unwrap().success());
        }
        let post=read();
        assert_eq!(post["cleanupCount"],1,"{case} observers stopped");
        assert_eq!(js(&fit),"revoked","{case} must not reapply");
        assert_eq!(js("let s=document.createElement('style');s.id='pk-fit-private';s.dataset.owner='new';document.head.append(s);window.__kickFitGuard.cleanup('stale-again');document.querySelector('#pk-fit-private')?.dataset.owner"),"new","{case} old cleanup must not remove replacement owner's style");
        eprintln!("GUARD_CASE width={width} case={case} native={native} fitted={fitted} changed={after} cleaned={cleaned} commits={}",loads.get());
    }
    let path=std::path::PathBuf::from(std::env::var_os("FIXTURE_CAPTURE_DIR").unwrap()).join("kick-guard-cleanup.png");
    assert!(std::process::Command::new("/usr/bin/grim").arg(path).status().unwrap().success());
    window.close();
}

#[test]
fn kick_visible_builder_rejects_unsafe_geometry_and_other_platforms() {
    let kick=Channel::named(Platform::Kick,"Mixed_Name").unwrap();
    let twitch=Channel::named(Platform::Twitch,"other").unwrap();
    let valid=[669,255,0,5,432,243,448,0,221,255];
    let script=kick_visible_script(&kick,valid).unwrap();
    assert!(script.contains("https://kick.com") && script.contains("/mixed_name"));
    assert!(!script.contains("bio1uc"));
    assert!(kick_visible_script(&twitch,valid).is_none());
    for invalid in [[0,255,0,5,432,243,448,0,221,255], [669,255,0,5,432,243,400,0,221,255], [669,255,0,5,432,243,448,0,222,255], [669,255,0,5,i32::MAX,243,448,0,221,255]] {
        assert!(kick_visible_script(&kick,invalid).is_none());
    }
}


#[test]
#[ignore = "private GTK/WebKit compositor only"]
fn kick_owner_selection_publication_and_stale_callback() {
    gtk::init().unwrap();
    let css = gtk::CssProvider::new();
    css.load_from_data(&format!("{STYLE}\n{}", crate::chrome_pages::TOAST_STYLE));
    gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_,_,_| {}), None);
    let session = webkit6::NetworkSession::new_ephemeral();
    page.fixture_account_session(1, session.clone());
    page.fixture_account_session(2, webkit6::NetworkSession::new_ephemeral());
    let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
    window.present();
    let until = |ready: &dyn Fn() -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let ctx = gtk::glib::MainContext::default();
        while !ready() && std::time::Instant::now() < deadline {
            while ctx.pending() { ctx.iteration(false); }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(ready(), "owner fixture timed out");
    };
    until(&|| page.root.is_mapped() && page.player.root.width()>200 && page.chat.root.width()>100);
    page.fixture_select_kick();
    eprintln!("PILOT_DEBUG mapped={} rect={:?} selected={:?} loaded={:?} owner={} stage={}x{}",page.root.is_mapped(),page.channel_pilot_rects(),page.fixture_current_channel(),page.loaded_channel.borrow(),page.channel_pilot.borrow().is_some(),page.channel_pilot_surface.width(),page.channel_pilot_surface.height());
    until(&|| page.channel_pilot.borrow().as_ref().is_some_and(|p| p.accepted.is_some()));
    let (first, first_session) = { let p=page.channel_pilot.borrow(); let p=p.as_ref().unwrap(); (p.view.clone(), p.session.clone()) };
    assert_eq!(first_session,session);
    assert_eq!(first.opacity(),1.0);
    let (player,chat)=page.fixture_default_views().unwrap();
    assert!(!player.is_visible() && !chat.is_visible());
    eprintln!("PILOT_POSITIVE selected=beta session=same owner=mounted fallback=hidden test_only=1");
    page.video_toggle.emit_clicked();
    assert!(page.video_cover.is_visible());
    assert!(page.published_channel());
    assert_eq!(page.video_cover.parent().as_ref(), Some(page.channel_pilot_surface.upcast_ref()));
    assert!(first.parent().is_some());
    assert!(!player.is_visible() && !chat.is_visible());
    page.tick_channel_pilot();
    assert!(page.published_channel());
    eprintln!("PILOT_HIDE old=preserved fallback=hidden");
    first.evaluate_javascript(
        "document.querySelector('nav').insertAdjacentHTML('beforeend','<p>Neutral notice</p>'); 'ok'",
        None, None, gtk::gio::Cancellable::NONE, |_| {},
    );
    until(&|| first.parent().is_none() && player.is_visible() && chat.is_visible());
    assert_eq!(page.video_cover.parent().as_ref(), Some(page.player.root.upcast_ref()));
    page.set_video_hidden(false);
    let context = gtk::glib::MainContext::default();
    let after_frames = std::time::Instant::now() + std::time::Duration::from_millis(140);
    while std::time::Instant::now() < after_frames {
        while context.pending() { context.iteration(false); }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(page.channel_pilot.borrow().is_none(), "revocation must not immediately reopen the page");
    eprintln!("PILOT_REVOKED old=detached fallback=restored after=notice");
    page.set_video_hidden(true);
    until(&|| page.channel_pilot_stable.get().is_none());
    page.set_video_hidden(false);
    page.channel_pilot_hold.set(true);
    page.show_selection(false);
    until(&|| page.channel_pilot_delivery.borrow().is_some());
    let old = page.channel_pilot_delivery.borrow_mut().take().unwrap();
    let old_view = page.channel_pilot.borrow().as_ref().unwrap().view.clone();
    let routed=Rc::new(Cell::new(false));
    old_view.evaluate_javascript("history.pushState({}, '', '/other'); 'ok'",None,None,gtk::gio::Cancellable::NONE,{let routed=routed.clone();move |r| {assert!(r.is_ok());routed.set(true);}});
    until(&|| routed.get() && old_view.uri().as_deref()==Some("http://127.0.0.1:18771/other"));
    old();
    assert!(page.channel_pilot.borrow().as_ref().unwrap().accepted.is_none(),"same-document URI change must reject the held result");
    eprintln!("PILOT_STALE_URI same_document=1 new_path=/other result=rejected");
    page.cancel_channel_pilot();
    page.show_selection(false);
    until(&|| page.channel_pilot_delivery.borrow().is_some());
    let old = page.channel_pilot_delivery.borrow_mut().take().unwrap();
    let old_view = page.channel_pilot.borrow().as_ref().unwrap().view.clone();
    if std::env::var_os("FIXTURE_KICK_ROUTE_ROUNDTRIP").is_some() {
        let routed=Rc::new(Cell::new(false));
        old_view.evaluate_javascript("history.pushState({}, '', '/other'); history.pushState({}, '', '/beta'); 'ok'",None,None,gtk::gio::Cancellable::NONE,{let routed=routed.clone();move |r| {assert!(r.is_ok());routed.set(true);}});
        until(&|| routed.get() && old_view.uri().as_deref()==Some("http://127.0.0.1:18771/beta"));
        old();
        assert!(page.channel_pilot.borrow().as_ref().unwrap().accepted.is_none(),"same-document route A-B-A must reject the held result");
        page.cancel_channel_pilot(); window.close(); return;
    }
    assert!(page.select_account(2));
    assert!(old_view.parent().is_none());
    assert!(page.select_account(1));
    page.fixture_select_kick();
    until(&|| page.channel_pilot.borrow().is_some());
    assert_ne!(old_view,page.channel_pilot.borrow().as_ref().unwrap().view);
    old();
    assert!(page.channel_pilot.borrow().as_ref().unwrap().accepted.is_none(),"old callback must not authorize new owner");
    assert_eq!(page.channel_pilot.borrow().as_ref().unwrap().view.opacity(),0.0);
    eprintln!("PILOT_STALE account=A-B-A old=detached new=unpublished result=rejected");
    page.cancel_channel_pilot();
    window.close();
}

#[test]
#[ignore = "requires isolated GTK compositor"]
fn published_channel_leaves_directory_clickable() {
    gtk::init().unwrap();
    let css = gtk::CssProvider::new();
    css.load_from_data(STYLE);
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
    page.set_catalog(&["https://www.twitch.tv/alpha".into()], &["https://kick.com/beta".into()], true);
    page.expanded[Platform::Kick.index()].set(true);
    page.refresh();
    let row = page.fixture_existing_stream_button("kick", "beta");
    let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
    window.present();
    let settle = || {
        let context = gtk::glib::MainContext::default();
        for _ in 0..15 {
            while context.pending() { context.iteration(false); }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    settle();
    let (rects, x, y) = page.channel_pilot_rects().unwrap();
    let view = gtk::DrawingArea::new();
    view.set_size_request(rects[0], rects[1]);
    page.channel_pilot_surface.put(&view, x.into(), y.into());
    page.channel_pilot_surface.set_can_target(true);
    settle();
    let pick = |widget: &gtk::Widget| {
        let bounds = widget.compute_bounds(&page.root).unwrap();
        page.root.pick(
            f64::from(bounds.x() + bounds.width() / 2.0),
            f64::from(bounds.y() + bounds.height() / 2.0),
            gtk::PickFlags::DEFAULT,
        ).unwrap()
    };
    for panel in [&page.player.root, &page.chat.root] {
        let picked = pick(panel.upcast_ref());
        assert!(picked == view.clone().upcast::<gtk::Widget>() || picked.is_ancestor(&view));
    }
    let picked = pick(row.upcast_ref());
    assert!(picked == row.clone().upcast::<gtk::Widget>() || picked.is_ancestor(&row),
        "published media must leave the channel row clickable, picked {}", picked.type_().name());
    window.close();
}

#[test]
#[ignore = "private GTK/WebKit compositor only"]
fn native_twitch_keeps_video_when_only_chat_is_missing() {
    let late = std::env::var_os("FIXTURE_TWITCH_LATE_CHAT").is_some();
    gtk::init().unwrap();
    let css = gtk::CssProvider::new();
    css.load_from_data(STYLE);
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
    let session = webkit6::NetworkSession::new_ephemeral();
    page.fixture_account_session(1, session.clone());
    let window = gtk::Window::builder().default_width(1250).default_height(820).child(&page.root).build();
    window.present();
    let context = gtk::glib::MainContext::default();
    let until = |reason: &str, timeout: u64, ready: &dyn Fn() -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout);
        while !ready() && std::time::Instant::now() < deadline {
            while context.pending() { context.iteration(false); }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(ready(), "{reason}");
    };
    until("Lives mapped", 8, &|| page.root.is_mapped() && page.player.root.width() > 200);
    let slug = if late { "alpha" } else { "nochat" };
    page.set_catalog(&[format!("https://www.twitch.tv/{slug}")], &[], true);
    page.fixture_existing_stream_button("twitch", slug).emit_clicked();
    let uri = format!("http://127.0.0.1:18771/{slug}");
    until("selection under test", 8, &|| page.channel_pilot.borrow().as_ref().is_some_and(|pilot| !pilot.view.is_loading()
        && pilot.view.uri().as_deref() == Some(uri.as_str())));
    let official = page.channel_pilot.borrow().as_ref().unwrap().view.clone();
    let (embed, popout) = page.fixture_default_views().unwrap();
    let read = |source: &str| {
        let value = Rc::new(RefCell::new(None));
        official.evaluate_javascript(source, None, None, gtk::gio::Cancellable::NONE, {
            let value = value.clone();
            move |result| { value.replace(Some(result.map(|v| v.to_str().to_string()))); }
        });
        until("official sample", 4, &|| value.borrow().is_some());
        let result = value.borrow_mut().take().unwrap().unwrap();
        result
    };
    let document = read("String(performance.timeOrigin)");
    let current_time = || read("String(document.querySelector('video').currentTime)").parse::<f64>().unwrap();
    until("official video moving before fallback", 6, &|| current_time() > 0.2);
    let first = current_time();
    if late {
        until("shared chat published", 12, &|| page.published_channel());
        assert!(page.owns_visible_chat(1, &official));
        assert!(!popout.is_mapped());
        read("document.querySelector('.chat-room textarea').remove(); 'ok'");
    }
    eprintln!("TWITCH_CHAT_FALLBACK native_video_progress=true native_chat_input=false late={late}");
    until("chat fallback must keep official video published", 30, &|| {
        page.published_channel() && page.owns_visible_chat(1, &popout) && popout.is_mapped()
    });
    assert_eq!(page.fixture_media_load_count().0, 0, "embed must not start for a chat-only failure");
    assert_eq!(page.channel_pilot.borrow().as_ref().unwrap().view, official);
    assert_eq!(read("String(performance.timeOrigin)"), document);
    assert_ne!(current_time(), first);
    assert_eq!(official.network_session(), Some(session.clone()));
    assert_eq!(popout.network_session(), Some(session));
    assert!(popout.is_mapped() && !embed.is_mapped());
    assert!(page.owns_visible_chat(1, &popout) && !page.owns_visible_chat(1, &official));
    let width = page.root.width() as f64;
    let center = |widget: &gtk::Overlay| {
        let rect = widget.compute_bounds(&page.root).unwrap();
        assert!(rect.x() as f64 + rect.width() as f64 <= width);
        (f64::from(rect.x() + rect.width() / 2.0), f64::from(rect.y() + rect.height() / 2.0))
    };
    for (reason, panel, view) in [("official video input", &page.player.root, &official), ("popout chat input", &page.chat.root, &popout)] {
        let (x, y) = center(panel);
        let until_hit = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let hit = || page.root.pick(x, y, gtk::PickFlags::DEFAULT)
            .is_some_and(|target| target == *view.upcast_ref::<gtk::Widget>() || target.is_ancestor(view));
        while !hit() && std::time::Instant::now() < until_hit {
            while context.pending() { context.iteration(false); }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(hit(), "{reason} point=({x},{y}) target={:?} view={view:?} view_bounds={:?} visible={} sensitive={} targetable={}",
            page.root.pick(x, y, gtk::PickFlags::DEFAULT), view.compute_bounds(&page.root), view.is_visible(), view.is_sensitive(), view.can_target());
    }
    let channel = Channel::named(Platform::Twitch, slug).unwrap();
    let popout_uri = format!("https://www.twitch.tv/popout/{slug}/chat");
    let revision = page.chat_balance_revision.get();
    popout.load_html("<p>Chat de teste</p>", Some(&popout_uri));
    until("popout scope", 6, &|| popout.uri().as_deref() == Some(popout_uri.as_str()) && !popout.is_loading());
    page.apply_chat_balance(1, &channel, &popout, page.chat_balance_revision.get(), &popout_uri, Some(300));
    page.apply_chat_balance(1, &channel, &official, revision, &uri, Some(999));
    assert_eq!(page.fixture_balance(), Some(300));
    eprintln!("TWITCH_CHAT_FALLBACK document=preserved embed=0 chat=current hit=video+chat balance=300");
    read("history.pushState({}, '', '/other'); 'ok'");
    until("real route change restores embed once", 8, &|| official.parent().is_none() && page.fixture_media_load_count().0 == 1);
    assert!(embed.is_mapped() && popout.is_mapped());
    assert_eq!(popout.parent().as_ref(), Some(page.chat.root.upcast_ref()));
    window.close();
}

#[test]
#[ignore = "private GTK/WebKit compositor only"]
fn native_kick_resumes_after_confirmed_login_without_popout_balance() {
    gtk::init().unwrap();
    let css = gtk::CssProvider::new();
    css.load_from_data(STYLE);
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
    let session = webkit6::NetworkSession::new_ephemeral();
    page.fixture_account_session(1, session.clone());
    let window = gtk::Window::builder().default_width(1250).default_height(820).child(&page.root).build();
    window.present();
    let context = gtk::glib::MainContext::default();
    let until = |reason: &str, seconds: u64, condition: &dyn Fn() -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
        while !condition() && std::time::Instant::now() < deadline {
            while context.pending() { context.iteration(false); }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(condition(), "{reason}");
    };
    let platform = Platform::Kick;
    let index = platform.index();
    until("Lives mapped", 8, &|| page.root.is_mapped() && page.player.root.width() > 200);
    assert!(std::env::var_os("POKEHUB_DEV_KICK_PAGE").is_none());
    page.fixture_select_kick();
    until("native Kick before login", 8, &|| page.published_channel());
    assert_eq!(page.fixture_balance(), None);
    let before = page.channel_pilot.borrow().as_ref().unwrap().view.clone();
    let (embed, popout) = page.fixture_default_views().unwrap();

    page.open_login(platform);
    let cancelled = page.login_window.borrow().as_ref().unwrap().clone();
    let cancelled_view = cancelled.child().unwrap().downcast::<webkit6::WebView>().unwrap();
    let cancelled_generation = page.login_generation.get();
    page.close_login();
    assert!(!page.confirm_login_identity(1, platform, &cancelled, &cancelled_view, cancelled_generation, "fixture_kick"));
    assert!(page.confirmed_kick_sessions.borrow()[0].is_none());
    assert!(page.balance_login_suspended.get()[index]);
    assert!(!page.published_channel() && before.parent().is_none());

    page.open_login(platform);
    let login = page.login_window.borrow().as_ref().unwrap().clone();
    let profile = login.child().unwrap().downcast::<webkit6::WebView>().unwrap();
    profile.load_html("<header><button data-testid='dropdown-trigger' aria-controls='account-menu' aria-expanded='true'>Conta</button></header><div id='account-menu' role='menu'><a href='/fixture_kick'>View your channel</a><button>Log out</button></div>",
        Some("https://kick.com/"));
    until("Kick identity confirmed by the visible login menu", 8, &|| page.login_window.borrow().is_none());
    assert_eq!(page.confirmed_kick_sessions.borrow()[0].as_ref(), Some(&(session.clone(), "fixture_kick".to_owned())));
    assert!(page.balance_login_suspended.get()[index], "popout without usable scope cannot resume the balance");
    eprintln!("KICK_LOGIN_RESUME cancellation=unconfirmed profile=confirmed popout=unusable");
    until("confirmed Kick selection must resume its official page", 8, &|| page.published_channel());
    let resumed = page.channel_pilot.borrow().as_ref().unwrap().view.clone();
    assert_ne!(resumed, before);
    assert_eq!(resumed.network_session(), Some(session));
    assert!(!embed.is_visible() && !popout.is_visible());
    until("visible confirmed Kick balance", 6, &|| page.fixture_balance() == Some(650));
    assert!(!page.balance_login_suspended.get()[index]);
    assert_eq!(page.fixture_media_load_count().0, 1, "return to official should not start the embed a second time");
    assert!(page.login_window.borrow().is_none());
    eprintln!("KICK_LOGIN_RESUME official=true balance=650 no_extra_embed=true");
    window.close();
}
