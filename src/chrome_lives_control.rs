// Called by the existing toolbar renewal tick. This queue is exclusive with the
// free-chest dispatcher. No Twitch login material or game commands pass through it.
use super::rewards::{Attempt, Purchase, Request, Resolution, now};
use super::{
    options::Profile,
    points::{Reader, Reading},
    program::{Account, KINDS, Kind, Live},
    store, *,
};
use crate::chrome_restock::{self, LiveHudState};
use std::time::{Duration, Instant};
use webkit6::{WebView, prelude::*};

const ACTION: &str = include_str!("lives_twitch_redeem.js");
const PROFILE: &str = "https://www.twitch.tv/settings/profile";

// Preserve the saved pause and active-operation gates after the host stops.
#[derive(serde::Deserialize)]
struct OfflineSafetyStatus {
    paused: bool,
    busy: bool,
}

fn duration(clock: &str) -> Option<u64> {
    let mut parts = clock.split(':');
    let mut field = || {
        let p = parts.next()?;
        (p.len() == 2 && p.bytes().all(|b| b.is_ascii_digit())).then(|| p.parse::<u64>().ok())?
    };
    let (h, m, s) = (field()?, field()?, field()?);
    let d = h * 3600 + m * 60 + s;
    (m < 60 && s < 60 && d <= 48 * 3600 && parts.next().is_none()).then_some(d)
}

impl Account {
    // Idleterino checkBonusEnding opens the shop of the richest eligible channel.
    pub(super) fn renewal_channel(&self, kind: Kind, now: Instant) -> Option<(&str, u64)> {
        self.partners
            .iter()
            .filter_map(|slug| {
                let live = self.channels.get(slug)?;
                let points = live.recent_balance(now)?;
                live.current_offers(now)
                    .iter()
                    .any(|o| o.available && o.package.kind == kind && o.cost <= points)
                    .then_some((slug.as_str(), points))
            })
            .max_by_key(|(_, points)| *points)
    }

    // Dashboard samples predate per-document receipts. A fresh visible boost
    // can postpone renewal. It cannot prove a redemption or authorize one.
    fn refresh_effects(&mut self, dir: &Path, slot: u8, time: u64) {
        let Some(data) = chrome_dashboard::read_telemetry(dir, slot)
            .ok()
            .flatten()
            .filter(|d| d.valid() && d.effects.len() == 5)
        else {
            return;
        };
        let Some(seen) = data.effects_at.filter(|&at| {
            at > self.scoped_since
                && at <= time
                && time - at < 600
                && self.game_sample.iter().flatten().all(|&old| at > old)
        }) else {
            return;
        };
        'kind: for kind in KINDS {
            let mut until = None;
            for boost in &data.boosts {
                let Some(name) = boost.label.trim().strip_prefix("Live: +10% ") else {
                    continue;
                };
                if !name.eq_ignore_ascii_case(kind.label())
                    && !(kind == Kind::Capture && name.eq_ignore_ascii_case("Capture"))
                {
                    continue;
                }
                // A partially rendered timer must not release a paid renewal.
                let Some(t) = duration(&boost.time) else {
                    continue 'kind;
                };
                until = Some(seen + t);
            }
            self.game_until[kind as usize] = until;
            self.game_sample[kind as usize] = Some(seen);
        }
        self.update_outside(seen);
    }
}

use crate::chrome_dashboard;

impl Request {
    fn i(&self) -> usize {
        usize::from(self.target.account() - 1)
    }

    fn allowed(&self, page: &LivesPage) -> bool {
        let Some(dir) = page.auto_dir.as_deref() else {
            return false;
        };
        let slot = self.target.account();
        let scope = self.target.game_scope();
        if page.bonus.busy.get()
            || self.queued.elapsed() > Duration::from_secs(120)
            || !self.target.current(page)
            || self.order.slug != self.target.channel().name
            || !matches!(
                dir.join("twitch-bonus/validation-only").try_exists(),
                Ok(false)
            )
        {
            return false;
        }
        let status = chrome_restock::load_lives_status(dir, slot);
        if let Some(scope) = scope {
            if !status.connected
                || status.paused
                || status.busy
                || status.failed
                || status.live.twitch != LiveHudState::Eligible
                || status.character.as_ref() != Some(&scope.character)
                || status.session.as_ref() != Some(&scope.session)
                || status.document_href.as_ref() != Some(&scope.document_href)
                || status.document_token.as_ref() != Some(&scope.document_token)
            {
                return false;
            }
        } else {
            let saved_status = std::fs::read(dir.join(format!("conta-{slot}-status.json")))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<OfflineSafetyStatus>(&bytes).ok());
            if !self.target.is_twitch_only()
                || status.connected
                || saved_status.as_ref().is_none_or(|saved| saved.paused || saved.busy)
            {
                return false;
            }
        }
        let states = page.program.borrow();
        let a = &states[self.i()];
        let at = Instant::now();
        let time = now();
        a.revision == self.revision
            && !a.write_failed
            && a.saved.ledger.pending.is_none()
            && a.can_pay(&self.order, at)
            && a.room(self.order.offer.package, time)
            && if let Some(profile) = &self.manual {
                scope.is_some()
                    && page.shown_account.get() == slot
                    && page.shown_twitch_profile().as_ref() == Some(profile)
            } else {
                scope.is_none_or(|scope| {
                    page.current_auto_balance_scope(slot).is_some_and(|proof| {
                        proof.character == scope.character
                            && proof.session == scope.session
                            && proof.href == scope.document_href
                            && proof.token == scope.document_token
                    })
                })
                    && page.twitch_auto_enabled(slot)
                    && a.next_auto(at, time).as_ref() == Some(&self.order)
            }
    }

    fn command(&self, phase: &str, nonce: &str) -> Option<String> {
        Some(format!(
            "globalThis.__hubRedeem({},{},'{}','{}')",
            serde_json::to_string(&self.target.channel().direct_routes().chat).ok()?,
            serde_json::to_string(&self.order.offer).ok()?,
            phase,
            nonce
        ))
    }

    async fn step(&self, view: &WebView, nonce: &str, phase: &str) -> Option<String> {
        let result = view
            .evaluate_javascript_future(&self.command(phase, nonce)?, store::WORLD, None)
            .await
            .ok()?;
        #[cfg(test)]
        if phase != "receipt" {
            eprintln!(
                "REWARD_STEP {phase} accepted={}",
                matches!(result.to_str().as_str(), "#detail" | "#ready")
            );
        }
        result.is_string().then(|| result.to_str().to_string())
    }

    async fn profile_valid(&self, page: &LivesPage) -> Option<()> {
        let reader = Reader::new(self.target.session());
        self.target.checked(page, || {
            #[cfg(test)]
            if let Some(html) = &page.profile_recheck_fixture.borrow()[self.i()] {
                reader.local(PROFILE, html);
                return;
            }
            reader.load(PROFILE);
        })?;
        let wait = async {
            loop {
                gtk::glib::timeout_future(Duration::from_millis(200)).await;
                if !self.allowed(page) {
                    return None;
                }
                if reader.view.uri().as_deref() != Some(PROFILE) || reader.view.is_loading() {
                    continue;
                }
                let raw = reader
                    .view
                    .evaluate_javascript_future(
                        crate::chrome_lives_media::TWITCH_PROFILE_IDENTITY,
                        Some("pokehub-reward-viewer"),
                        None,
                    )
                    .await
                    .ok()?;
                if !raw.is_string()
                    || reader.view.uri().as_deref() != Some(PROFILE)
                    || reader.view.is_loading()
                {
                    return None;
                }
                let value = raw.to_str().to_ascii_lowercase();
                if program::valid_slug(&value) {
                    return (value == page.program.borrow()[self.i()].viewer).then_some(());
                }
            }
        };
        gtk::glib::future_with_timeout(Duration::from_secs(10), wait)
            .await
            .ok()
            .flatten()
    }

    async fn execute(&self, page: &Rc<LivesPage>, stage: &Cell<&'static str>) -> Option<()> {
        if !self.allowed(page) {
            return None;
        }
        let reader = Reader::new(self.target.session());
        let uri = self.target.channel().direct_routes().chat;
        let (armed, accepted) = chat_redemption::shop_receipt(&reader.view, &self.order);
        // Keep the isolated world tied to this document across WebKit evaluations.
        reader
            .view
            .user_content_manager()?
            .add_script(&webkit6::UserScript::for_world(
                &format!("globalThis.__hubRedeem = ({ACTION});"),
                webkit6::UserContentInjectedFrames::TopFrame,
                webkit6::UserScriptInjectionTime::Start,
                store::WORLD?,
                &["https://www.twitch.tv/popout/*"],
                &[],
            ));
        self.target.checked(page, || {
            #[cfg(test)]
            if let Some(html) = page.rewards.sample.borrow().as_deref() {
                reader.local(&uri, html);
                return;
            }
            reader.load(&uri);
        })?;
        let view = &reader.view;
        stage.set("catálogo");
        let list = store::list(view, &uri).await?;
        let now_at = Instant::now();
        #[cfg(test)]
        eprintln!("REWARD_STEP shop verified {}", list.len());
        let current = Live {
            offers: list,
            offers_at: Some(now_at),
            ..Default::default()
        };
        stage.set("oferta ou autorização");
        if current.safe_offer(self.order.offer.package, now_at) != Some(&self.order.offer)
            || !self.allowed(page)
        {
            return None;
        }
        stage.set("abertura do pacote");
        let nonce = gtk::glib::uuid_string_random();
        if self.step(view, &nonce, "detail").await?.as_str() != "#detail" {
            return None;
        }
        stage.set("perfil");
        self.profile_valid(page).await?;
        #[cfg(test)]
        eprintln!("REWARD_STEP profile accepted");
        stage.set("botão de resgate");
        for _ in 0..16 {
            gtk::glib::timeout_future(Duration::from_millis(250)).await;
            match self.step(view, &nonce, "check").await?.as_str() {
                "#ready" => break,
                "#waiting" => continue,
                _ => return None,
            }
        }
        if self.step(view, &nonce, "check").await?.as_str() != "#ready" {
            return None;
        }
        stage.set("saldo antes do resgate");
        let Reading::Amount(before, _) = points::read(view, &uri).await? else {
            return None;
        };
        if before > 2_147_483_647
            || before < self.order.offer.cost
            || page.program.borrow()[self.i()]
                .channels
                .get(&self.order.slug)?
                .balance
                != Some(before)
        {
            return None;
        }
        #[cfg(test)]
        eprintln!("REWARD_STEP balance accepted");
        stage.set("autorização final");
        let attempt = Attempt {
            order: self.order.clone(),
            time: now(),
            before,
        };
        let script = self.command("send", &nonce)?;
        let response = Rc::new(RefCell::new(None));
        let result = response.clone();
        // Persist the pending receipt before scheduling the one allowed WebKit request.
        self.target.checked(page, || {
            if !self.allowed(page)
                || view.uri().as_deref() != Some(&uri)
                || view.is_loading()
                || view.network_session().as_ref() != Some(self.target.session())
            {
                return None;
            }
            let mut states = page.program.borrow_mut();
            let a = &mut states[self.i()];
            a.saved.ledger.pending = Some(attempt.clone());
            if !a.save() {
                a.saved.ledger.pending = None;
                return None;
            }
            drop(states);
            #[cfg(test)]
            page.rewards.sends.set(page.rewards.sends.get() + 1);
            armed.set(true);
            view.evaluate_javascript(
                &script,
                store::WORLD,
                None,
                gtk::gio::Cancellable::NONE,
                move |r| {
                    let answer = r
                        .ok()
                        .filter(|v| v.is_string())
                        .map(|v| v.to_str().to_string())
                        .unwrap_or_default();
                    result.replace(Some(answer));
                },
            );
            Some(())
        })??;
        let wait = async {
            stage.set("envio do pedido");
            let mut sent = false;
            loop {
                gtk::glib::timeout_future(Duration::from_millis(200)).await;
                if !self.target.current(page)
                    || view.is_loading()
                    || view.uri().as_deref() != Some(&uri)
                {
                    return None;
                }
                if !sent {
                    let Some(code) = response.take() else {
                        continue;
                    };
                    match code.as_str() {
                        "#sent" => sent = true,
                        "#blocked" | "#waiting" | "#document" | "#dialog" => {
                            // The exact script proved it returned before dispatch.
                            self.target.checked(page, || {
                                let mut states = page.program.borrow_mut();
                                let a = &mut states[self.i()];
                                a.resolve(&attempt, Resolution::NotSent);
                            })?;
                            return None;
                        }
                        _ => return None,
                    }
                }
                stage.set("recibo");
                if !accepted.get()
                    && self.step(view, &nonce, "receipt").await?.as_str() != "#receipt"
                {
                    continue;
                }
                stage.set("débito");
                let Reading::Amount(after, _) = points::read(view, &uri).await? else {
                    return None;
                };
                if before.checked_sub(after) != Some(self.order.offer.cost) {
                    continue;
                }
                #[cfg(test)]
                if page.rewards.repeat_chat_before_receipt.replace(false) {
                    page.track_points(self.target.account(), &self.order.slug, before);
                }
                self.target.checked(page, || {
                    let mut accounts = page.program.borrow_mut();
                    let a = &mut accounts[self.i()];
                    if a.saved.ledger.pending.as_ref() != Some(&attempt) {
                        return None;
                    }
                    // Repeated samples of the same balance do not supersede an exact receipt.
                    // Book it while the order is still pending, in the same durable write.
                    let slug = &self.order.slug;
                    let at = Instant::now();
                    if let Some(live) = a.channels.get_mut(slug)
                        && live.balance_at.is_some()
                        && live.balance.is_some_and(|n| n != before && n != after)
                    {
                        // Preserve a newer combined balance and reject earlier async reads.
                        live.balance_at = Some(at);
                    } else {
                        a.record(slug, after, at);
                    }
                    a.resolve(&attempt, Resolution::Receipt).then_some(())
                })??;
                if page.shown_account.get() == self.target.account()
                    && page.account.get() == self.target.account()
                {
                    page.paint_saved_balance(self.target.channel());
                    page.refresh_twitch_overview();
                }
                page.twitch_redemption_result(
                    self.target.account(),
                    &self.order.slug,
                    &format!(
                        "Resgate confirmado · {} h de {} · −{} pts",
                        self.order.offer.package.hours,
                        self.order.offer.package.kind.label(),
                        grouped_digits(self.order.offer.cost)
                    ),
                );
                return Some(());
            }
        };
        gtk::glib::future_with_timeout(Duration::from_secs(10), wait)
            .await
            .ok()
            .flatten()
    }
}

impl LivesPage {
    pub(super) fn submit_rewards(self: &Rc<Self>, key: &Profile, list: Vec<Purchase>) -> bool {
        if self.shown_twitch_profile().as_ref() != Some(key)
            || list.is_empty()
            || list.len() > 1200
            || self.rewards.busy.get()
            || !self.rewards.waiting.borrow().is_empty()
        {
            return false;
        }
        let states = self.program.borrow();
        let a = &states[self.account_index()];
        let mut items = vec![];
        let mut by_kind = [0u64; 3];
        for order in list {
            let Some(target) = self.store_target(key.account, &order.slug) else {
                return false;
            };
            let package = order.offer.package;
            let t = now();
            let extra = &mut by_kind[package.kind as usize];
            *extra += u64::from(package.hours) * 3600;
            if !order.valid()
                || a.ends(package.kind, t).unwrap_or(t).saturating_sub(t) + *extra > 48 * 3600
                || items.iter().any(|r: &Request| r.order.slug == order.slug)
            {
                return false;
            }
            let request = Request {
                target: store::RequestTarget::Game(target),
                revision: a.revision,
                order,
                manual: Some(key.clone()),
                queued: Instant::now(),
            };
            if !request.allowed(self) {
                return false;
            }
            items.push(request);
        }
        drop(states);
        self.rewards.waiting.replace(items.into());
        self.run_reward_queue();
        true
    }

    pub(super) fn cancel_twitch_queue(&self, key: &Profile) -> bool {
        if self.shown_twitch_profile().as_ref() != Some(key) {
            return false;
        }
        let mut waiting = self.rewards.waiting.borrow_mut();
        let previous = waiting.len();
        waiting.retain(|request| request.manual.as_ref() != Some(key));
        waiting.len() < previous
    }

    fn run_reward_queue(self: &Rc<Self>) {
        if self.rewards.busy.get()
            || self.bonus.busy.get()
            || self.points.running()
            || self.shop_running()
        {
            return;
        }
        let Some(item) = self.rewards.waiting.borrow_mut().pop_front() else {
            return;
        };
        self.rewards.busy.set(true);
        let page = self.clone();
        gtk::glib::spawn_future_local(async move {
            let slot = item.target.account();
            let stage = Cell::new("autorização inicial");
            let outcome = gtk::glib::future_with_timeout(
                Duration::from_secs(52),
                item.execute(&page, &stage),
            )
            .await;
            if !matches!(outcome, Ok(Some(()))) {
                if let Some(dir) = page.auto_dir.as_deref() {
                    if outcome.is_err()
                        && let Some(state) = dir.parent()
                    {
                        crate::chrome_telemetry::report_failure(
                            state,
                            crate::chrome_telemetry::Diagnostic::LiveRewardTimeout,
                        );
                    }
                    let reason = if outcome.is_err() {
                        "tempo esgotado"
                    } else {
                        "verificação incompleta"
                    };
                    crate::chrome_activity::emit(
                        dir,
                        Some(slot),
                        "warn",
                        "lives.reward.check",
                        &format!("Resgate · {} · {reason}", stage.get()),
                    );
                }
                page.rewards.waiting.borrow_mut().clear();
                if item.target.current(&page) {
                    let mut states = page.program.borrow_mut();
                    let a = &mut states[item.i()];
                    let at = Instant::now();
                    a.failed_attempt[item.order.offer.package.kind as usize] = Some(at);
                    a.failed_shops
                        .insert(item.order.slug.clone(), at + Duration::from_secs(1800));
                    let pending = a.saved.ledger.pending.is_some();
                    drop(states);
                    page.points.request_channel(slot, item.target.channel());
                    page.twitch_redemption_result(slot,&item.order.slug,if pending {"Resgate sem confirmação. Confira o histórico antes de continuar."}
                        else {"Resgate interrompido antes da confirmação. Confira conta, saldo e preço."});
                }
            }
            page.rewards.busy.set(false);
        });
    }

    fn twitch_redemption_result(&self, slot: u8, channel: &str, message: &str) {
        let mut states = self.program.borrow_mut();
        let Some(a) = slot
            .checked_sub(1)
            .and_then(|i| states.get_mut(usize::from(i)))
        else {
            return;
        };
        a.recent_redemptions
            .push_front(format!("{channel} · {message}"));
        a.recent_redemptions.truncate(3);
        drop(states);
        self.twitch_notice(slot, channel, message);
    }

    pub(crate) fn update_twitch_rewards(self: &Rc<Self>) {
        if !self.rewards.waiting.borrow().is_empty() {
            self.run_reward_queue();
            return;
        }
        if self.rewards.busy.get()
            || self
                .rewards
                .checked
                .get()
                .is_some_and(|at| at.elapsed() < Duration::from_secs(15))
        {
            return;
        }
        self.rewards.checked.set(Some(Instant::now()));
        let Some(dir) = self.auto_dir.as_deref() else {
            return;
        };
        let t = now();
        for slot in 1..=4 {
            let i = usize::from(slot - 1);
            let game_connected = chrome_restock::load_lives_status(dir, slot).connected;
            let mut alerts = vec![];
            let (new_day, plan) = {
                let mut states = self.program.borrow_mut();
                let a = &mut states[i];
                if a.file.is_none()
                    || (game_connected && a.scope.is_none())
                    || (!game_connected && a.generation == 0)
                {
                    continue;
                }
                let new_day = a.roll_day();
                if game_connected {
                    a.refresh_effects(dir, slot, t);
                }
                for kind in KINDS {
                    if let Some(end) = a.display_end(kind, t).filter(|end| end.saturating_sub(t) <= 300)
                        && a.saved.prefs.notify_bonus
                        && a.warned[kind as usize].is_none_or(|prev| prev.abs_diff(end) > 45)
                    {
                        a.warned[kind as usize] = Some(end);
                        let minutes = ((end.saturating_sub(t) + 30) / 60).max(1);
                        let text = format!("{} termina em {minutes} min", kind.label());
                        alerts.push(match a.renewal_channel(kind, Instant::now()) {
                            Some((slug, points)) => (
                                slug.to_owned(),
                                format!("{text} · {} pts no canal", grouped_digits(points)),
                                Some(options::Jump::Store),
                            ),
                            None => ("Bônus".into(), text, None),
                        });
                    }
                }
                (
                    new_day,
                    a.next_auto(Instant::now(), t).map(|p| (p, a.revision)),
                )
            };
            if new_day && slot == self.shown_account.get() {
                self.update_twitch_details();
            }
            for (channel, note, action) in alerts {
                self.twitch_alert(slot, &channel, &note, action)
            }
            let Some((order, revision)) = plan else {
                continue;
            };
            let target = if game_connected {
                self.store_target(slot, &order.slug)
                    .map(store::RequestTarget::Game)
            } else {
                self.store_twitch_reward_target(slot, &order.slug)
                    .map(store::RequestTarget::Twitch)
            };
            let Some(target) = target else {
                continue;
            };
            let request = Request {
                target,
                order,
                revision,
                manual: None,
                queued: Instant::now(),
            };
            if request.allowed(self) {
                self.rewards.waiting.borrow_mut().push_back(request);
                self.run_reward_queue();
                return;
            }
        }
    }
}

#[test]
fn boost_clock_rejects_an_unverified_duration() {
    assert_eq!(duration("00:56:55"), Some(3415));
    assert_eq!(duration("48:00:00"), Some(172800));
    for s in [
        "00:61:00",
        "49:00:01",
        "-1:01:11",
        "04:01:03:09",
        "xx:00:00",
        "04:10:1",
    ] {
        assert_eq!(duration(s), None)
    }
}

#[test]
fn incomplete_game_clock_keeps_the_last_valid_renewal_guard() {
    let dir = std::env::temp_dir().join(format!("pk-boost-{}", gtk::glib::uuid_string_random()));
    crate::private_dir(&dir).unwrap();
    let mut account = Account::default();
    let sample = |a: &mut Account, at: u64, time: &str| {
        let effect = serde_json::json!({"label":"XP", "value":"×1", "source":"game"});
        let data = serde_json::json!({
            "effects": vec![effect; 5], "effects_at": at,
            "boosts": [
                {"label":"Live: +10% Captura", "description":"", "time":time},
                {"label":"Live: +10% XP", "description":"", "time":"03:00:00"}
            ]
        });
        std::fs::write(dir.join("resumo-1-jogo.json"), data.to_string()).unwrap();
        a.refresh_effects(&dir, 1, at);
    };
    sample(&mut account, 1000, "03:00:00");
    sample(&mut account, 1020, "");
    assert_eq!(account.game_sample[Kind::Capture as usize], Some(1000));
    assert_eq!(account.game_sample[Kind::Xp as usize], Some(1020));
    assert_eq!(account.display_end(Kind::Xp, 1020), Some(11820));
    assert_eq!(account.ends(Kind::Capture, 1599), Some(11800));
    assert_eq!(account.ends(Kind::Capture, 1600), None);
    // Only XP is fresh. It must still prevent a second purchase.
    let at = Instant::now();
    account.partners.insert("alpha".into());
    let live = account.channels.entry("alpha".into()).or_default();
    live.balance = Some(1000);
    live.balance_at = Some(at);
    live.replace_offers(vec![program::Offer {
        package: program::Package { kind: Kind::Xp, hours: 1 },
        title: "pokeAFK +10% XP · 1h".into(),
        cost: 300,
        available: true,
    }], at);
    account.saved.prefs.authorized = account.all_offers(at);
    account.saved.prefs.automatic = true;
    account.saved.prefs.enabled = [true, false, false];
    assert!(account.next_auto(at, 1600).is_none());
    assert_eq!(account.next_auto(at, 1620).unwrap().offer.package.kind, Kind::Xp);
    sample(&mut account, 1601, "02:49:59");
    assert_eq!(account.display_end(Kind::Capture, 1601), Some(11800));
    std::fs::remove_file(dir.join("resumo-1-jogo.json")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
