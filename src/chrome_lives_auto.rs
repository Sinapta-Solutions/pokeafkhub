//! Integration seam only: no real player or scheduler is connected here.
//! The caller must re-read the existing persisted preference and current bridge status
//! for each account before each reconciliation; a catalog is scoped to that status.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Scope {
    pub account: u8,
    pub character: String,
    pub session: String,
    pub document_href: String,
    pub document_token: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Platform {
    Twitch,
    Kick,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Channel {
    pub platform: Platform,
    pub url: String,
}

// Inputs must come from the existing validated discovery result and preference reader,
// not from the visible selection or untrusted UI. Deadlines use the same clock as `now`.
pub(crate) struct Snapshot {
    pub current: Scope,
    pub catalog_scope: Scope,
    pub preference_enabled: bool,
    pub bridge_valid_until: u64,
    pub catalog_valid_until: u64,
    pub complete: bool,
    pub twitch_supported: bool,
    pub kick_supported: bool,
    pub channels: Vec<Channel>,
}

pub(crate) trait Player {
    type Handle;
    type Error;
    // An error must guarantee that no player remains alive.
    fn start(&mut self, scope: &Scope, channel: &Channel) -> Result<Self::Handle, Self::Error>;
    // An error means the handle may still be alive; it must remain tracked and retried.
    fn close(&mut self, handle: &mut Self::Handle) -> Result<(), Self::Error>;
}

struct Running<H> {
    scope: Scope,
    channel: Channel,
    handle: H,
    closing: bool,
}

pub(crate) struct Auto<P: Player> {
    pub(crate) player: P,
    running: BTreeMap<u8, Vec<Running<P::Handle>>>,
}

fn valid_scope(scope: &Scope) -> bool {
    (1..=4).contains(&scope.account)
        && !scope.character.is_empty()
        && scope.character.chars().count() <= 80
        && !scope.character.chars().any(char::is_control)
        && !scope.session.is_empty()
        && scope.session.len() <= 128
        && scope.document_href.len() <= 2048
        && scope.document_href.starts_with("https://pokeafk.io/")
        && !scope.document_href.contains(['@', '\n'])
        && !scope.document_token.is_empty()
        && scope.document_token.len() <= 128
        && scope
            .document_token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

fn valid_channel(channel: &Channel) -> bool {
    let prefix = match channel.platform {
        Platform::Twitch => "https://www.twitch.tv/",
        Platform::Kick => "https://kick.com/",
    };
    channel.url.strip_prefix(prefix).is_some_and(|slug| {
        !slug.is_empty()
            && slug.len() <= 25
            && slug.bytes().all(|c| {
                c.is_ascii_lowercase()
                    || c.is_ascii_digit()
                    || c == b'_'
                    || (channel.platform == Platform::Kick && c == b'-')
            })
    })
}

impl<P: Player> Auto<P> {
    pub(crate) fn new(player: P) -> Self {
        Self {
            player,
            running: BTreeMap::new(),
        }
    }

    // Reconcile only the requested account. None means disconnected or unavailable.
    // Stop errors are returned and suppress new starts until all obsolete handles close.
    pub(crate) fn reconcile(
        &mut self,
        account: u8,
        snapshot: Option<&Snapshot>,
        now: u64,
    ) -> Result<(), P::Error> {
        let desired = snapshot.filter(|s| {
            s.current.account == account
                && valid_scope(&s.current)
                && s.current == s.catalog_scope
                && s.preference_enabled
                && s.complete
                && s.bridge_valid_until > now
                && s.catalog_valid_until > now
                && s.channels.len() <= 128
                && s.channels.iter().all(valid_channel)
        });
        let mut chosen = BTreeSet::new();
        if let Some(s) = desired {
            for platform in [Platform::Twitch, Platform::Kick] {
                let supported = match platform {
                    Platform::Twitch => s.twitch_supported,
                    Platform::Kick => s.kick_supported,
                };
                if supported {
                    chosen.extend(
                        s.channels
                            .iter()
                            .filter(|c| c.platform == platform)
                            .collect::<BTreeSet<_>>()
                            .into_iter()
                            .take(2)
                            .cloned(),
                    );
                }
            }
        }
        let running = self.running.entry(account).or_default();
        let mut first_error = None;
        let mut i = 0;
        while i < running.len() {
            let keep = !running[i].closing
                && desired.is_some_and(|s| {
                    s.current == running[i].scope && chosen.contains(&running[i].channel)
                });
            if keep {
                i += 1;
                continue;
            }
            running[i].closing = true;
            match self.player.close(&mut running[i].handle) {
                Ok(()) => {
                    running.remove(i);
                }
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                    i += 1;
                }
            }
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        if let Some(s) = desired {
            for channel in chosen {
                if !running.iter().any(|r| r.channel == channel) {
                    let handle = self.player.start(&s.current, &channel)?;
                    running.push(Running {
                        scope: s.current.clone(),
                        channel,
                        handle,
                        closing: false,
                    });
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "chrome_lives_auto_tests.rs"]
mod tests;
