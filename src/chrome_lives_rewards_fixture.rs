#[test]
#[ignore = "isolated GTK/WebKit, synthetic chat only"]
fn twitch_store_checks_receipts_and_never_retries_an_uncertain_charge() {
    use crate::chrome_lives_auto::Scope;
    use std::time::Instant;
    gtk::init().unwrap();
    let _drain = DrainWebKit;
    let dir = std::env::temp_dir().join(format!("pokehub-rewards-{}", std::process::id()));
    crate::private_dir(&dir).unwrap();
    let lock = std::fs::File::create(dir.join("conta-1.lock")).unwrap();
    lock.try_lock().unwrap();
    let mut status = crate::chrome_restock::Status::default();
    status.connected = true;
    status.live.twitch = crate::chrome_restock::LiveHudState::Eligible;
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
    let window = gtk::Window::builder()
        .default_width(1024)
        .default_height(760)
        .child(&page.root)
        .build();
    window.present();
    fixture_wait("reward panel mapped", &|| page.root.is_mapped());
    let scope = Scope {
        account: 1,
        character: status.character.clone().unwrap(),
        session: status.session.clone().unwrap(),
        document_href: status.document_href.clone().unwrap(),
        document_token: status.document_token.clone().unwrap(),
    };
    let list = vec![
        "https://www.twitch.tv/alpha".into(),
        "https://www.twitch.tv/beta".into(),
    ];
    page.program.borrow_mut()[0]
        .saved
        .prefs
        .favorites
        .insert("alpha".into());
    fixture_twitch_feed(&page, 1, &list);
    page.set_catalog(&list, &[], true);
    page.twitch_partners(1, Some((scope.clone(), &list)));
    assert!(page.program.borrow()[0].notices.is_empty());
    page.twitch_partners(1, Some((scope.clone(), &list[1..])));
    page.twitch_partners(1, Some((scope.clone(), &list)));
    page.twitch_partners(1, Some((scope.clone(), &list)));
    assert_eq!(page.program.borrow()[0].notices.len(), 1);
    assert!(
        page.program.borrow()[0].notices[0]
            .text
            .contains("alpha   ·   Favorito ao vivo")
    );
    assert!(page.program.borrow()[1].notices.is_empty());
    page.program.borrow_mut()[0].saved.prefs.favorites.clear();
    eprintln!("TWITCH_FAVORITE first=0 came_online=1 duplicate=0 other_account=0");
    // Only copy the package selection to a currently connected, unarmed destination.
    let lock2 = std::fs::File::create(dir.join("conta-2.lock")).unwrap();
    lock2.try_lock().unwrap();
    let mut second = crate::chrome_restock::Status::default();
    second.connected = true;
    second.live.twitch = crate::chrome_restock::LiveHudState::Eligible;
    second.character = Some("Treinador B".into());
    second.session = Some(format!("{}:2", std::process::id()));
    second.document_href = status.document_href.clone();
    second.document_token = Some("second-document".into());
    crate::chrome_restock::fixture_write_live_document(&dir, 2, &second).unwrap();
    page.fixture_account_session(2, webkit6::NetworkSession::new_ephemeral());
    assert!(!crate::chrome_restock::live_playback_preference(&dir, 2, "Treinador B"));
    let proof2 = auto_twitch_scope(2, &second).unwrap();
    let scope2 = Scope {
        account: 2,
        character: proof2.character.clone(),
        session: proof2.session.clone(),
        document_href: proof2.href.clone(),
        document_token: proof2.token.clone(),
    };
    fixture_verified_twitch(&page, 2, "second_viewer");
    fixture_twitch_feed(&page, 2, &list);
    page.bind_program(2, &scope2.character, &scope2.session, "second_viewer");
    page.auto_twitch_scopes.borrow_mut()[1] = Some(proof2.clone());
    page.auto_twitch_proofs.borrow_mut()[1] = Some(AutoTwitchProof {
        scope: proof2,
        session: page.media_session(2).unwrap(),
        until: Instant::now() + std::time::Duration::from_secs(120),
    });
    let owner = {
        let mut states = page.program.borrow_mut();
        assert_eq!(states[1].viewer, "second_viewer");
        states[1].saved.prefs.limit = 1;
        states[0].saved.prefs.hours = [3, 5, 10];
        states[0].saved.prefs.enabled = [true, false, true];
        states[0].saved.prefs.order.swap(0, 2);
        states[0].owner.clone()
    };
    page.twitch_partners(2, Some((scope2.clone(), &list)));
    let target2 = page.store_target(2, "alpha").unwrap();
    assert!(!page.copy_twitch_packages(&profile, &Rc::new(()), &target2));
    assert!(page.copy_twitch_packages(&profile, &owner, &target2));
    let other =
        program::Account::load(&dir, 2, &scope2.character, &scope2.session, "second_viewer")
            .unwrap();
    assert_eq!(other.saved.prefs.hours, [3, 5, 10]);
    assert_eq!(other.saved.prefs.enabled, [true, false, true]);
    assert_eq!(
        other.saved.prefs.order,
        page.program.borrow()[0].saved.prefs.order
    );
    assert_eq!(other.saved.prefs.limit, 1);
    assert!(
        !other.saved.prefs.automatic
            && other.saved.prefs.authorized.is_empty()
            && other.saved.ledger.entries.is_empty()
    );
    page.program.borrow_mut()[1].saved.prefs.automatic = true;
    assert!(!page.copy_twitch_packages(&profile, &owner, &target2));
    page.program.borrow_mut()[1].saved.prefs.automatic = false;
    page.fixture_auto_expire(2);
    assert!(!page.copy_twitch_packages(&profile, &owner, &target2));
    page.twitch_partners(2, None);
    page.program.borrow_mut()[0].saved.prefs = program::Preferences::default();
    eprintln!(
        "TWITCH_PACKAGE_COPY priority=true durations=true automatic=false active_and_expired=blocked"
    );
    let markup = r#"<div class="community-points-summary">
      <button aria-label="Pontos do canal" onclick="document.getElementById('shop').hidden=false">
      <span data-test-selector="copo-balance-string">900</span></button>
      <button aria-label="Coletar bônus" onclick="document.title='wrong-button'"><span class="claimable-bonus__icon"></span></button>
    </div><div role="status">Resgatou pokeAFK +10% XP · 1h</div>
    <div role="dialog" id="shop" hidden><div class="reward-center__content">
    <div class="rewards-list">
      <div><button onclick="this.disabled=true;this.closest('.reward-center__content').append(document.querySelector('template').content.cloneNode(true))"><span class="reward-icon__cost">300</span></button><p>pokeAFK +10% XP · 1h</p></div>
      <div><button onclick="document.title='wrong-button'"><span class="reward-icon__cost">800</span></button><p>pokeAFK +10% XP · 3h</p></div>
    </div>
    <template><div id="details">
      <h3>pokeAFK +10% XP · 1h</h3>
      <button onclick="document.title='wrong-button'">Resgatar 3000</button>
      <button id="pay" onclick="this.disabled=true;document.querySelector('span').textContent='600';document.querySelector('[role=status]').textContent='Resgatou pokeAFK +10% XP · 1h com sucesso'">Resgatar <span>300</span></button>
    </div></template></div></div>"#;
    let identity = |viewer: &str| {
        format!(
            "<h1>Profile Settings</h1><label id='label' for='username'>Username</label><input id='username' aria-labelledby='label' value='{viewer}' disabled>"
        )
    };
    page.fixture_auto_html(1, &identity("fixture_viewer"));
    let offer = program::Offer {
        package: program::Package {
            kind: program::Kind::Xp,
            hours: 1,
        },
        available: true,
        title: "pokeAFK +10% XP · 1h".to_owned(),
        cost: 300,
    };
    let make = |slug: &str| rewards::Purchase {
        slug: slug.into(),
        offer: offer.clone(),
    };
    let item = make("alpha");
    let start = |html: String| {
        page.rewards.sample.replace(Some(html));
        assert!(page.submit_rewards(&profile, vec![item.clone()]));
        assert!(page.rewards.busy.get());
        assert!(!page.submit_rewards(&profile, vec![item.clone()]));
    };
    let done = || !page.rewards.busy.get();
    let fill = || {
        let mut states = page.program.borrow_mut();
        let a = &mut states[0];
        for slug in ["alpha", "beta"] {
            a.channels.insert(
                slug.to_owned(),
                program::Live {
                    balance: Some(900),
                    offers: vec![offer.clone()],
                    offers_at: Some(Instant::now()),
                    balance_at: Some(Instant::now()),
                    ..Default::default()
                },
            );
        }
    };
    fill();
    assert!(!page.submit_rewards(&profile, vec![item.clone(), item.clone()]));
    assert!(!page.submit_rewards(&profile, vec![make("missing")]));
    let guard = dir.join("twitch-bonus/validation-only");
    crate::private_dir(guard.parent().unwrap()).unwrap();
    std::fs::write(&guard, "hold").unwrap();
    assert!(!page.submit_rewards(&profile, vec![item.clone()]));
    assert_eq!(page.rewards.sends.get(), 0);
    std::fs::write(&guard, "1 free-only").unwrap();
    assert!(!page.submit_rewards(&profile, vec![item.clone()]));
    assert_eq!(
        page.rewards.sends.get(),
        0,
        "free-only never permits a spend"
    );
    std::fs::remove_file(guard).unwrap();
    status.busy = true;
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    assert!(!page.submit_rewards(&profile, vec![item.clone()]));
    status.busy = false;
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    let target = page.store_target(1, "alpha").unwrap();
    page.twitch_partners(1, Some((scope.clone(), &list[1..])));
    page.twitch_partners(1, Some((scope.clone(), &list)));
    assert!(!target.current(&page));
    assert!(
        !page.submit_rewards(&profile, vec![item.clone()]),
        "removed offers require a new quote"
    );
    fill();
    page.rewards
        .sample
        .replace(Some(markup.replace(">300</span>", ">301</span>")));
    assert!(page.submit_rewards(&profile, vec![item.clone(), make("beta")]));
    assert!(page.rewards.busy.get());
    assert_eq!(page.rewards.waiting.borrow().len(), 1);
    let mut unrelated = profile.clone();
    unrelated.account = 2;
    assert!(!page.cancel_twitch_queue(&unrelated));
    assert!(page.cancel_twitch_queue(&profile));
    assert!(page.rewards.waiting.borrow().is_empty());
    assert!(!page.cancel_twitch_queue(&profile));
    assert!(page.rewards.busy.get());
    eprintln!("TWITCH_QUEUE cancel=one_pending other_profile=blocked current=preserved");
    fixture_wait("updated price cannot be spent", &done);
    assert_eq!(page.rewards.sends.get(), 0);
    page.fixture_auto_html(1, &identity("different_viewer"));
    start(markup.to_owned());
    fixture_wait("viewer proof must match the profile", &done);
    page.fixture_auto_html(1, &identity("fixture_viewer"));
    assert_eq!(page.rewards.sends.get(), 0);
    start(markup.to_owned());
    fixture_quiet(100);
    page.twitch_partners(1, None);
    page.twitch_partners(1, Some((scope.clone(), &list)));
    fill();
    fixture_wait("lost authority cannot be restored by A-B-A", &done);
    assert_eq!(page.rewards.sends.get(), 0);
    // Use the real automatic dispatcher. A persisted opt-in alone cannot spend.
    {
        let mut states = page.program.borrow_mut();
        let a = &mut states[0];
        a.failed_attempt = [None; 3];
        a.failed_shops.clear();
        a.saved.prefs.enabled = [true, false, false];
        a.saved.prefs.authorized = vec![item.clone()];
        a.saved.prefs.automatic = true;
        assert!(a.save());
    }
    assert!(page.set_twitch_auto_enabled(1, true));
    assert!(page.twitch_auto_enabled(1));
    assert!(!crate::chrome_restock::live_playback_preference(&dir, 1, &scope.character));
    let auto = || {
        page.rewards.checked.set(None);
        page.update_twitch_rewards();
    };
    // Online renewal still needs its game-document proof.
    auto();
    assert!(done());
    assert_eq!(page.rewards.sends.get(), 0);
    status.connected = false;
    status.paused = true;
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    page.twitch_partners(1, None);
    assert!(page.program.borrow()[0].scope.is_none());
    fill();
    let status_path = dir.join("conta-1-status.json");
    std::fs::remove_file(&status_path).unwrap();
    auto();
    assert!(done(), "missing pause state blocks redemption");
    assert_eq!(page.rewards.sends.get(), 0);
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    page.rewards.repeat_chat_before_receipt.set(true);
    let earlier = Instant::now();
    let alpha = Channel::named(Platform::Twitch, "alpha").unwrap();
    page.root.set_visible(false);
    auto();
    assert!(done(), "offline pause blocks redemption");
    assert_eq!(page.rewards.sends.get(), 0);
    assert!(page.set_twitch_auto_enabled(1, false));
    status.paused = false;
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    auto();
    assert!(done(), "the Auto video preference blocks redemption");
    assert_eq!(page.rewards.sends.get(), 0);
    assert!(page.set_twitch_auto_enabled(1, true));
    {
        let mut states = page.program.borrow_mut();
        states[0].saved.prefs.enabled = [false, false, false];
        assert!(states[0].save());
    }
    auto();
    assert!(done(), "an unselected bonus type blocks redemption");
    assert_eq!(page.rewards.sends.get(), 0);
    {
        let mut states = page.program.borrow_mut();
        states[0].saved.prefs.enabled = [true, false, false];
        assert!(states[0].save());
    }
    auto();
    auto();
    assert!(!done(), "Twitch-only renewal proceeds with the game offline");
    fixture_wait("exact price and fresh receipt", &done);
    auto();
    assert!(done(), "no repeat after the automatic renewal");
    assert_eq!(
        page.program.borrow()[0].saved.ledger.entries[0].source,
        Some(("alpha".into(), 300))
    );
    let check_history = || {
        let states = page.program.borrow();
        let week = report::Report::week(&states[0], rewards::now()).unwrap();
        assert_eq!(week.records.len(), 1, "only the confirmed store receipt");
        assert_eq!(week.records[0].amount, 300);
        assert!(matches!(week.records[0].kind, report::RecordKind::Bonus(_)));
    };
    assert!(!page.rewards.repeat_chat_before_receipt.get());
    assert!(!page.current_points_read(1, "alpha", earlier));
    assert!(page.current_points_read(1, "beta", earlier));
    assert!(page.current_points_read(2, "alpha", earlier));
    page.save_points(&alpha, 900, earlier);
    assert_eq!(page.program.borrow()[0].channels["alpha"].balance, Some(600));
    page.save_points(&alpha, 600, Instant::now());
    assert_eq!(page.program.borrow()[0].today("alpha").unwrap().spent, 300);
    assert_eq!(page.program.borrow()[0].today("alpha").unwrap().earned, 0);
    eprintln!("TWITCH_DEBIT confirmed=600 stale_900=rejected fresh=600 spent=300 unrelated=preserved");
    check_history();
    page.root.set_visible(true);
    eprintln!(
        "TWITCH_AUTO_REWARD synthetic=true game_offline=true no_scope=true pause=true sends=1 slot=1 no_repeat=true"
    );
    assert_eq!(
        page.rewards.sends.get(),
        1,
        "the first accepted offer must send once"
    );
    assert_eq!(page.program.borrow()[0].saved.ledger.entries.len(), 1);
    assert_eq!(
        page.program.borrow()[0].channels["alpha"].balance,
        Some(600)
    );
    assert_eq!(page.program.borrow()[0].channels["beta"].balance, Some(900));
    assert!(
        page.program.borrow()[0].outside.is_empty(),
        "a Hub receipt is not an outside purchase"
    );
    eprintln!(
        "TWITCH_STORE guard=hold price_change=blocked profile_change=blocked old_document=blocked sent=1 receipt=1 cost=300"
    );
    let stale_offline_target = store::RequestTarget::Twitch(
        page.store_twitch_reward_target(1, "alpha").unwrap(),
    );
    status.connected = true;
    crate::chrome_restock::fixture_write_live_document(&dir, 1, &status).unwrap();
    page.twitch_partners(1, Some((scope.clone(), &list)));
    assert!(!stale_offline_target.current(&page), "a changed game binding revokes the Twitch target");
    let proof = auto_twitch_scope(1, &status).unwrap();
    page.auto_twitch_scopes.borrow_mut()[0] = Some(proof.clone());
    page.auto_twitch_proofs.borrow_mut()[0] = Some(AutoTwitchProof {
        scope: proof,
        session: page.media_session(1).unwrap(),
        until: Instant::now() + std::time::Duration::from_secs(120),
    });
    fill();
    start(markup.replace("1h com sucesso", "1h"));
    fixture_wait("second request dispatched", &|| {
        page.rewards.sends.get() == 2
    });
    assert!(page.program.borrow()[0].saved.ledger.pending.is_some());
    fixture_quiet(11000);
    assert!(done());
    assert!(!page.submit_rewards(&profile, vec![item.clone()]));
    assert_eq!(page.rewards.sends.get(), 2);
    assert_eq!(page.program.borrow()[0].saved.ledger.entries.len(), 1);
    {
        let states = page.program.borrow();
        let recent = &states[0].recent_redemptions;
        assert!(recent.front().unwrap().contains("sem confirmação"));
        assert!(recent.iter().any(|s| s.contains("Resgate confirmado")));
        assert!(states[1].recent_redemptions.is_empty());
    }
    assert!(page.twitch_menu.grab_focus());
    page.twitch_menu.popup();
    let pop = page.twitch_menu.popover().unwrap();
    fixture_wait("pending receipt review", &|| pop.is_mapped());
    let stack = pop
        .child()
        .unwrap()
        .last_child()
        .unwrap()
        .downcast::<gtk::Stack>()
        .unwrap();
    stack.set_visible_child_name("bonus");
    let mut pending = vec![stack.visible_child().unwrap()];
    while let Some(widget) = pending.pop() {
        if let Some(b) = widget
            .downcast_ref::<gtk::Button>()
            .filter(|b| b.label().as_deref() == Some("Limpar lista"))
        {
            fixture_wait("results button", &|| b.is_mapped());
            b.emit_clicked();
            break;
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            child = c.next_sibling();
            pending.push(c);
        }
    }
    assert!(page.program.borrow()[0].recent_redemptions.is_empty());
    assert!(page.program.borrow()[0].saved.ledger.pending.is_some());
    assert_eq!(page.rewards.sends.get(), 2);
    page.track_points(1, "alpha", 600);
    check_history();
    assert!(
        page.program.borrow()[0].outside.is_empty(),
        "a pending receipt must stay pending"
    );
    eprintln!("TWITCH_RECEIPTS cleared_display=true pending_preserved=true sends=2");
    assert!(page.current_auto_balance_scope(1).is_some());
    let logout_target = store::RequestTarget::Twitch(
        page.store_twitch_reward_target(1, "alpha").unwrap(),
    );
    // The request started from the background. Waking off the Lives page
    // must not bring up an interactive login or retry the pending action.
    page.root.set_visible(false);
    page.twitch_after_sleep();
    assert!(!logout_target.current(&page), "logout revokes Twitch-only targets");
    assert!(!page.fixture_foreground_recheck_running());
    assert!(page.current_auto_balance_scope(1).is_none());
    assert!(page.twitch_owner(1).is_none());
    assert!(page.program.borrow()[0].file.is_none(), "sleep must revoke the current profile");
    assert!(page.program.borrow()[0].channels.is_empty());
    assert!(
        page.program.borrow()[0]
            .all_offers(Instant::now())
            .is_empty()
    );
    assert!(!page.twitch_inhibit_requested(Instant::now()));
    fixture_verified_twitch(&page, 1, "fixture_viewer");
    assert!(page.current_auto_balance_scope(1).is_none());
    assert!(page.program.borrow()[0].saved.ledger.pending.is_some());
    assert!(page.program.borrow()[0].channels.get("alpha")
        .and_then(|channel| channel.recent_balance(Instant::now())).is_none());
    assert!(page.program.borrow()[0].all_offers(Instant::now()).is_empty());
    assert_eq!(page.rewards.sends.get(), 2);
    eprintln!("TWITCH_WAKE old_price=false old_session=false pending=true repeated=false");
    let disk = program::Account::load(&dir, 1, "Treinador A", "after", "fixture_viewer").unwrap();
    assert!(disk.saved.ledger.pending.is_some());
    assert_eq!(disk.saved.ledger.entries.len(), 1);
    eprintln!(
        "TWITCH_STORE stale_receipt=refused balance_alone=false repeat=blocked pending_after_restart=true"
    );

    window.close();
    window.set_child(gtk::Widget::NONE);
    drop(page);
    fixture_quiet(450);
}
