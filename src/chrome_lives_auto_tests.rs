use super::*;

#[derive(Default)]
struct Fake {
    twitch_limit: Option<usize>,
    focus: Option<(u8, String)>,
    starts: Vec<(u8, String, String)>,
    attempts: Vec<(u8, String, String)>,
    closes: Vec<(u8, String)>,
    fail_close: bool,
    failed: Option<(u8, String)>,
    fail_start: Option<(u8, String, StartError<&'static str>)>,
}
impl Player for Fake {
    type Handle = (u8, String);
    type Error = &'static str;
    fn start(&mut self, scope: &Scope, channel: &Channel) -> Result<Self::Handle, StartError<Self::Error>> {
        self.attempts.push((scope.account, scope.session.clone(), channel.url.clone()));
        if self.fail_start.as_ref().is_some_and(|(account, url, _)| *account == scope.account && url == &channel.url) {
            return Err(self.fail_start.take().unwrap().2);
        }
        self.starts
            .push((scope.account, scope.session.clone(), channel.url.clone()));
        Ok((scope.account, channel.url.clone()))
    }
    fn twitch_limit(&self,_:&Scope)->usize{ self.twitch_limit.unwrap_or(2) }
    fn focused(&self, handle: &Self::Handle) -> bool { self.focus.as_ref() == Some(handle) }
    fn failed(&self, handle: &Self::Handle) -> bool {
        self.failed.as_ref() == Some(handle)
    }
    fn close(&mut self, handle: &mut Self::Handle) -> Result<(), Self::Error> {
        if self.fail_close {
            return Err("close");
        }
        self.closes.push(handle.clone());
        if self.failed.as_ref() == Some(handle) { self.failed = None; }
        Ok(())
    }
}
fn snapshot(account: u8) -> Snapshot {
    let scope = Scope {
        account,
        character: format!("trainer-{account}"),
        session: format!("session-{account}"),
        document_href: "https://pokeafk.io/#play".into(),
        document_token: "doc-1".into(),
    };
    let channels = [
        (Platform::Twitch, "https://www.twitch.tv/a"),
        (Platform::Twitch, "https://www.twitch.tv/b"),
        (Platform::Twitch, "https://www.twitch.tv/c"),
        (Platform::Kick, "https://kick.com/a"),
        (Platform::Kick, "https://kick.com/b"),
        (Platform::Kick, "https://kick.com/c"),
    ]
    .into_iter()
    .map(|(platform, url)| Channel {
        platform,
        url: url.into(),
    })
    .collect();
    Snapshot {
        current: scope.clone(),
        catalog_scope: scope.clone(),
        preference_enabled: true,
        twitch_catalog_valid_until: Some(100),
        kick_catalog_valid_until: Some(100),
        twitch_session: Some(SessionConfirmation {
            scope: scope.clone(),
            platform: Platform::Twitch,
            valid_until: 100,
        }),
        kick_session: Some(SessionConfirmation {
            scope,
            platform: Platform::Kick,
            valid_until: 100,
        }),
        channels,
        manual: None,
    }
}
#[test]
fn accounts_are_independent_and_capped_without_duplicates() {
    let mut auto = Auto::new(Fake::default());
    let mut a = snapshot(1);
    a.channels.push(a.channels[0].clone());
    let b = snapshot(2);
    auto.reconcile(1, Some(&a), 1).unwrap();
    auto.reconcile(2, Some(&b), 1).unwrap();
    auto.reconcile(1, Some(&a), 2).unwrap();
    assert_eq!(auto.player.starts.len(), 8);
    assert_eq!(auto.running[&1].len(), 4);
    assert_eq!(auto.running[&2].len(), 4);
    // Presentation, navigation and focus are deliberately absent from this interface.
    a.preference_enabled = false;
    auto.reconcile(1, Some(&a), 3).unwrap();
    assert_eq!(auto.running[&1].len(), 0);
    assert_eq!(auto.running[&2].len(), 4);
    assert!(auto.player.closes.iter().all(|(account, _)| *account == 1));
}

#[test]
fn recovery_replaces_only_the_failed_player_after_close() {
    let mut auto = Auto::new(Fake::default());
    let a = snapshot(1);
    let b = snapshot(2);
    auto.reconcile(1, Some(&a), 1).unwrap();
    auto.reconcile(2, Some(&b), 1).unwrap();
    let failed = (1, "https://kick.com/a".into());
    auto.player.failed = Some(failed.clone());
    auto.player.fail_close = true;
    assert_eq!(auto.reconcile(1, Some(&a), 2), Err(AutoError::Close("close")));
    assert_eq!(auto.player.starts.len(), 8);
    auto.player.fail_close = false;
    auto.reconcile(1, Some(&a), 3).unwrap();
    auto.reconcile(2, Some(&b), 3).unwrap();
    assert_eq!(auto.player.closes, [failed]);
    assert_eq!(auto.player.starts.len(), 9);
    assert_eq!(auto.player.starts[8], (1, "session-1".into(), "https://kick.com/a".into()));
}

#[test]
fn local_start_failure_is_reported_after_other_chosen_channels_and_accounts() {
    let mut auto = Auto::new(Fake {
        fail_start: Some((1, "https://www.twitch.tv/a".into(), StartError::LocalNoEffect("start"))),
        ..Fake::default()
    });
    let a = snapshot(1);
    let b = snapshot(2);

    assert_eq!(auto.reconcile(1, Some(&a), 1), Err(AutoError::LocalNoEffect("start")));
    assert_eq!(auto.player.attempts, [
        (1, "session-1".into(), "https://www.twitch.tv/a".into()),
        (1, "session-1".into(), "https://www.twitch.tv/b".into()),
        (1, "session-1".into(), "https://kick.com/a".into()),
        (1, "session-1".into(), "https://kick.com/b".into()),
    ]);
    assert_eq!(auto.running[&1].len(), 3);
    assert!(auto.running[&1].iter().all(|running| running.channel.url != "https://www.twitch.tv/a"));

    auto.reconcile(2, Some(&b), 1).unwrap();
    assert_eq!(auto.running[&2].len(), 4);
    assert_eq!(auto.player.starts.iter().filter(|(account, _, _)| *account == 2).count(), 4);

    auto.reconcile(1, Some(&a), 2).unwrap();
    assert_eq!(auto.running[&1].len(), 4);
    assert_eq!(auto.player.starts.iter().filter(|(account, _, _)| *account == 1).count(), 4);
}

#[test]
fn unavailable_start_failure_stops_later_channel_starts_but_not_other_accounts() {
    let mut auto = Auto::new(Fake {
        fail_start: Some((1, "https://www.twitch.tv/a".into(), StartError::Unavailable("stage unavailable"))),
        ..Fake::default()
    });
    let a = snapshot(1);
    let b = snapshot(2);

    assert_eq!(auto.reconcile(1, Some(&a), 1), Err(AutoError::Unavailable("stage unavailable")));
    assert_eq!(auto.player.attempts, [(1, "session-1".into(), "https://www.twitch.tv/a".into())]);
    assert!(auto.running[&1].is_empty());
    auto.reconcile(2, Some(&b), 1).unwrap();
    assert_eq!(auto.running[&2].len(), 4);
}

#[test]
fn authorization_loss_after_a_start_stops_the_rest_of_the_chosen_channels() {
    let mut auto = Auto::new(Fake {
        fail_start: Some((1, "https://www.twitch.tv/b".into(), StartError::Unavailable("authorization lost"))),
        ..Fake::default()
    });
    let a = snapshot(1);

    assert_eq!(auto.reconcile(1, Some(&a), 1), Err(AutoError::Unavailable("authorization lost")));
    assert_eq!(auto.player.attempts, [
        (1, "session-1".into(), "https://www.twitch.tv/a".into()),
        (1, "session-1".into(), "https://www.twitch.tv/b".into()),
    ]);
    assert_eq!(auto.running[&1].len(), 1);
    assert_eq!(auto.running[&1][0].channel.url, "https://www.twitch.tv/a");
}
#[test]
fn unavailable_or_stale_input_never_starts_and_only_stops_its_account() {
    let mut auto = Auto::new(Fake::default());
    let mut a = snapshot(1);
    let b = snapshot(2);
    a.preference_enabled = false;
    auto.reconcile(1, Some(&a), 1).unwrap();
    assert!(auto.player.starts.is_empty());
    a.preference_enabled = true;
    let twitch = a.twitch_session.take();
    let kick = a.kick_session.take();
    auto.reconcile(1, Some(&a), 1).unwrap();
    assert!(auto.player.starts.is_empty());
    a.twitch_session = twitch;
    a.kick_session = kick;
    auto.reconcile(1, Some(&a), 1).unwrap();
    auto.reconcile(2, Some(&b), 1).unwrap();
    auto.reconcile(1, Some(&a), 100).unwrap();
    assert!(auto.running[&1].is_empty());
    assert_eq!(auto.running[&2].len(), 4);
    auto.reconcile(1, None, 1).unwrap();
    assert_eq!(auto.player.starts.len(), 8);
}
#[test]
fn replaced_session_document_or_character_requires_matching_catalog_and_confirmation() {
    let mut auto = Auto::new(Fake::default());
    let mut a = snapshot(1);
    auto.reconcile(1, Some(&a), 1).unwrap();
    a.current.session = "new-session".into();
    auto.reconcile(1, Some(&a), 2).unwrap();
    assert!(auto.running[&1].is_empty());
    assert_eq!(auto.player.starts.len(), 4);
    a.catalog_scope = a.current.clone();
    auto.reconcile(1, Some(&a), 3).unwrap();
    assert!(auto.running[&1].is_empty());
    confirm_current_sessions(&mut a);
    auto.reconcile(1, Some(&a), 3).unwrap();
    assert_eq!(auto.player.starts.len(), 8);
    a.current.document_token = "new-doc".into();
    auto.reconcile(1, Some(&a), 4).unwrap();
    assert!(auto.running[&1].is_empty());
    a.catalog_scope = a.current.clone();
    auto.reconcile(1, Some(&a), 4).unwrap();
    assert!(auto.running[&1].is_empty());
    confirm_current_sessions(&mut a);
    a.current.character = "other-trainer".into();
    a.catalog_scope = a.current.clone();
    auto.reconcile(1, Some(&a), 5).unwrap();
    assert!(auto.running[&1].is_empty());
}

fn confirm_current_sessions(snapshot: &mut Snapshot) {
    for session in [&mut snapshot.twitch_session, &mut snapshot.kick_session] {
        session.as_mut().unwrap().scope = snapshot.current.clone();
    }
}

#[test]
fn failed_close_is_retained_and_blocks_replacement_until_retry() {
    let mut auto = Auto::new(Fake::default());
    let mut a = snapshot(1);
    let b = snapshot(2);
    auto.reconcile(1, Some(&a), 1).unwrap();
    auto.reconcile(2, Some(&b), 1).unwrap();
    a.current.session = "new".into();
    a.catalog_scope = a.current.clone();
    confirm_current_sessions(&mut a);
    auto.player.fail_close = true;
    assert_eq!(auto.reconcile(1, Some(&a), 2), Err(AutoError::Close("close")));
    assert_eq!(auto.running[&1].len(), 4);
    assert_eq!(auto.running[&2].len(), 4);
    assert_eq!(auto.player.starts.len(), 8);
    // A change back to the old scope cannot cancel a close that already failed.
    let old = snapshot(1);
    assert_eq!(auto.reconcile(1, Some(&old), 2), Err(AutoError::Close("close")));
    auto.player.fail_close = false;
    auto.reconcile(1, Some(&a), 3).unwrap();
    assert_eq!(auto.player.starts.len(), 12);
    assert_eq!(auto.running[&2].len(), 4);
}
#[test]
fn unknown_invalid_and_mismatched_catalogs_fail_closed() {
    let mut auto = Auto::new(Fake::default());
    let mut a = snapshot(1);
    a.twitch_catalog_valid_until = None;
    a.kick_catalog_valid_until = None;
    auto.reconcile(1, Some(&a), 1).unwrap();
    assert!(auto.player.starts.is_empty());
    a.twitch_catalog_valid_until = Some(100);
    a.kick_catalog_valid_until = Some(100);
    a.catalog_scope.account = 2;
    auto.reconcile(1, Some(&a), 1).unwrap();
    a.catalog_scope = a.current.clone();
    a.channels[0].url = "https://twitch.tv.evil/a".into();
    auto.reconcile(1, Some(&a), 1).unwrap();
    a.channels[0].url = "https://www.twitch.tv/a".into();
    a.twitch_catalog_valid_until = Some(1);
    a.kick_catalog_valid_until = Some(1);
    auto.reconcile(1, Some(&a), 1).unwrap();
    assert!(auto.player.starts.is_empty());
}
#[test]
fn failed_start_can_be_retried_and_restart_needs_fresh_inputs() {
    let mut auto = Auto::new(Fake {
        fail_start: Some((1, "https://www.twitch.tv/a".into(), StartError::LocalNoEffect("start"))),
        ..Fake::default()
    });
    let a = snapshot(1);
    assert_eq!(auto.reconcile(1, Some(&a), 1), Err(AutoError::LocalNoEffect("start")));
    assert_eq!(auto.running[&1].len(), 3);
    auto.reconcile(1, Some(&a), 1).unwrap();
    assert_eq!(auto.running[&1].len(), 4);
    let mut restarted = Auto::new(Fake::default());
    restarted.reconcile(1, None, 1).unwrap();
    restarted.reconcile(1, Some(&a), 100).unwrap();
    assert!(restarted.player.starts.is_empty());
    restarted.reconcile(1, Some(&a), 1).unwrap();
    assert_eq!(restarted.player.starts.len(), 4);
}

#[test]
fn a_partial_catalog_keeps_only_the_current_provider_on_its_account() {
    let mut auto = Auto::new(Fake::default());
    let mut a = snapshot(1);
    let b = snapshot(2);
    auto.reconcile(1, Some(&a), 1).unwrap();
    auto.reconcile(2, Some(&b), 1).unwrap();

    a.twitch_catalog_valid_until = Some(2);
    auto.reconcile(1, Some(&a), 2).unwrap();
    assert_eq!(auto.player.starts.len(), 8);
    assert_eq!(
        auto.player.closes,
        [(1, "https://www.twitch.tv/a".into()), (1, "https://www.twitch.tv/b".into())],
    );
    assert_eq!(auto.running[&1].len(), 2);
    assert_eq!(auto.running[&2].len(), 4);

    a.twitch_catalog_valid_until = None;
    let mut restarted = Auto::new(Fake::default());
    restarted.reconcile(1, Some(&a), 2).unwrap();
    assert_eq!(restarted.running[&1].len(), 2);
    assert!(restarted.running[&1].iter().all(|r| r.channel.platform == Platform::Kick));

    a.twitch_catalog_valid_until = Some(50);
    auto.reconcile(1, Some(&a), 3).unwrap();
    assert_eq!(auto.player.starts.len(), 10);
    assert_eq!(auto.running[&1].len(), 4);
    assert_eq!(auto.running[&2].len(), 4);
}

#[test]
fn fresh_catalog_does_not_override_session_expiry_or_ownership() {
    let mut auto = Auto::new(Fake::default());
    let mut a = snapshot(1);
    let b = snapshot(2);
    a.twitch_session.as_mut().unwrap().valid_until = 2;
    auto.reconcile(1, Some(&a), 1).unwrap();
    auto.reconcile(2, Some(&b), 1).unwrap();

    auto.reconcile(1, Some(&a), 2).unwrap();
    assert_eq!(auto.running[&1].len(), 2);
    assert_eq!(auto.running[&2].len(), 4);

    a.twitch_session = b.twitch_session;
    auto.reconcile(1, Some(&a), 2).unwrap();
    assert_eq!(auto.running[&1].len(), 2);
    assert_eq!(auto.running[&2].len(), 4);

    a.twitch_session = a.kick_session.clone();
    auto.reconcile(1, Some(&a), 2).unwrap();
    assert_eq!(auto.running[&1].len(), 2);
    assert_eq!(auto.player.starts.len(), 8);
}

#[test]
fn catalog_additions_fill_vacancies_without_restarting_eligible_channels() {
    let mut auto = Auto::new(Fake::default());
    let mut catalog = snapshot(1);
    let mut expanded = snapshot(1);
    catalog.channels.retain(|channel| !channel.url.ends_with("/a"));
    auto.reconcile(1, Some(&catalog), 1).unwrap();

    auto.reconcile(1, Some(&expanded), 2).unwrap();
    assert_eq!(auto.player.starts.len(), 4);
    assert!(auto.player.closes.is_empty());

    expanded.channels.retain(|channel| !channel.url.ends_with("/c"));
    auto.reconcile(1, Some(&expanded), 3).unwrap();
    assert_eq!(auto.player.closes.len(), 2);
    assert!(auto.player.closes.iter().all(|(_, url)| url.ends_with("/c")));
    assert_eq!(auto.player.starts.len(), 6);
    assert!(auto.player.starts[4..].iter().all(|(_, _, url)| url.ends_with("/a")));
    assert_eq!(auto.running[&1].len(), 4);
}

#[test]
fn a_third_twitch_pick_replaces_the_focused_slot_and_keeps_the_auto_companion() {
    for previous in ["a", "b"] {
        let mut auto = Auto::new(Fake::default());
        let mut a = snapshot(1);
        auto.reconcile(1, Some(&a), 1).unwrap();
        auto.reconcile(2, Some(&snapshot(2)), 1).unwrap();
        let old = (1, format!("https://www.twitch.tv/{previous}"));
        auto.player.focus = Some(old.clone());
        let manual = Channel { platform: Platform::Twitch, url: "https://www.twitch.tv/c".into() };
        auto.prepare_manual(1, Some(&a.current), &manual).unwrap();
        a.manual = Some(manual);
        for now in 2..5 { auto.reconcile(1, Some(&a), now).unwrap(); }
        assert_eq!(auto.player.closes, [old]);
        assert_eq!(auto.player.starts.len(), 8);
        assert_eq!(auto.running[&1].len(), 3);
        assert_eq!(auto.running[&2].len(), 4);
    }
}

#[test]
fn manual_admission_releases_only_needed_provider_slots_and_reconciles_stably() {
    let mut auto = Auto::new(Fake::default());
    let mut a = snapshot(1);
    let b = snapshot(2);
    auto.reconcile(1, Some(&a), 1).unwrap();
    auto.reconcile(2, Some(&b), 1).unwrap();
    let starts = auto.player.starts.len();
    let manual = Channel { platform: Platform::Twitch, url: "https://www.twitch.tv/c".into() };

    auto.prepare_manual(1, Some(&a.current), &manual).unwrap();
    assert_eq!(auto.running[&1].len(), 3);
    assert_eq!(auto.running[&2].len(), 4);
    assert_eq!(auto.player.closes, [(1, "https://www.twitch.tv/b".into())]);
    a.manual = Some(manual);
    auto.reconcile(1, Some(&a), 2).unwrap();
    assert_eq!(auto.player.starts.len(), starts, "reserved manual slot must not refill");
    assert_eq!(auto.running[&1].len(), 3);
    assert_eq!(auto.running[&2].len(), 4);

    let duplicate = a.channels[0].clone();
    auto.prepare_manual(1, Some(&a.current), &duplicate).unwrap();
    assert_eq!(auto.player.closes.last().unwrap(), &(1, duplicate.url.clone()));
    a.manual = Some(duplicate);
    auto.reconcile(1, Some(&a), 3).unwrap();
    assert_eq!(auto.player.starts.len(), starts + 1, "the released Auto slot may fill with the next eligible channel");
    assert_eq!(auto.running[&1].len(), 3);
    assert_eq!(auto.running[&2].len(), 4);
    assert!(auto.running[&1].iter().all(|running| running.channel.url != "https://www.twitch.tv/a"));
}

#[test]
fn manual_admission_fails_closed_on_uncertain_scope_or_close() {
    let mut auto = Auto::new(Fake::default());
    let a = snapshot(1);
    auto.reconcile(1, Some(&a), 1).unwrap();
    let channel = a.channels[0].clone();
    let starts = auto.player.starts.len();
    let closes = auto.player.closes.len();
    let mut stale = a.current.clone();
    stale.document_token = "new-doc".into();
    assert_eq!(auto.prepare_manual(1, Some(&stale), &channel), Err(AutoError::Scope));
    assert_eq!(auto.player.starts.len(), starts);
    assert_eq!(auto.player.closes.len(), closes);
    assert_eq!(auto.running[&1].len(), 4);

    auto.player.fail_close = true;
    assert_eq!(auto.prepare_manual(1, Some(&a.current), &channel), Err(AutoError::Close("close")));
    assert_eq!(auto.player.starts.len(), starts);
    assert_eq!(auto.running[&1].len(), 4, "uncertain close remains tracked");
}

#[test]
fn destinations_use_provider_and_validated_channel() {
    let expected = [
        (Platform::Twitch, "https://www.twitch.tv/alpha", "https://www.twitch.tv/alpha", "twitch/alpha"),
        (Platform::Kick, "https://kick.com/alpha", "https://kick.com/alpha", "kick/alpha"),
        (Platform::Twitch, "https://www.twitch.tv/beta", "https://www.twitch.tv/beta", "twitch/beta"),
        (Platform::Kick, "https://kick.com/beta", "https://kick.com/beta", "kick/beta"),
    ];
    let mut destinations = std::collections::BTreeSet::new();
    for (platform, url, official, fixture_id) in expected {
        let channel = Channel { platform, url: url.into() };
        let destination = channel.destination().expect("validated channel destination");
        assert_eq!(destination.url(), official);
        assert_eq!(destination.fixture_stream_id(), fixture_id);
        assert!(destinations.insert(destination.url()));
    }
    assert_eq!(destinations.len(), 4);
    assert!(Channel { platform: Platform::Twitch, url: "https://kick.com/alpha".into() }.destination().is_none());
    assert!(Channel { platform: Platform::Twitch, url: "https://www.twitch.tv/Alpha".into() }.destination().is_none());
    assert!(Channel { platform: Platform::Twitch, url: "https://www.twitch.tv.evil/alpha".into() }.destination().is_none());
    assert!(Channel { platform: Platform::Kick, url: "https://kick.com/Alpha".into() }.destination().is_none());
}

#[test]
fn one_twitch_slot_is_reserved_before_a_manual_mount(){
    let mut s=snapshot(1);
    let mut auto=Auto::new(Fake{twitch_limit:Some(1),..Fake::default()});
    auto.reconcile(1,Some(&s),1).unwrap();
    assert_eq!(auto.player.starts.len(),3);
    let chosen=s.channels[2].clone();
    auto.prepare_manual(1,Some(&s.current),&chosen).unwrap();
    assert_eq!(auto.player.closes,vec![(1,s.channels[0].url.clone())]);
    s.manual=Some(chosen);
    auto.reconcile(1,Some(&s),2).unwrap();
    assert_eq!(auto.player.starts.len(),3);
    s.manual=None;
    auto.reconcile(1,Some(&s),3).unwrap();
    assert_eq!(auto.player.starts.len(),4);
}

#[test]
fn twitch_uses_only_verified_slot_owner_and_current_online_channels() {
    #[derive(Default)]
    struct Profiles { starts: Vec<TwitchOwner>, stops: usize }
    impl Player<TwitchOwner> for Profiles {
        type Handle = ();
        type Error = ();
        fn start(&mut self, owner: &TwitchOwner, channel: &Channel) -> Result<(), StartError<()>> {
            assert_eq!(channel.platform, Platform::Twitch);
            self.starts.push(owner.clone());
            Ok(())
        }
        fn close(&mut self, _: &mut ()) -> Result<(), ()> {
            self.stops += 1;
            Ok(())
        }
    }

    let mut auto = Auto::new(Profiles::default());
    let mut owner = TwitchOwner { account: 1, viewer: "viewer_a".into(), generation: 1 };
    let channels = [Channel { platform: Platform::Twitch, url: "https://www.twitch.tv/alpha".into() }];
    auto.reconcile_twitch(2, Some(&owner), &channels, None).unwrap();
    auto.reconcile_twitch(1, None, &channels, None).unwrap();
    auto.reconcile_twitch(1, Some(&owner), &[], None).unwrap();
    assert!(auto.player.starts.is_empty());
    auto.reconcile_twitch(1, Some(&owner), &channels, None).unwrap();
    auto.reconcile_twitch(1, Some(&owner), &channels, None).unwrap();
    assert_eq!(auto.player.starts, [owner.clone()]);
    assert_eq!(auto.player.stops, 0);

    owner.generation += 1;
    auto.reconcile_twitch(1, Some(&owner), &channels, None).unwrap();
    assert_eq!(auto.player.stops, 1);
    owner.viewer = "viewer_b".into();
    auto.reconcile_twitch(1, Some(&owner), &channels, None).unwrap();
    assert_eq!(auto.player.stops, 2);
    auto.reconcile_twitch(1, Some(&owner), &[], None).unwrap();
    assert_eq!(auto.player.stops, 3);
    auto.reconcile_twitch(1, Some(&owner), &channels, None).unwrap();
    auto.reconcile_twitch(1, None, &channels, None).unwrap();
    assert_eq!(auto.player.stops, 4);
    assert_eq!(auto.player.starts.len(), 4);
}
