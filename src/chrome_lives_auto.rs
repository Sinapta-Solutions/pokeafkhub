//! The caller must re-read the persisted preference and current bridge status
//! for each account before each reconciliation; a catalog is scoped to that status.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StartError<E> {
    LocalNoEffect(E),
    Unavailable(E),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AutoError<E> {
    LocalNoEffect(E),
    Unavailable(E),
    Close(E),
    Scope,
}

impl<E: fmt::Display> fmt::Display for AutoError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LocalNoEffect(error) => write!(f, "local player start had no effect: {error}"),
            Self::Unavailable(error) => write!(f, "player start unavailable: {error}"),
            Self::Close(error) => write!(f, "player close failed: {error}"),
            Self::Scope => f.write_str("manual player scope is uncertain"),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for AutoError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::LocalNoEffect(error) | Self::Unavailable(error) | Self::Close(error) => Some(error),
            Self::Scope => None,
        }
    }
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Destination<'a> {
    Twitch(&'a str),
    Kick(&'a str),
}

impl Destination<'_> {
    pub(crate) fn url(self) -> String {
        match self {
            Self::Twitch(slug) => format!("https://www.twitch.tv/{slug}"),
            Self::Kick(slug) => format!("https://kick.com/{slug}"),
        }
    }

    #[cfg(test)]
    pub(crate) fn fixture_stream_id(self) -> String {
        match self {
            Self::Twitch(slug) => format!("twitch/{slug}"),
            Self::Kick(slug) => format!("kick/{slug}"),
        }
    }
}

impl Channel {
    pub(crate) fn destination(&self) -> Option<Destination<'_>> {
        let prefix = match self.platform {
            Platform::Twitch => "https://www.twitch.tv/",
            Platform::Kick => "https://kick.com/",
        };
        let slug = self.url.strip_prefix(prefix)?;
        if slug.is_empty()
            || slug.len() > 25
            || !slug.bytes().all(|c| {
                c.is_ascii_lowercase()
                    || c.is_ascii_digit()
                    || c == b'_'
                    || (self.platform == Platform::Kick && c == b'-')
            })
        {
            return None;
        }
        Some(match self.platform {
            Platform::Twitch => Destination::Twitch(slug),
            Platform::Kick => Destination::Kick(slug),
        })
    }
}

#[derive(Clone)]
pub(crate) struct SessionConfirmation {
    pub scope: Scope,
    pub platform: Platform,
    pub valid_until: u64,
}

// Inputs must come from the existing validated discovery result and preference reader,
// not from the visible selection or untrusted UI. Deadlines use the same clock as `now`.
#[derive(Clone)]
pub(crate) struct Snapshot {
    pub current: Scope,
    pub catalog_scope: Scope,
    pub preference_enabled: bool,
    pub twitch_catalog_valid_until: Option<u64>,
    pub kick_catalog_valid_until: Option<u64>,
    pub twitch_session: Option<SessionConfirmation>,
    pub kick_session: Option<SessionConfirmation>,
    pub channels: Vec<Channel>,
    pub manual: Option<Channel>,
}

pub(crate) trait Player {
    type Handle;
    type Error;
    // Start errors guarantee that no player remains alive; only LocalNoEffect may be skipped.
    fn start(&mut self, scope: &Scope, channel: &Channel) -> Result<Self::Handle, StartError<Self::Error>>;
    fn twitch_limit(&self, _scope:&Scope) -> usize { 2 }
    fn twitch_plan(&self, _scope:&Scope, _eligible:&BTreeSet<&Channel>, _running:&BTreeSet<&Channel>, _manual:bool) -> Option<BTreeSet<Channel>> { None }
    fn failed(&self, _: &Self::Handle) -> bool { false }
    fn focused(&self, _: &Self::Handle) -> bool { false }
    fn can_focus(&self, _: &Self::Handle) -> bool { false }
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
    channel.destination().is_some()
}

impl<P: Player> Auto<P> {
    pub(crate) fn new(player: P) -> Self {
        Self {
            player,
            running: BTreeMap::new(),
        }
    }

    // Release only this account/provider's owned views before the manual player is mounted.
    pub(crate) fn prepare_manual(
        &mut self,
        account: u8,
        scope: Option<&Scope>,
        channel: &Channel,
    ) -> Result<(), AutoError<P::Error>> {
        let Some(running) = self.running.get_mut(&account) else { return Ok(()) };
        if !valid_channel(channel) { return Err(AutoError::Scope); }
        let Some(scope) = scope.filter(|scope| scope.account == account && valid_scope(scope)) else {
            if running.iter().any(|r| r.closing || r.channel.platform == channel.platform) {
                return Err(AutoError::Scope);
            }
            return Ok(());
        };
        if running.iter().any(|r| r.closing || &r.scope != scope) {
            return Err(AutoError::Scope);
        }
        let limit = if channel.platform == Platform::Twitch { self.player.twitch_limit(scope).clamp(1,2) } else { 2 };
        loop {
            let same_platform: Vec<_> = running.iter().enumerate()
                .filter(|(_, r)| &r.scope == scope && r.channel.platform == channel.platform)
                .map(|(i, _)| i).collect();
            let matching = same_platform.iter().copied().find(|&i| running[i].channel == *channel);
            if matching.is_some_and(|i| self.player.can_focus(&running[i].handle)) {
                return Ok(());
            }
            // Changing the focused Twitch channel must leave its Auto companion running.
            let close = matching.or_else(|| {
                if same_platform.len() < limit { return None; }
                if channel.platform == Platform::Twitch
                    && let Some(i) = same_platform.iter().copied().find(|&i| self.player.focused(&running[i].handle))
                {
                    return Some(i);
                }
                same_platform.last().copied()
            });
            let Some(index) = close else { break };
            running[index].closing = true;
            match self.player.close(&mut running[index].handle) {
                Ok(()) => { running.remove(index); }
                Err(error) => return Err(AutoError::Close(error)),
            }
        }
        Ok(())
    }

    // Reconcile only the requested account. None means disconnected or unavailable.
    // Stop errors are returned and suppress new starts until all obsolete handles close.
    pub(crate) fn reconcile(
        &mut self,
        account: u8,
        snapshot: Option<&Snapshot>,
        now: u64,
    ) -> Result<(), AutoError<P::Error>> {
        let desired = snapshot.filter(|s| {
            s.current.account == account
                && valid_scope(&s.current)
                && s.current == s.catalog_scope
                && s.preference_enabled
                && s.channels.len() <= 128
                && s.channels.iter().all(valid_channel)
                && s.manual.as_ref().is_none_or(valid_channel)
        });
        let running = self.running.entry(account).or_default();
        let mut chosen = BTreeSet::new();
        if let Some(s) = desired {
            for platform in [Platform::Twitch, Platform::Kick] {
                let (session, catalog_until) = match platform {
                    Platform::Twitch => (&s.twitch_session, s.twitch_catalog_valid_until),
                    Platform::Kick => (&s.kick_session, s.kick_catalog_valid_until),
                };
                if catalog_until.is_some_and(|deadline| deadline > now)
                    && session.as_ref().is_some_and(|session| {
                        session.platform == platform
                            && session.scope == s.current
                            && session.valid_until > now
                    })
                {
                    let manual = s.manual.as_ref().filter(|c| c.platform == platform);
                    let max = if platform == Platform::Twitch { self.player.twitch_limit(&s.current).clamp(1,2) } else { 2 };
                    let limit = max - usize::from(manual.is_some());
                    // An existing Auto player can also be the focused video. It occupies one slot.
                    if let Some(channel) = manual.filter(|c| s.channels.contains(c))
                        && running.iter().any(|r| r.scope == s.current && r.channel == *channel
                            && !r.closing && !self.player.failed(&r.handle) && self.player.can_focus(&r.handle))
                    {
                        chosen.insert(channel.clone());
                    }
                    let mut eligible: BTreeSet<_> = s.channels
                        .iter()
                        .filter(|c| c.platform == platform && manual != Some(*c))
                        .collect();
                    if platform == Platform::Twitch {
                        let active = running.iter().filter(|r| !r.closing && r.scope==s.current && eligible.contains(&r.channel))
                            .map(|r|&r.channel).collect();
                        if let Some(plan) = self.player.twitch_plan(&s.current,&eligible,&active,manual.is_some()) {
                            chosen.extend(plan.into_iter().filter(|c| eligible.contains(c)).take(limit));
                            continue;
                        }
                    }
                    let kept: BTreeSet<_> = running
                        .iter()
                        .filter(|r| !r.closing && r.scope == s.current)
                        .filter_map(|r| eligible.take(&r.channel))
                        .take(limit)
                        .collect();
                    let vacancies = limit - kept.len();
                    chosen.extend(kept.into_iter().chain(eligible.into_iter().take(vacancies)).cloned());
                }
            }
        }
        let mut first_error = None;
        let mut i = 0;
        while i < running.len() {
            let keep = !running[i].closing
                && !self.player.failed(&running[i].handle)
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
                        first_error = Some(AutoError::Close(error));
                    }
                    i += 1;
                }
            }
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        if let Some(s) = desired {
            let mut first_start_error = None;
            for channel in chosen {
                if !running.iter().any(|r| r.channel == channel) {
                    match self.player.start(&s.current, &channel) {
                        Ok(handle) => running.push(Running {
                            scope: s.current.clone(),
                            channel,
                            handle,
                            closing: false,
                        }),
                        Err(StartError::LocalNoEffect(error)) => {
                            if first_start_error.is_none() {
                                first_start_error = Some(AutoError::LocalNoEffect(error));
                            }
                        }
                        Err(StartError::Unavailable(error)) => return Err(AutoError::Unavailable(error)),
                    }
                }
            }
            if let Some(error) = first_start_error {
                return Err(error);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "chrome_lives_auto_tests.rs"]
mod tests;
