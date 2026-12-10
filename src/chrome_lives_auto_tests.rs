use super::*;

#[derive(Default)]
struct Fake {
    starts: Vec<(u8, String, String)>,
    closes: Vec<(u8, String)>,
    fail_close: bool,
    fail_start: bool,
}
impl Player for Fake {
    type Handle = (u8, String);
    type Error = &'static str;
    fn start(&mut self, scope: &Scope, channel: &Channel) -> Result<Self::Handle, Self::Error> {
        if self.fail_start {
            return Err("start");
        }
        self.starts
            .push((scope.account, scope.session.clone(), channel.url.clone()));
        Ok((scope.account, channel.url.clone()))
    }
    fn close(&mut self, handle: &mut Self::Handle) -> Result<(), Self::Error> {
        if self.fail_close {
            return Err("close");
        }
        self.closes.push(handle.clone());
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
        catalog_scope: scope,
        preference_enabled: true,
        bridge_valid_until: 100,
        catalog_valid_until: 100,
        complete: true,
        twitch_supported: true,
        kick_supported: true,
        channels,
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
fn unavailable_or_stale_input_never_starts_and_only_stops_its_account() {
    let mut auto = Auto::new(Fake::default());
    let mut a = snapshot(1);
    let b = snapshot(2);
    a.preference_enabled = false;
    auto.reconcile(1, Some(&a), 1).unwrap();
    assert!(auto.player.starts.is_empty());
    a.preference_enabled = true;
    a.twitch_supported = false;
    a.kick_supported = false;
    auto.reconcile(1, Some(&a), 1).unwrap();
    assert!(auto.player.starts.is_empty());
    a.twitch_supported = true;
    a.kick_supported = true;
    auto.reconcile(1, Some(&a), 1).unwrap();
    auto.reconcile(2, Some(&b), 1).unwrap();
    auto.reconcile(1, Some(&a), 100).unwrap();
    assert!(auto.running[&1].is_empty());
    assert_eq!(auto.running[&2].len(), 4);
    auto.reconcile(1, None, 1).unwrap();
    assert_eq!(auto.player.starts.len(), 8);
}
#[test]
fn replaced_session_document_or_character_requires_matching_fresh_catalog() {
    let mut auto = Auto::new(Fake::default());
    let mut a = snapshot(1);
    auto.reconcile(1, Some(&a), 1).unwrap();
    a.current.session = "new-session".into();
    auto.reconcile(1, Some(&a), 2).unwrap();
    assert!(auto.running[&1].is_empty());
    assert_eq!(auto.player.starts.len(), 4);
    a.catalog_scope = a.current.clone();
    auto.reconcile(1, Some(&a), 3).unwrap();
    assert_eq!(auto.player.starts.len(), 8);
    a.current.document_token = "new-doc".into();
    auto.reconcile(1, Some(&a), 4).unwrap();
    assert!(auto.running[&1].is_empty());
    a.catalog_scope = a.current.clone();
    a.current.character = "other-trainer".into();
    auto.reconcile(1, Some(&a), 5).unwrap();
    assert!(auto.running[&1].is_empty());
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
    auto.player.fail_close = true;
    assert_eq!(auto.reconcile(1, Some(&a), 2), Err("close"));
    assert_eq!(auto.running[&1].len(), 4);
    assert_eq!(auto.running[&2].len(), 4);
    assert_eq!(auto.player.starts.len(), 8);
    // A change back to the old scope cannot cancel a close that already failed.
    let old = snapshot(1);
    assert_eq!(auto.reconcile(1, Some(&old), 2), Err("close"));
    auto.player.fail_close = false;
    auto.reconcile(1, Some(&a), 3).unwrap();
    assert_eq!(auto.player.starts.len(), 12);
    assert_eq!(auto.running[&2].len(), 4);
}
#[test]
fn incomplete_invalid_and_mismatched_catalogs_fail_closed() {
    let mut auto = Auto::new(Fake::default());
    let mut a = snapshot(1);
    a.complete = false;
    auto.reconcile(1, Some(&a), 1).unwrap();
    a.complete = true;
    a.catalog_scope.account = 2;
    auto.reconcile(1, Some(&a), 1).unwrap();
    a.catalog_scope = a.current.clone();
    a.channels[0].url = "https://twitch.tv.evil/a".into();
    auto.reconcile(1, Some(&a), 1).unwrap();
    a.channels[0].url = "https://www.twitch.tv/a".into();
    a.bridge_valid_until = 1;
    auto.reconcile(1, Some(&a), 1).unwrap();
    assert!(auto.player.starts.is_empty());
}
#[test]
fn failed_start_can_be_retried_and_restart_needs_fresh_inputs() {
    let mut auto = Auto::new(Fake {
        fail_start: true,
        ..Fake::default()
    });
    let a = snapshot(1);
    assert_eq!(auto.reconcile(1, Some(&a), 1), Err("start"));
    assert!(auto.running[&1].is_empty());
    auto.player.fail_start = false;
    auto.reconcile(1, Some(&a), 1).unwrap();
    assert_eq!(auto.running[&1].len(), 4);
    let mut restarted = Auto::new(Fake::default());
    restarted.reconcile(1, None, 1).unwrap();
    restarted.reconcile(1, Some(&a), 100).unwrap();
    assert!(restarted.player.starts.is_empty());
    restarted.reconcile(1, Some(&a), 1).unwrap();
    assert_eq!(restarted.player.starts.len(), 4);
}
