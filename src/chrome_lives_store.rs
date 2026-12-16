// Idleterino d98ba6bb platforms/twitch.js:245–318,524–598 and installed 0.3.90:685–828.
// The current PokéAFK catalogue sells +10% Drop, XP and Capture, not PokeIdle's +15% offers.
use super::{
    program::{HOURS, Kind, Offer},
    *,
};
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

impl program::Account {
    pub(super) fn reset_game_scope(&mut self, scope: Option<Scope>) {
        self.scope = scope;
        self.owner = Rc::new(());
        self.scoped_since = rewards::now();
        self.game_until = [None; 3];
        self.game_sample = [None; 3];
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

    pub(super) fn shop_running(&self) -> bool {
        self.store_task
            .borrow()
            .as_ref()
            .is_some_and(|t| !t.source().is_destroyed())
    }

    // A quote uses its own chat reader. Only Target::checked can authorize a purchase.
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
        let mut work = Vec::new();
        for (i, a) in self.program.borrow().iter().enumerate() {
            for slug in &a.partners {
                let last = a.channels.get(slug).and_then(|c| c.shop_checked);
                if last.is_some_and(|seen| {
                    now.saturating_duration_since(seen) < Duration::from_secs(60)
                }) {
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
                let Some(page) = weak.upgrade() else { return };
                let slug = &channel.name;
                if reader.view.network_session().as_ref() != Some(&session)
                    || reader.view.is_loading()
                    || reader.view.uri().as_deref() != Some(&uri)
                    || !page.quote_current(&owner, &session, &epoch, slug)
                {
                    return;
                }
                let change = page.program.borrow_mut()[slot]
                    .channels
                    .entry(slug.clone())
                    .or_default()
                    .replace_offers(offers, Instant::now());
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
