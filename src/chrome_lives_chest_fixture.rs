use std::time::Duration;

#[test]
#[ignore = "isolated GTK/WebKit, synthetic chat only"]
fn twitch_free_bonus_follows_the_per_channel_cooldown() {
    use webkit6::prelude::*;
    gtk::init().unwrap();
    let _drain = DrainWebKit;
    let dir = std::env::temp_dir().join(format!("pokehub-chest-{}", std::process::id()));
    crate::private_dir(&dir).unwrap();
    let lock = std::fs::File::create(dir.join("conta-1.lock")).unwrap();
    lock.try_lock().unwrap();
    let mut status = crate::chrome_restock::Status::default();
    status.connected = true;
    status.character = Some("Treinador A".into());
    status.session = Some(format!("{}:1", std::process::id()));
    status.document_href = Some("https://pokeafk.io/".into());
    status.document_token = Some("fixture-token".into());
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), Some(&dir));
    page.enable_media(&dir);
    page.fixture_account_session(1, webkit6::NetworkSession::new_ephemeral());
    page.set_auto_scope(1, Some(("Treinador A", status.session.as_deref().unwrap())));
    fixture_verified_twitch(&page, 1, "fixture_viewer");
    page.points_viewer("fixture_viewer");
    let profile = page.shown_twitch_profile().unwrap();
    let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
    window.present();
    fixture_wait("Lives mapped", &|| page.root.is_mapped());
    let channel = Channel::link("https://www.twitch.tv/alpha").unwrap();
    let initial = [channel.url(), "https://www.twitch.tv/beta".to_owned()];
    fixture_twitch_feed(&page, 1, &initial);
    page.set_catalog(&initial, &[], true);
    let (_player, chat) = fixture_attach_media(&page, &channel);
    let url = "https://www.twitch.tv/popout/alpha/chat?darkpopout";
    chat.load_html(
        r#"<title>ready</title>
        <div class="community-points-summary"><span hidden data-test-selector="copo-balance-string">1.2K</span>
        <script>
          const panel = document.querySelector('.community-points-summary');
          const old = {balance: 777, channelLogin:'alpha', isChannelPointsEnabled:true, channelID:'8'};
          const current = {...old, balance:1257, subscriptionBenefit:{tier:'2000'}, bitsBalanceData:{balance:99}};
          const root = {stateNode:{}};
          const a = {return:root, memoizedProps:old};
          const b = {return:root, memoizedProps:current, alternate:a};
          a.alternate=b;
          const first={stateNode:panel,return:a}, second={stateNode:panel,return:b,alternate:first};
          first.alternate=second; a.child=first; b.child=second;
          root.stateNode.current=root; root.child=b;
          panel.__reactFiber$test=first;
        </script>
        <button type="button" aria-label="Claim Bonus" onclick="
          document.title = document.title === 'ready' ? 'clicked' : 'duplicate';
          setTimeout(() => {
            this.hidden = true;
            current.balance=1307;
          }, 1200)"><span class="claimable-bonus__icon">Free</span></button>
        <div role="status"></div></div>"#,
        Some(url),
    );
    fixture_wait("official popout mounted", &|| {
        chat.is_mapped()
            && !chat.is_loading()
            && chat.title().as_deref() == Some("ready")
            && chat.uri().as_deref() == Some(url)
    });
    fixture_wait("exact balance with the compact number hidden", &|| page.fixture_balance()==Some(1257));
    assert_eq!(page.balance_rows.borrow()[0].0.text(), "1.257");
    let change = |script: &str| {
        chat.evaluate_javascript(script, None, None, gtk::gio::Cancellable::NONE, |r| { r.unwrap(); });
    };
    let read = || gtk::glib::MainContext::default().block_on(points::read(&chat, url));
    assert_eq!(read(), Some(points::Reading::Amount(1257, 2)));
    change("current.isChannelPointsEnabled=false");
    assert_eq!(read(), Some(points::Reading::Disabled));
    change("current.isChannelPointsEnabled=true;delete current.subscriptionBenefit");
    assert_eq!(read(), Some(points::Reading::Amount(1257, 0)));
    eprintln!("TWITCH_MEMBERSHIP tier=2 disabled=confirmed unstated=unknown");
    change("current.channelLogin='beta'");
    assert!(read().is_none());
    fixture_wait("a different channel never populates this row", &|| page.fixture_balance().is_none());
    change("current.channelLogin='alpha';current.balance=1261;panel.style.visibility='hidden'");
    fixture_wait("numeric value updates while panel is hidden", &|| page.fixture_balance()==Some(1261));
    change("current.balance=1257;panel.style.visibility='';document.querySelector('span').hidden=false");
    fixture_wait("abbreviated text cannot override the integer", &|| page.fixture_balance()==Some(1257));
    eprintln!("POINTS exact=1257 bits=99 stale=777 wrong_channel_rejected=true hidden_refresh=1261");
    assert_eq!(chat.title().as_deref(), Some("ready"), "Auto off");
    let restriction = dir.join("twitch-bonus/validation-only");
    crate::private_dir(restriction.parent().unwrap()).unwrap();
    std::fs::write(&restriction, "hold").unwrap();
    page.auto.set_active(true);
    assert!(page.auto.is_active() && page.twitch_auto_enabled(1));
    assert!(!crate::chrome_restock::live_playback_preference(&dir, 1, "Treinador A"));
    assert!(auto_twitch_scope(1, &status).is_some());
    fixture_quiet(710);
    assert_eq!(chat.title().as_deref(), Some("ready"));
    fixture_wait("chat observer and free offer ready", &||page.program.borrow()[0].channels.get("alpha").is_some_and(|c|c.chest));
    change(r#"document.body.insertAdjacentHTML("beforeend",'<div class="chat-line__message"><span class="chat-author__display-name">viewer</span><span class="text-fragment">!sorteio @fixture_viewer</span></div>')"#);
    fixture_wait("new mention and giveaway in the account feed", &||page.program.borrow()[0].notices.len()==2);
    assert!(page.program.borrow()[1].notices.is_empty());
    change(r#"document.body.insertAdjacentHTML("beforeend",'<div class="chat-line__message"><span class="chat-author__display-name">fixture_viewer</span><span class="text-fragment">@fixture_viewer</span></div>')"#);
    fixture_quiet(620);
    assert_eq!(page.program.borrow()[0].notices.len(),2);
    eprintln!("TWITCH_ACTIVITY mention=1 giveaway=1 other_account=0 own_mention=0");
    change("current.balance=0;document.querySelector('button').disabled=true");
    fixture_wait("a zero placeholder is not a viewer balance", &|| page.fixture_balance().is_none());
    std::fs::write(&restriction, "1 alpha visible").unwrap();
    fixture_quiet(1150);
    assert_eq!(chat.title().as_deref(), Some("ready"));
    assert!(!dir.join("twitch-bonus/1-alpha.pending").exists());
    assert!(page.set_twitch_option(&profile,|p|p.auto_chest=false));
    change("document.querySelector('button').disabled=false;current.balance=1257");
    fixture_wait("free offer, muted automatic collection", &||page.fixture_balance()==Some(1257));
    fixture_quiet(1300);
    assert_eq!(chat.title().as_deref(), Some("ready"),"disabled must not click");
    assert!(page.program.borrow()[0].channels["alpha"].chest);
    assert!(!dir.join("twitch-bonus/1-alpha.pending").exists());
    std::fs::write(&restriction, "2 free-only").unwrap();
    assert!(page.set_twitch_option(&profile,|p|p.auto_chest=true));
    fixture_quiet(1100);
    assert_eq!(chat.title().as_deref(), Some("ready"), "another account is not authorized");
    std::fs::write(&restriction, "1 free-only\n").unwrap();
    fixture_wait("Auto clicks the free chest without a user gesture", &|| {
        chat.title().as_deref() == Some("clicked")
    });
    assert!(page.bonus.clicks.borrow().is_empty());
    fixture_wait("same-channel click", &|| !page.bonus.clicks.borrow().is_empty());
    assert_eq!(*page.bonus.clicks.borrow(), [(1, "alpha".to_owned())]);
    assert_eq!(page.program.borrow()[0].today("alpha").unwrap().chests,1);
    assert!(!page.program.borrow()[0].channels["alpha"].chest);
    fixture_wait("list follows the new exact balance", &|| page.fixture_balance()==Some(1307));
    assert_eq!(page.balance_rows.borrow()[0].0.text(), "1.307");
    eprintln!("CHEST_AUTO enabled=true user_gesture=false clicks=1 before=1257 receipt=none after=1307");
    assert_eq!(chat.title().as_deref(), Some("clicked"), "one click for the offer");
    if let Some(dir) = std::env::var_os("FIXTURE_CAPTURE_DIR") {
        fixture_quiet(160);
        let snapshot = gtk::Snapshot::new();
        window.snapshot_child(&page.root, &snapshot);
        window
            .renderer()
            .unwrap()
            .render_texture(&snapshot.to_node().unwrap(), None)
            .save_to_png(std::path::PathBuf::from(dir).join("chest.png"))
            .unwrap();
    }
    let trigger = |name: &str| {
        let markup = format!(
            r#"<title>new</title><div class="community-points-summary">
          <span data-test-selector="copo-balance-string">810</span>
          <button aria-label="Resgatar bônus" onclick="document.title='unexpected'">{name}</button>
        </div>"#
        );
        chat.load_html(&markup, Some(url));
        fixture_wait("new chat with same offer", &|| {
            chat.title().as_deref() == Some("new") && !chat.is_loading()
        });
        fixture_quiet(780);
        assert_eq!(chat.title().as_deref(), Some("new"));
    };
    std::fs::remove_file(&restriction).unwrap();
    trigger("bônus");
    eprintln!("CHEST_AUTO reload_duplicate=false");
    let channel = Channel::link("https://www.twitch.tv/beta").unwrap();
    page.selected.replace(Some(channel.clone()));
    page.loaded_channel.replace(Some(channel));
    let beta = "https://www.twitch.tv/popout/beta/chat?darkpopout";
    chat.load_html(r#"<title>beta</title><div data-test-selector="community-points-summary">
      <span data-test-selector="copo-balance-string">710</span><button aria-label="Resgatar bônus" data-cost="10"
      onclick="document.title='unsafe'">Bônus</button></div>"#, Some(beta));
    fixture_wait("paid offer", &|| chat.title().as_deref() == Some("beta") && !chat.is_loading());
    fixture_quiet(840);
    assert_eq!(chat.title().as_deref(), Some("beta"));
    assert!(!dir.join("twitch-bonus/1-beta.pending").exists());
    eprintln!("CHEST_AUTO paid_clicks=0");
    chat.load_html(r#"<title>retry</title><div data-test-selector="community-points-summary">
      <span data-test-selector="copo-balance-string">710</span><button aria-label="Resgatar bônus" type="button"
      onclick="this.hidden=true;document.title='uncertain';setTimeout(()=>document.querySelector('span').textContent='747',3350)">Bônus</button>
      <div role="status">You claimed 50 bonus points!</div></div>"#, Some(beta));
    fixture_wait("automatic localized button", &|| chat.title().as_deref() == Some("uncertain"));
    fixture_wait("finish click without a receipt", &|| !page.bonus.busy.get());
    assert!(dir.join("twitch-bonus/1-beta.pending").exists());
    assert_eq!(page.bonus.clicks.borrow().len(), 2);
    assert_eq!(page.program.borrow()[0].today("beta").unwrap().chests, 1);
    fixture_wait("balance changes independently", &|| page.fixture_balance()==Some(747));
    let rows = crate::chrome_activity::recent(&dir).unwrap();
    assert_eq!(rows.iter().filter(|r| r.event == "lives.bau.clique").count(), 2);
    assert!(!rows.iter().any(|r| r.event == "lives.bau.confirmado"));
    eprintln!("CHEST_AUTO before=710 after=747 delayed_balance=+37 receipt=false counted_clicks=2");
    let session = chat.network_session().unwrap();
    let stage = gtk::Overlay::new();
    let parked = Media::with_session(&session);
    let background = gtk::Window::builder().default_width(400).default_height(475).child(&stage).build();
    stage.add_overlay(&parked.player);
    stage.add_overlay(&parked.chat);
    page.set_auto_video_parking(stage);
    let gamma = Channel::link("https://www.twitch.tv/gamma").unwrap();
    fixture_twitch_feed(&page, 1, &[gamma.url()]);
    let owner = page.twitch_owner(1).expect("the visible chat has a verified Twitch owner");
    page.recheck_twitch_profile();
    fixture_wait("renew the same profile before parking", &|| !page.fixture_foreground_recheck_running()
        && page.twitch_owner(1).as_ref() == Some(&owner));
    page.register_direct_auto(1, &gamma.url(), &parked.player, Some(&parked.chat));
    std::fs::write(&restriction, "1 gamma background").unwrap();
    background.present();
    parked.chat.load_html(
        r#"<title>parked</title><div class="community-points-summary">
      <span data-test-selector="copo-balance-string">710</span><button aria-label="Claim Bonus"
      onclick="document.title='background';this.hidden=true;document.querySelector('span').textContent='760';
      document.querySelector('[role=status]').textContent='You claimed 50 bonus points!'">
      <span class="claimable-bonus__icon">Collect</span></button><div role="status"></div></div>"#,
        Some("https://www.twitch.tv/popout/gamma/chat?darkpopout"),
    );
    fixture_wait("Auto chat parked", &|| {
        parked.chat.title().as_deref() == Some("parked") && !parked.chat.is_loading()
    });
    fixture_quiet(850);
    assert_eq!(parked.chat.title().as_deref(), Some("parked"));
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &crate::chrome_restock::Status::default()).unwrap();
    page.set_auto_scope(1, None);
    page.twitch_partners(1, None);
    assert!(!crate::chrome_restock::load_lives_status(&dir, 1).connected);
    assert!(page.twitch_auto_enabled(1));
    assert!(!crate::chrome_restock::live_playback_preference(&dir, 1, "Treinador A"));
    assert_eq!(page.twitch_owner(1).as_ref(), Some(&owner));
    assert!(page.current_auto_balance_scope(1).is_none() && page.store_target(1, "gamma").is_none());
    page.root.set_visible(false);
    std::fs::write(&restriction, "1 free-only").unwrap();
    fixture_wait("Auto while Lives is unmapped", &|| parked.chat.title().as_deref() == Some("background"));
    assert!(!page.root.is_mapped());
    assert_eq!(page.twitch_owner(1).as_ref(), Some(&owner));
    assert!(page.bonus.busy.get(), "the callback must still be pending when the profile expires");
    page.fixture_auto_expire(1);
    assert!(page.twitch_owner(1).is_none() && page.current_auto_balance_scope(1).is_none());
    fixture_wait("stale result after losing proof", &|| !page.bonus.busy.get());
    assert_eq!(page.bonus.clicks.borrow().len(), 2);
    eprintln!("CHEST_AUTO background_clicks=1 wrong_page_clicks=0 expired_reply_rejected=true slot_auto=true legacy=false game_connected=false");
    // No video or mounted chat for the fourth partner. The reader used by
    // the account refresh must be sufficient, even while Lives is hidden.
    let scope = crate::chrome_lives_auto::Scope {
        account: 1, character: status.character.clone().unwrap(), session: status.session.clone().unwrap(),
        document_href: status.document_href.clone().unwrap(), document_token: status.document_token.clone().unwrap(),
    };
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    page.set_auto_scope(1, Some((&scope.character, &scope.session)));
    fixture_verified_twitch(&page, 1, "fixture_viewer");
    assert_ne!(page.twitch_owner(1).unwrap().generation, owner.generation);
    assert!(page.current_auto_balance_scope(1).is_none(), "manual identity cannot refresh game authority");
    let closed = Channel::link("https://www.twitch.tv/delta").unwrap();
    let list = [closed.url(), "https://www.twitch.tv/beta".to_owned()];
    fixture_twitch_feed(&page, 1, &list);
    page.set_catalog(&list, &[], true);
    page.twitch_partners(1, Some((scope.clone(), &list)));
    assert!(page.open_points_chat(1, &closed).is_none());
    let reader = points::Reader::new(&chat.network_session().unwrap());
    let uri = closed.direct_routes().chat;
    reader.local(&uri, r#"<title>closed</title><div class="community-points-summary">
        <span data-test-selector="copo-balance-string">460</span>
        <button aria-label="Claim Bonus" onclick="
            document.title=document.title==='closed'?'collected':'duplicate';this.hidden=true;
            document.querySelector('span').textContent='510';
            document.querySelector('[role=status]').textContent='You claimed 50 bonus points!'">
            <span class="claimable-bonus__icon">Collect</span></button><div role="status"></div></div>"#);
    fixture_wait("closed reader loaded", &|| reader.view.title().as_deref()==Some("closed") && !reader.view.is_loading());
    let sweep = |scope: &crate::chrome_lives_auto::Scope| {
        gtk::glib::MainContext::default().block_on(page.check_list_bonus(&reader.view, &page.twitch_owner(1).unwrap(), Some(scope), &closed));
    };
    let mut stale = scope.clone();
    stale.document_token.push('x');
    sweep(&stale);
    assert_eq!(reader.view.title().as_deref(), Some("closed"));
    assert!(!dir.join("twitch-bonus/1-delta.pending").exists());
    assert_eq!(gtk::glib::MainContext::default().block_on(points::read(&reader.view, &uri)), Some(points::Reading::Amount(460, 0)));
    sweep(&scope);
    assert_eq!(reader.view.title().as_deref(), Some("collected"));
    assert_eq!(page.bonus.clicks.borrow().last(), Some(&(1,"delta".to_owned())));
    assert_eq!(page.bonus.clicks.borrow().len(), 3);
    let path = dir.join("twitch-bonus/1-delta.pending");
    assert!(path.exists());
    assert_eq!(chat.title().as_deref(), Some("uncertain"));
    assert!(page.open_points_chat(1, &closed).is_none());
    assert_eq!(gtk::glib::MainContext::default().block_on(points::read(&reader.view, &uri)), Some(points::Reading::Amount(510, 0)));
    let reoffer = reader.view.evaluate_javascript_future("document.querySelector('button').hidden=false;document.title='closed'", None, None);
    gtk::glib::MainContext::default().block_on(reoffer).unwrap();
    fixture_wait("list reoffer reached WebKit", &|| reader.view.title().as_deref() == Some("closed"));
    sweep(&scope);
    assert_eq!(page.bonus.clicks.borrow().len(), 3, "cooldown must prevent a second click");
    assert_eq!(reader.view.title().as_deref(), Some("closed"));
    std::fs::File::options().write(true).open(&path).unwrap()
        .set_modified(std::time::SystemTime::now()-std::time::Duration::from_secs(91)).unwrap();
    let current = page.twitch_owner(1).unwrap();
    page.set_auto_scope(1, None);
    page.twitch_partners(1, None);
    assert!(page.store_target(1, "delta").is_none());
    let scan = |viewer: &crate::chrome_lives_auto::TwitchOwner| {
        gtk::glib::MainContext::default().block_on(page.check_list_bonus(&reader.view, viewer, None, &closed));
    };
    scan(&owner);
    assert_eq!(reader.view.title().as_deref(), Some("closed"), "old viewer generation must be ignored");
    scan(&current);
    assert_eq!(reader.view.title().as_deref(), Some("collected"));
    assert_eq!(page.bonus.clicks.borrow().len(), 4);
    assert_eq!(page.program.borrow()[0].today("delta").unwrap().chests, 2);
    eprintln!("CHEST_LIST account=1 hidden=true video=false stale_clicks=0 cooldown_clicks=0 after_90s=1 before=460 after=510 other_chat_unchanged=true");
    drop(reader);
    background.close();
    window.close();

    // A new Hub can start in Jogo or Resumo without ever mapping Lives.
    let cold = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), Some(&dir));
    cold.enable_media(&dir);
    cold.fixture_account_session(1, webkit6::NetworkSession::new_ephemeral());
    cold.fixture_auto_html(
        1,
        r#"<h1>Profile Settings</h1><label id="label" for="field">Username</label>
        <input id="field" aria-labelledby="label" value="cold_viewer" disabled>"#,
    );
    assert!(cold.twitch_auto_enabled(1));
    let mut statuses = std::array::from_fn(|_| crate::chrome_restock::Status::default());
    statuses[0] = status;
    cold.tick_auto_twitch(&dir, &statuses, true);
    fixture_wait("background Auto profile before visiting Lives", &|| {
        cold.auto_twitch_confirmation(&dir, 1).is_some()
    });
    assert_eq!(cold.twitch_owner(1).unwrap().viewer, "cold_viewer");
    assert!(!cold.root.is_mapped() && cold.points.viewer.borrow().is_none());
    assert!(cold.catalog.borrow().is_empty());
    let channels = [
        "https://www.twitch.tv/epsilon".to_owned(),
        "https://www.twitch.tv/zeta".to_owned(),
    ];
    fixture_twitch_feed(&cold, 1, &channels);
    cold.points.fixture_chat.set(Some(
        r#"<div class="community-points-summary">
        <span data-test-selector="copo-balance-string">460</span>
        <button aria-label="Claim Bonus" onclick="this.hidden=true">
        <span class="claimable-bonus__icon">Collect</span></button></div>"#,
    ));
    let start = std::time::Instant::now();
    cold.set_auto_scope(1, Some((&scope.character, &scope.session)));
    cold.refresh_twitch_points(&scope, &channels[..1], start);
    cold.twitch_partners(1, Some((scope.clone(), &channels)));
    assert!(
        cold.points.running(),
        "a verified Auto slot must not wait for a visible login"
    );
    cold.refresh_twitch_shop();
    assert!(cold.shop_running(), "the balance sweep must not starve price discovery");
    cold.store_task.take().unwrap().abort();
    fixture_wait("closed channel with a game document", &|| {
        !cold.points.running()
    });
    assert_eq!(
        cold.program.borrow()[0].channels["epsilon"].balance,
        Some(460)
    );
    assert_eq!(*cold.bonus.clicks.borrow(), [(1, "epsilon".to_owned())]);
    assert!(cold.points.viewer.borrow().is_none());
    // The verified slot may now read the store. A free chest never authorizes spending.
    assert!(cold.store_target(1, "epsilon").is_some());
    assert!(!cold.program.borrow()[0].saved.prefs.automatic);
    assert!(cold.program.borrow()[0].saved.prefs.authorized.is_empty());
    assert_eq!(cold.rewards.sends.get(), 0);

    cold.set_auto_scope(1, None);
    cold.twitch_partners(1, None);
    cold.points.viewer.replace(Some("previous_viewer".into()));
    cold.refresh_slot_points(1, &channels, start + points::INTERVAL);
    fixture_wait("closed channel without the game", &|| {
        !cold.points.running()
    });
    assert_eq!(cold.points.read_channels.borrow().as_slice(), ["epsilon", "zeta"]);
    assert_eq!(cold.points.reader_creations.get(), 2);
    assert_eq!(cold.program.borrow()[0].channels["zeta"].balance, Some(460));
    assert_eq!(
        cold.bonus.clicks.borrow().last(),
        Some(&(1, "zeta".to_owned()))
    );
    assert_eq!(cold.bonus.clicks.borrow().len(), 2);
    assert!(!cold.root.is_mapped() && cold.store_target(1, "zeta").is_none());

    let absent = Channel::link("https://www.twitch.tv/absent").unwrap();
    cold.points.request_channel(1, &absent);
    let readers = cold.points.reader_creations.get();
    cold.refresh_slot_points(1, &channels, start + points::INTERVAL + Duration::from_secs(1));
    assert_eq!(cold.points.reader_creations.get(), readers);
    assert_eq!(cold.points.read_channels.borrow().as_slice(), ["epsilon", "zeta"]);

    let epsilon = Channel::link(&channels[0]).unwrap();
    cold.points.request_channel(1, &epsilon);
    cold.refresh_slot_points(1, &channels, start + points::INTERVAL + Duration::from_secs(2));
    fixture_wait("targeted channel refresh", &|| !cold.points.running());
    assert_eq!(cold.points.read_channels.borrow().as_slice(), ["epsilon", "zeta", "epsilon"]);

    cold.points.request_refresh();
    cold.refresh_slot_points(1, &channels, start + points::INTERVAL + Duration::from_secs(3));
    fixture_wait("manual refresh includes known channels", &|| !cold.points.running());
    assert_eq!(
        cold.points.read_channels.borrow().as_slice(),
        ["epsilon", "zeta", "epsilon", "epsilon", "zeta"]
    );
    {
        let accounts = cold.program.borrow();
        let epsilon_live = &accounts[0].channels["epsilon"];
        let balance_seen = epsilon_live.balance_at.unwrap();
        assert_eq!(
            epsilon_live.recent_balance(balance_seen + Duration::from_secs(89)),
            Some(460)
        );
        assert_eq!(
            epsilon_live.recent_balance(balance_seen + Duration::from_secs(90)),
            None
        );
    }
    let readers = cold.points.reader_creations.get();
    cold.refresh_slot_points(
        1,
        &channels,
        start + 2 * points::INTERVAL + Duration::from_secs(3),
    );
    assert!(!cold.points.running());
    assert_eq!(
        cold.points.reader_creations.get(),
        readers,
        "known passive channels do not reopen a chat on the 60-second tick"
    );
    assert_eq!(
        cold.points.read_channels.borrow().as_slice(),
        ["epsilon", "zeta", "epsilon", "epsilon", "zeta"]
    );

    cold.refresh_slot_points(
        1,
        &channels,
        start + 16 * points::INTERVAL + Duration::from_secs(3),
    );
    fixture_wait("due passive chest check", &|| !cold.points.running());
    assert_eq!(
        cold.points.read_channels.borrow().as_slice(),
        ["epsilon", "zeta", "epsilon", "epsilon", "zeta", "epsilon", "zeta"]
    );
    assert_eq!(cold.points.reader_creations.get(), readers + 1);
    assert_eq!(cold.bonus.clicks.borrow().len(), 2);

    cold.program.borrow_mut()[0].saved.prefs.auto_chest = false;
    let readers = cold.points.reader_creations.get();
    cold.refresh_slot_points(
        1,
        &channels,
        start + 32 * points::INTERVAL + Duration::from_secs(3),
    );
    assert!(!cold.points.running());
    assert_eq!(cold.points.reader_creations.get(), readers);

    cold.twitch_profiles.borrow_mut()[0]
        .as_mut()
        .unwrap()
        .auto_until = None;
    cold.refresh_slot_points(1, &channels, start + 34 * points::INTERVAL);
    assert!(
        !cold.points.running(),
        "the stale label cannot replace expired Auto proof"
    );
    cold.points.viewer.replace(Some("cold_viewer".into()));
    cold.twitch_logged_out.set([true, false, false, false]);
    cold.refresh_slot_points(1, &channels, start + 34 * points::INTERVAL);
    assert!(!cold.points.running() && cold.twitch_owner(1).is_none());
    eprintln!("CHEST_COLD mapped=false game=1 slot=1 stale_label_ignored=true logout_blocked=true");
}

#[test]
#[ignore = "isolated GTK/WebKit, synthetic player only"]
fn twitch_auto_follow_clicks_only_once_on_an_advancing_partner() {
    use webkit6::prelude::*;
    gtk::init().unwrap();
    let _drain = DrainWebKit;
    let dir = std::env::temp_dir().join(format!("pokehub-follow-{}", std::process::id()));
    crate::private_dir(&dir).unwrap();
    let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), Some(&dir));
    page.enable_media(&dir);
    page.fixture_account_session(1, webkit6::NetworkSession::new_ephemeral());
    fixture_verified_twitch(&page, 1, "fixture_viewer");
    let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
    window.present();
    fixture_wait("Lives mapped", &|| page.root.is_mapped());
    let channel = Channel::link("https://www.twitch.tv/alpha").unwrap();
    fixture_twitch_feed(&page, 1, &[channel.url()]);
    page.set_catalog(&[channel.url()], &[], true);
    page.twitch_partners(1, None);
    let (player, _) = fixture_attach_media(&page, &channel);
    let url = channel.direct_routes().player;
    player.load_html(r#"<title>ready</title><button data-a-target="follow-button" aria-label="Seguir"
        onclick="document.title=document.title==='ready'?'once':'duplicate'">Seguir</button>"#,Some(&url));
    fixture_wait("player ready", &|| player.is_mapped() && !player.is_loading() && player.title().as_deref()==Some("ready"));
    page.track_video(&player, 1, &channel.url());
    assert!(page.set_twitch_auto_enabled(1, true));
    page.sample_video(&player, "advancing");
    fixture_quiet(150);
    assert_eq!(player.title().as_deref(),Some("ready"));
    page.program.borrow_mut()[0].saved.prefs.auto_follow = true;
    page.sample_video(&player, "paused");
    fixture_quiet(150);
    assert_eq!(player.title().as_deref(),Some("ready"));
    page.sample_video(&player, "advancing");
    fixture_wait("follow clicked", &|| player.title().as_deref()==Some("once"));
    page.track_video(&player, 1, &channel.url());
    page.sample_video(&player, "advancing");
    fixture_quiet(400);
    assert_eq!(player.title().as_deref(),Some("once"));
    assert!(page.program.borrow()[0].saved.follow_handled.contains("alpha"));
    window.close();
    std::fs::remove_dir_all(dir).unwrap();
}
