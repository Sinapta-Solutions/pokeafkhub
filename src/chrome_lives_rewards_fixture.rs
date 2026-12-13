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
    page.fixture_auto_mark_confirmed(1);
    page.set_auto_scope(1, Some(("Treinador A", status.session.as_deref().unwrap())));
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
    page.set_catalog(&list, &[], true);
    page.twitch_partners(1, Some((scope.clone(), &list)));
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
      <button id="pay" onclick="this.disabled=true;document.querySelector('span').textContent='600';document.querySelector('[role=status]').textContent='Resgatou pokeAFK +10% XP · 1h com sucesso'">300</button>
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
        a.saved.prefs.authorized = vec![item.clone()];
        a.saved.prefs.automatic = true;
        assert!(a.save());
    }
    crate::chrome_restock::save_live_playback_preference(
        &dir,
        1,
        &scope.character,
        &scope.session,
        true,
    )
    .unwrap();
    let auto = || {
        page.rewards.checked.set(None);
        page.update_twitch_rewards();
    };
    auto();
    assert!(done());
    let proof = auto_twitch_scope(&dir, 1, &status).unwrap();
    page.auto_twitch_scopes.borrow_mut()[0] = Some(proof.clone());
    page.auto_twitch_proofs.borrow_mut()[0] = Some(AutoTwitchProof {
        scope: proof,
        session: page.media_session(1).unwrap(),
        until: Instant::now() + std::time::Duration::from_secs(120),
    });
    page.root.set_visible(false);
    auto();
    assert!(!done());
    auto();
    fixture_wait("exact price and fresh receipt", &done);
    auto();
    assert!(done(), "no repeat after the automatic renewal");
    assert_eq!(
        page.program.borrow()[0].saved.ledger.entries[0].source,
        Some(("alpha".into(), 300))
    );
    page.root.set_visible(true);
    eprintln!(
        "TWITCH_AUTO_REWARD synthetic=true no_proof=blocked hidden=true slot=1 no_repeat=true"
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
    eprintln!(
        "TWITCH_STORE guard=hold price_change=blocked profile_change=blocked old_document=blocked sent=1 receipt=1 cost=300"
    );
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
