// Idleterino d98ba6bb platforms/twitch.js:245–318,524–598 and installed 0.3.90:685–828.
// The current PokéAFK catalogue sells +10% Drop, XP and Capture, not PokeIdle's +15% offers.
use super::{
    program::{HOURS, Kind, Offer},
    *,
};
use crate::chrome_lives_auto::TwitchOwner;
use std::{collections::BTreeSet, time::Duration};
use webkit6::{WebView, prelude::*};

pub(super) const WORLD: Option<&str> = Some("pokehub-twitch-store");
pub(super) const SCRIPT: &str = include_str!("lives_twitch_store.js");

impl Offer {
    pub(super) fn valid(&self) -> bool {
        let kind = self.package.kind;
        let hours = self.package.hours;
        (1..=999_999_999).contains(&self.cost)
            && HOURS.contains(&hours)
            && [
                kind.label(),
                if kind == Kind::Capture {
                    "Capture"
                } else {
                    kind.label()
                },
            ]
            .iter()
            .any(|label| {
                self.title
                    .eq_ignore_ascii_case(&format!("pokeAFK +10% {label} · {hours}h"))
            })
    }
}

pub(super) fn decode(raw: &str) -> Option<Vec<Offer>> {
    if raw.len() > 8192 {
        return None;
    }
    let offers: Vec<Offer> = serde_json::from_str(raw).ok()?;
    let mut seen = BTreeSet::new();
    (offers.len() <= 12
        && offers
            .iter()
            .all(|o| o.valid() && seen.insert((o.package.kind, o.package.hours))))
    .then_some(offers)
}

// Only disposable, single-destination readers can open the shop. Never disturb a visible chat.
pub(super) async fn list(view: &WebView, href: &str) -> Option<Vec<Offer>> {
    let same = || view.uri().as_deref() == Some(href) && !view.is_loading();
    let target = serde_json::to_string(href).ok()?;
    let mut step = "open";
    let mut previous = None;
    let poll = async {
        loop {
            gtk::glib::timeout_future(Duration::from_millis(350)).await;
            if !same() {
                if step != "open" {
                    return None;
                }
                continue;
            }
            let script = format!("({SCRIPT})({target},'{step}')");
            let response = view
                .evaluate_javascript_future(&script, WORLD, None)
                .await
                .ok()?;
            if !same() || !response.is_string() {
                return None;
            }
            let raw = response.to_str();
            match raw.as_str() {
                "#waiting" => {
                    previous = None;
                }
                "#opened" if step == "open" => step = "list",
                "#intro" if step == "list" => step = "ready",
                _ => {
                    let offers = decode(&raw)?;
                    if previous.as_ref() == Some(&offers) {
                        return Some(offers);
                    }
                    previous = Some(offers);
                }
            }
        }
    };
    gtk::glib::future_with_timeout(Duration::from_secs(12), poll)
        .await
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_partner_prices_do_not_reopen_chats_every_minute() {
        let at = Instant::now();
        let mut a = program::Account::default();
        let due = |a: &program::Account, minute: u64| a.quote_needed("alpha", at + Duration::from_secs(60 * minute), 1000);
        assert!(due(&a, 0));
        a.channels.entry("alpha".into()).or_default().shop_checked = Some(at);
        assert_eq!((1..=60).filter(|&m| due(&a, m)).count(), 0);
        a.saved.prefs.automatic = true;
        a.saved.prefs.enabled = [true, false, false];
        a.game_sample[0] = Some(990);
        a.game_until[0] = Some(1400);
        assert!(!due(&a, 16));
        a.game_until[0] = Some(1300);
        assert!(!due(&a, 1));
        assert!(due(&a, 16));
        a.channels.get_mut("alpha").unwrap().shop_checked = None;
        assert!(due(&a, 1));
    }

    #[test]
    fn official_shop_catalog_rejects_wrong_product_and_duplicate_prices_for_one_package() {
        let offer =
            r#"{"kind":"xp","hours":3,"title":"pokeAFK +10% XP · 3h","cost":800,"available":true}"#;
        let list = format!("[{offer}]");
        assert_eq!(decode(&list).unwrap()[0].cost, 800);
        assert_eq!(decode("[]"), Some(Vec::new()));
        for (a, b) in [
            ("800", "0"),
            ("800", "8.8"),
            ("XP", "Drop"),
            ("3h", "10h"),
            ("10%", "100%"),
            ("3h", "3h!"),
            ("pokeAFK", "outra loja"),
        ] {
            assert_eq!(decode(&list.replace(a, b)), None, "{b}");
        }
        assert!(decode(&format!("[{offer},{offer}]")).is_none());
    }
}

use crate::{chrome_lives_auto::Scope, chrome_restock::with_live_document};
use std::time::Instant;
use webkit6::NetworkSession;

#[derive(Clone)]
pub(super) struct Target {
    pub scope: Scope,
    pub owner: Rc<()>,
    pub account_file: PathBuf,
    pub session: NetworkSession,
    pub channel: Channel,
}

impl Target {
    pub(super) fn current(&self, page: &LivesPage) -> bool {
        let slot = self.scope.account;
        let Some(i) = slot.checked_sub(1).map(usize::from).filter(|i| *i < 4) else {
            return false;
        };
        let states = page.program.borrow();
        let a = &states[i];
        if !Rc::ptr_eq(&a.owner, &self.owner)
            || (a.generation != 0
                && !page
                    .twitch_owner(slot)
                    .is_some_and(|owner| a.matches_owner(&owner)))
            || a.file.as_ref() != Some(&self.account_file)
            || a.scope.as_ref() != Some(&self.scope)
            || !a.partners.contains(&self.channel.name)
            || a.saved.prefs.removed.contains(&self.channel.name)
            || self.channel.platform != Platform::Twitch
            || a.character != self.scope.character
            || a.session != self.scope.session
            || page.media_sessions.borrow()[i].as_ref() != Some(&self.session)
            || page
                .login_owner
                .get()
                .is_some_and(|(id, platform)| id == slot && platform == Platform::Twitch)
        {
            return false;
        }
        let manual = page.points_current(&self.scope, &self.session)
            && page.points.viewer.borrow().as_deref() == Some(&a.viewer);
        manual
            || page.current_auto_balance_scope(slot).is_some_and(|proof| {
                proof.character == self.scope.character
                    && proof.session == self.scope.session
                    && proof.href == self.scope.document_href
                    && proof.token == self.scope.document_token
            })
    }
    pub(super) fn checked<T>(&self, page: &LivesPage, action: impl FnOnce() -> T) -> Option<T> {
        if !self.current(page) {
            return None;
        }
        with_live_document(page.auto_dir.as_deref()?, &self.scope, action)
    }
}

#[derive(Clone)]
pub(super) struct TwitchTarget {
    account: u8,
    owner: Rc<()>,
    account_file: PathBuf,
    session: NetworkSession,
    channel: Channel,
    identity: TwitchOwner,
    game_key: String,
}

impl TwitchTarget {
    fn current(&self, page: &LivesPage) -> bool {
        let slot = self.account;
        let Some(i) = slot.checked_sub(1).map(usize::from).filter(|i| *i < 4) else {
            return false;
        };
        let Some(identity) = page.twitch_owner(slot) else {
            return false;
        };
        let states = page.program.borrow();
        let a = &states[i];
        identity == self.identity
            && a.matches_owner(&identity)
            && Rc::ptr_eq(&a.owner, &self.owner)
            && a.file.as_ref() == Some(&self.account_file)
            && a.saved.game_key.as_deref() == Some(self.game_key.as_str())
            && a.partners.contains(&self.channel.name)
            && !a.saved.prefs.removed.contains(&self.channel.name)
            && self.channel.platform == Platform::Twitch
            && page.media_sessions.borrow()[i].as_ref() == Some(&self.session)
            && !page
                .login_owner
                .get()
                .is_some_and(|(id, platform)| id == slot && platform == Platform::Twitch)
    }
}

#[derive(Clone)]
pub(super) enum RequestTarget {
    Game(Target),
    Twitch(TwitchTarget),
}

impl RequestTarget {
    pub(super) fn account(&self) -> u8 {
        match self {
            Self::Game(target) => target.scope.account,
            Self::Twitch(target) => target.account,
        }
    }

    pub(super) fn channel(&self) -> &Channel {
        match self {
            Self::Game(target) => &target.channel,
            Self::Twitch(target) => &target.channel,
        }
    }

    pub(super) fn session(&self) -> &NetworkSession {
        match self {
            Self::Game(target) => &target.session,
            Self::Twitch(target) => &target.session,
        }
    }

    pub(super) fn game_scope(&self) -> Option<&Scope> {
        match self {
            Self::Game(target) => Some(&target.scope),
            Self::Twitch(_) => None,
        }
    }

    pub(super) fn is_twitch_only(&self) -> bool {
        matches!(self, Self::Twitch(_))
    }

    pub(super) fn current(&self, page: &LivesPage) -> bool {
        match self {
            Self::Game(target) => target.current(page),
            Self::Twitch(target) => target.current(page),
        }
    }

    pub(super) fn checked<T>(&self, page: &LivesPage, action: impl FnOnce() -> T) -> Option<T> {
        match self {
            Self::Game(target) => target.checked(page, action),
            Self::Twitch(target) => target.current(page).then(action),
        }
    }
}

impl program::Account {
    // Initial quotes and explicit refreshes run once. While idle the last quotes
    // are display-only. Renewals still require current prices and current funds.
    // Each selected package can take its first verified quote per partner.
    // A changed price never replaces a previously recorded quote.
    pub(super) fn accept_first_quotes(&mut self, now: Instant) {
        let prefs = &self.saved.prefs;
        if !prefs.automatic || self.write_failed || self.saved.ledger.pending.is_some() {
            return;
        }
        let quotes: Vec<_> = self
            .all_offers(now)
            .into_iter()
            .filter(|p| {
                let i = p.offer.package.kind as usize;
                prefs.enabled[i]
                    && prefs.hours[i] == p.offer.package.hours
                    && !prefs.excluded.contains(&p.slug)
                    && !prefs.removed.contains(&p.slug)
                    && !prefs.authorized.iter().any(|q| {
                        q.slug == p.slug && q.offer.package == p.offer.package
                    })
            })
            .collect();
        if quotes.is_empty() { return; }
        let saved = prefs.clone();
        for quote in quotes {
            self.saved.prefs.awaiting_price[quote.offer.package.kind as usize] = false;
            self.saved.prefs.authorized.push(quote);
        }
        if self.saved.prefs.valid() && self.save() {
            self.revision = self.revision.wrapping_add(1);
        } else {
            self.saved.prefs = saved;
        }
    }

    fn quote_needed(&self, slug: &str, now: Instant, t: u64) -> bool {
        let Some(live) = self.channels.get(slug) else { return true };
        let Some(last) = live.shop_checked else { return true };
        let age = now.saturating_duration_since(last);
        let prefs = &self.saved.prefs;
        if age < Duration::from_secs(120) || !prefs.automatic || self.write_failed
            || self.saved.ledger.pending.is_some() || prefs.excluded.contains(slug)
            || self.failed_shops.get(slug).is_some_and(|until| *until > now)
        {
            return false;
        }
        program::KINDS.into_iter().any(|kind| {
            prefs.enabled[kind as usize] && self.ends(kind,t).is_none_or(|end| end <= t.saturating_add(300))
                && (age >= Duration::from_secs(900) || live.offers.iter().any(|o| {
                    o.package.kind == kind && o.available && live.balance.is_some_and(|n| n >= o.cost)
                }))
        })
    }

    pub(super) fn reset_game_scope(&mut self, scope: Option<Scope>) {
        let keep_clock = scope.is_none() && self.generation != 0 && !self.character.is_empty()
            && self.scope.as_ref().is_some_and(|prior| prior.character == self.character);
        self.scope = scope;
        self.owner = Rc::new(());
        self.scoped_since = rewards::now();
        if !keep_clock {
            self.game_until = [None; 3];
            self.game_sample = [None; 3];
        }
        self.outside.clear();
        self.warned = [None; 3];
        for live in self.channels.values_mut() {
            live.offers.clear();
            live.price_change = None;
            live.offers_at = None;
            live.shop_checked = None;
            if self.generation == 0 {
                live.balance_at = None;
                live.points_disabled = false;
                live.tier = 0;
            }
        }
    }
}

impl LivesPage {
    pub(crate) fn sync_twitch_candidates(&self, slot: u8, urls: &[String]) {
        let Some(owner) = self.twitch_owner(slot) else {
            return;
        };
        let states = self.program.borrow();
        let a = &states[usize::from(slot - 1)];
        // A read-only discovery result must never expand a game-authorized shop list.
        if !a.matches_owner(&owner) || a.scope.is_some() {
            return;
        }
        drop(states);
        self.update_twitch_partners(slot, None, urls);
    }

    pub(crate) fn twitch_partners(&self, slot: u8, current: Option<(Scope, &[String])>) {
        let owner = self.twitch_owner(slot);
        if let Some((scope, _)) = &current
            && scope.account == slot
            && let Some(owner) = &owner
        {
            self.bind_program(slot, &scope.character, &scope.session, &owner.viewer);
        }
        if let Some((scope, urls)) = current {
            self.update_twitch_partners(slot, Some(scope), urls);
        } else if owner.is_some() {
            self.update_twitch_partners(slot, None, &self.twitch_candidates(slot));
        } else {
            self.update_twitch_partners(slot, None, &[]);
        }
    }

    fn update_twitch_partners(&self, slot: u8, scope: Option<Scope>, urls: &[String]) {
        let mut states = self.program.borrow_mut();
        let Some(a) = slot
            .checked_sub(1)
            .and_then(|n| states.get_mut(usize::from(n)))
        else {
            return;
        };
        let verified = self
            .twitch_owner(slot)
            .is_some_and(|owner| a.matches_owner(&owner));
        let scoped = scope.as_ref().is_some_and(|s| {
            a.file.is_some()
                && s.account == slot
                && !s.character.is_empty()
                && !s.session.is_empty()
                && a.character == s.character
                && a.session == s.session
                && (a.generation == 0 || verified)
        });
        let urls = if scoped || (scope.is_none() && verified) {
            urls
        } else {
            &[]
        };
        let scope = scope.filter(|_| scoped);
        let scope_changed = a.scope != scope;
        if scope_changed {
            a.reset_game_scope(scope);
        }
        let partners: BTreeSet<_> = urls
            .iter()
            .filter_map(|url| {
                Channel::link(url).filter(|c| c.platform == Platform::Twitch && c.url() == *url)
            })
            .map(|c| c.name)
            .filter(|name| !a.saved.prefs.removed.contains(name))
            .collect();
        if !a.partners.is_subset(&partners) {
            a.outside.retain(|change| partners.contains(&change.slug));
            // An older callback is not current if a channel left and came back.
            a.owner = Rc::new(());
            for slug in a.partners.difference(&partners) {
                if let Some(live) = a.channels.get_mut(slug) {
                    live.offers.clear();
                    live.price_change = None;
                    live.offers_at = None;
                    live.shop_checked = None;
                    if !verified {
                        live.balance_at = None;
                        live.tier = 0;
                        live.points_disabled = false;
                    }
                }
            }
        }
        let refresh = (scope_changed || a.partners != partners)
            && slot == self.account.get()
            && !a.notices.is_empty();
        // Compare two complete lists from the same account and game document, even outside Lives.
        let online = if !scope_changed && !a.saved.prefs.favorites.is_empty() {
            partners
                .difference(&a.partners)
                .filter(|name| a.saved.prefs.favorites.contains(*name))
                .cloned()
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        a.partners = partners;
        drop(states);
        if refresh {
            self.refresh_twitch_feed();
        }
        for name in online {
            self.twitch_alert(slot, &name, "Favorito ao vivo", Some(options::Jump::Chat));
        }
    }

    pub(super) fn store_target(&self, account: u8, slug: &str) -> Option<Target> {
        let i = usize::from(account.checked_sub(1)?);
        let states = self.program.borrow();
        let a = states.get(i)?;
        let target = Target {
            scope: a.scope.clone()?,
            owner: a.owner.clone(),
            account_file: a.file.clone()?,
            session: self.media_sessions.borrow().get(i)?.clone()?,
            channel: Channel::named(Platform::Twitch, slug)?,
        };
        target.current(self).then_some(target)
    }

    pub(super) fn store_twitch_reward_target(
        &self,
        account: u8,
        slug: &str,
    ) -> Option<TwitchTarget> {
        let i = usize::from(account.checked_sub(1)?);
        let identity = self.twitch_owner(account)?;
        let states = self.program.borrow();
        let a = states.get(i)?;
        let target = TwitchTarget {
            account,
            owner: a.owner.clone(),
            account_file: a.file.clone()?,
            session: self.media_sessions.borrow().get(i)?.clone()?,
            channel: Channel::named(Platform::Twitch, slug)?,
            identity,
            game_key: a.saved.game_key.as_deref()?.to_owned(),
        };
        (!target.game_key.is_empty() && target.current(self)).then_some(target)
    }

    pub(super) fn shop_running(&self) -> bool {
        self.store_task
            .borrow()
            .as_ref()
            .is_some_and(|t| !t.source().is_destroyed())
    }

    // Quotes use their own reader; a current request target is required to purchase.
    fn quote_current(
        &self,
        owner: &crate::chrome_lives_auto::TwitchOwner,
        session: &NetworkSession,
        epoch: &Rc<()>,
        slug: &str,
    ) -> bool {
        let slot = owner.account;
        let i = usize::from(slot - 1);
        let states = self.program.borrow();
        let a = &states[i];
        self.twitch_owner(slot).as_ref() == Some(owner)
            && a.matches_owner(owner)
            && Rc::ptr_eq(&a.owner, epoch)
            && self.media_sessions.borrow()[i].as_ref() == Some(session)
            && self.login_owner.get() != Some((slot, Platform::Twitch))
            && a.partners.contains(slug)
            && !a.saved.prefs.removed.contains(slug)
    }

    pub(crate) fn refresh_twitch_shop(self: &Rc<Self>) {
        if self.shop_running()
            || self.rewards.busy.get()
            || !self.rewards.waiting.borrow().is_empty()
        {
            return;
        }
        let now = Instant::now();
        let t = rewards::now();
        let mut work = Vec::new();
        for (i, a) in self.program.borrow().iter().enumerate() {
            for slug in &a.partners {
                let last = a.channels.get(slug).and_then(|c| c.shop_checked);
                if !a.quote_needed(slug, now, t) {
                    continue;
                }
                work.push((last, i as u8 + 1, slug.clone()));
            }
        }
        work.sort_unstable();
        let Some((slot, owner, session, epoch, channel)) = work.into_iter().find_map(|(_, account, slug)| {
            let slot = usize::from(account - 1);
            let owner = self.twitch_owner(account)?;
            let session = self.media_sessions.borrow()[slot].clone()?;
            let epoch = self.program.borrow()[slot].owner.clone();
            let channel = Channel::named(Platform::Twitch, &slug)?;
            self.quote_current(&owner, &session, &epoch, &slug)
                .then_some((slot, owner, session, epoch, channel))
        }) else {
            return;
        };
        let uri = channel.direct_routes().chat;
        let reader = points::Reader::new(&session);
        reader.load(&uri);
        self.program.borrow_mut()[slot]
            .channels
            .entry(channel.name.clone())
            .or_default()
            .shop_checked = Some(now);
        let weak = Rc::downgrade(self);
        self.store_task
            .replace(Some(gtk::glib::spawn_future_local(async move {
                let Some(offers) = list(&reader.view, &uri).await else {
                    return;
                };
                let slug = &channel.name;
                let Some(page) = weak.upgrade() else { return };
                // Reuse this chat only when a pending renewal needs a fresh amount.
                let read = {
                    let states = page.program.borrow();
                    let a = &states[slot];
                    let t = rewards::now();
                    a.saved.prefs.automatic && !a.saved.prefs.excluded.contains(slug)
                        && a.channels.get(slug).is_some_and(|c| c.recent_balance(Instant::now()).is_none())
                        && offers.iter().any(|o| o.available && a.saved.prefs.enabled[o.package.kind as usize]
                            && a.ends(o.package.kind, t).is_none_or(|end| end <= t.saturating_add(300)))
                };
                let amount = if read && page.quote_current(&owner, &session, &epoch, slug) {
                    points::read(&reader.view, &uri).await
                } else { None };
                if reader.view.network_session().as_ref() != Some(&session)
                    || reader.view.is_loading()
                    || reader.view.uri().as_deref() != Some(&uri)
                    || !page.quote_current(&owner, &session, &epoch, slug)
                {
                    return;
                }
                if let Some(points::Reading::Amount(value, _)) = amount
                    && page.current_points_read(owner.account, slug, now)
                {
                    page.track_points(owner.account, slug, value);
                    if page.shown_account.get() == owner.account && page.account.get() == owner.account {
                        page.paint_saved_balance(&channel);
                    }
                }
                let change = page.program.borrow_mut()[slot]
                    .channels
                    .entry(slug.clone())
                    .or_default()
                    .replace_offers(offers, Instant::now());
                if !page.rewards_on_hold() && !page.rewards.busy.get() && page.rewards.waiting.borrow().is_empty() {
                    page.program.borrow_mut()[slot].accept_first_quotes(Instant::now());
                }
                if let Some(text) = change {
                    page.twitch_alert(
                        owner.account,
                        slug,
                        &format!("Novo preço · {text}"),
                        Some(options::Jump::Store),
                    );
                }
                if page.shown_account.get() == owner.account {
                    page.update_twitch_detail(slug);
                }
            })));
    }
}
