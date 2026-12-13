// Idleterino 0.3.10 platforms/twitch.js:602–684. Watch each account's own
// popout, including a parked Auto chat. Never open a second chat or player.
use super::*;
use crate::chrome_lives_auto::Scope;
use crate::chrome_lives_chest::{self as chest, Observation, Observer, Offer};
use std::time::Duration;
use webkit6::{WebView, prelude::*};

#[derive(Default)]
pub(super) struct Queue {
    pub(super) busy: Cell<bool>,
    #[cfg(test)]
    pub(super) credits: RefCell<Vec<(u8, String, u64)>>,
}

// A marker is created before dispatch, so a restart or a lost reply cannot
// repeat a claim. Only a confirmed attempt can expire after a stable absence.
fn attempt_path(dir: &Path, account: u8, channel: &str) -> PathBuf {
    dir.join("twitch-bonus").join(format!("{account}-{channel}.pending"))
}

fn reserve(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    crate::private_dir(path.parent().unwrap())?;
    std::fs::File::options().write(true).create_new(true).mode(0o600).open(path)?.sync_all()
}

fn release_confirmed(path: &Path) -> std::io::Result<()> {
    let file = std::fs::File::open(path)?;
    let age = file.metadata()?.modified()?.elapsed().unwrap_or_default();
    if age >= Duration::from_secs(90) && std::fs::read(path)? == b"confirmed" {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

fn withdraw_before_click(path: &Path, observer: &RefCell<Observer>) -> std::io::Result<()> {
    std::fs::remove_file(path)?;
    observer.replace(Observer::default());
    Ok(())
}

fn confirmed_amount(before: Option<u64>, after: Option<u64>, receipt: Option<&str>) -> Option<u64> {
    let amount = parse_chat_balance(receipt?)?;
    (amount > 0 && after?.checked_sub(before?) == Some(amount)).then_some(amount)
}

async fn channel_points(view: &WebView) -> Option<u64> {
    let read = view.evaluate_javascript_future(TWITCH_CHAT_BALANCE, twitch_balance_world(), None);
    let value = gtk::glib::future_with_timeout(Duration::from_secs(3), read).await.ok()?.ok()?;
    if !value.is_string() { return None; }
    parse_chat_balance(&value.to_str())
}

#[derive(Clone, PartialEq)]
struct Target {
    channel: Channel,
    href: String,
    account: u8,
    revision: u64,
    parked: bool,
    selection: Option<u64>,
    character: String,
    session: String,
    profile: PathBuf,
    document: Option<(String, String)>,
    // A one-shot list reader is never a player or a mounted chat.
    reader_owner: Option<Rc<()>>,
}

impl LivesPage {
    fn bonus_target(&self, account: u8, view: &WebView, revision: u64) -> Option<Target> {
        if view.parent().is_none() || view.is_loading() {
            return None;
        }
        let href = view.uri()?.to_string();
        let parked = self.direct_chat_parked(view);
        let manual = self.selected.borrow().clone().and_then(|channel| {
            let scope = self.parked_manual_scope(account, &channel, view)?;
            Some((channel, scope))
        });
        let selection = (!parked || manual.is_some()).then(|| self.chat_balance_revision.get());
        let (channel, character, session, document) = if let Some((channel, scope)) = manual {
            (channel, scope.character, scope.session, Some((scope.document_href,scope.document_token)))
        } else if parked {
            let proof = self.current_auto_balance_scope(account)?;
            let owners = self.direct_players.try_borrow().ok()?;
            let ((_, url), _) = owners
                .iter()
                .find(|((owner, _), entry)| *owner == account && entry.chat.as_ref() == Some(view))?;
            let channel = Channel::link(url)?;
            if channel.platform != Platform::Twitch
                || channel.direct_routes().chat != href
                || self.media_sessions.borrow().get(usize::from(account - 1))?.as_ref()?
                    != &view.network_session()?
            {
                return None;
            }
            (channel, proof.character, proof.session, Some((proof.href, proof.token)))
        } else {
            if self.account.get() != account
                || self.shown_account.get() != account
                || !self.auto.is_active()
                || !self.owns_visible_chat(account, view)
                || self.balance_login_suspended.get()[Platform::Twitch.index()]
                || !self.confirmed_twitch_chat_session(account, view)
            {
                return None;
            }
            let channel = self.selected.borrow().clone()?;
            if channel.platform != Platform::Twitch
                || self.loaded_channel.borrow().as_ref() != Some(&channel)
                || !self.accepts_visible_chat_uri(account, &channel, view, &href)
            {
                return None;
            }
            let (character, session) = self.auto_scope.borrow().clone()?;
            (channel, character, session, None)
        };
        let accounts = self.program.try_borrow().ok()?;
        let state = accounts.get(usize::from(account.checked_sub(1)?))?;
        if state.saved.prefs.removed.contains(&channel.name)
            || state.character != character || state.session != session || (selection.is_some()
            && self.points.viewer.borrow().as_deref() != Some(state.viewer.as_str())) {
            return None;
        }
        let profile = state.file.clone()?;
        Some(Target { channel, href, account, revision, parked, selection, character, session, document, profile, reader_owner: None })
    }

    fn bonus_current(&self, view: &WebView, target: &Target, revision: u64) -> bool {
        let Some(owner) = &target.reader_owner else {
            return self.bonus_target(target.account, view, revision).as_ref() == Some(target);
        };
        let Some(check) = self.store_target(target.account, &target.channel.name) else { return false };
        let scope = &check.scope;
        Rc::ptr_eq(owner, &check.owner) && check.account_file == target.profile
            && scope.character == target.character && scope.session == target.session
            && target.document.as_ref().is_some_and(|(href, token)| {
                *href == scope.document_href && *token == scope.document_token
            })
            && target.revision == revision && self.points_current(scope, &check.session)
            && self.points.viewer.borrow().as_deref() == Some(self.program.borrow()[self.account_index()].viewer.as_str())
            && self.catalog.borrow().contains(&target.channel)
            && self.open_points_chat(target.account, &target.channel).is_none()
            && view.parent().is_none() && !view.is_loading()
            && view.network_session().as_ref() == Some(&check.session)
            && view.uri().as_deref() == Some(target.href.as_str())
    }

    // Idleterino checks every partner, not just the two players. Reuse the
    // account's serialized, video-free reader until the claim has settled.
    pub(super) async fn check_list_bonus(
        self: &Rc<Self>, view: &WebView, scope: &Scope, channel: &Channel,
    ) {
        let account = scope.account;
        let Some(dir) = self.auto_dir.as_deref() else { return };
        let Some(check) = self.store_target(account, &channel.name) else { return };
        if check.scope != *scope || self.bonus.busy.get() || self.rewards.busy.get() { return }
        let href = channel.direct_routes().chat;
        let Some(script) = chest::observe_script(&channel.name, &href) else { return };
        let revision = Rc::new(Cell::new(0u64));
        let changed = view.connect_load_changed({
            let revision = revision.clone();
            move |_, event| if event == webkit6::LoadEvent::Started {
                revision.set(revision.get().wrapping_add(1));
            }
        });
        let target = Target {
            channel: channel.clone(), href, account, revision: 0, parked: true, selection: None,
            character: scope.character.clone(), session: scope.session.clone(),
            document: Some((scope.document_href.clone(), scope.document_token.clone())),
            profile: check.account_file, reader_owner: Some(check.owner),
        };
        let check_offer = async {
            if !self.bonus_current(view, &target, revision.get()) { return }
            let read = view.evaluate_javascript_future(&script, Some("pokehub-free-bonus"), None);
            let Ok(Ok(sample)) = gtk::glib::future_with_timeout(Duration::from_secs(2), read).await else { return };
            if !sample.is_string() || !self.bonus_current(view, &target, revision.get()) { return }
            let observer = Rc::new(RefCell::new(Observer::default()));
            let result = observer.borrow_mut().observe(account, &channel.name, &target.href, 0, &sample.to_str());
            let path = attempt_path(dir, account, &channel.name);
            match result {
                Observation::Absent => self.chest_available(&target, false),
                Observation::Found(offer) if !path.exists() => {
                    self.chest_available(&target, true);
                    if !self.allows_bonus(view, &target) { return }
                    let before = channel_points(view).await;
                    if self.dispatch_bonus(view, &target, &offer, revision.clone(), &path, observer, before) {
                        while self.bonus.busy.get() {
                            gtk::glib::timeout_future(Duration::from_millis(100)).await;
                        }
                    }
                }
                _ => {}
            }
        };
        check_offer.await;
        view.disconnect(changed);
    }

    pub(super) fn watch_bonus(self: &Rc<Self>, chat: &WebView, account: u8) {
        let page = Rc::downgrade(self);
        let revision = Rc::new(Cell::new(0u64));
        chat.connect_load_changed({
            let revision = revision.clone();
            move |_, event| {
                if event == webkit6::LoadEvent::Started {
                    revision.set(revision.get().wrapping_add(1));
                }
            }
        });
        let view = chat.downgrade();
        let pending = Rc::new(Cell::new(false));
        let absent = Rc::new(RefCell::new(None::<(Target, u8)>));
        let observer = Rc::new(RefCell::new(Observer::default()));
        gtk::glib::timeout_add_local(Duration::from_millis(500), move || {
            use gtk::glib::ControlFlow;
            let (Some(page), Some(view)) = (page.upgrade(), view.upgrade()) else {
                return ControlFlow::Break;
            };
            if view.parent().is_none() {
                return ControlFlow::Break;
            }
            if pending.get() || page.bonus.busy.get() {
                return ControlFlow::Continue;
            }
            let Some(target) = page.bonus_target(account, &view, revision.get()) else {
                absent.take();
                return ControlFlow::Continue;
            };
            let Some(script) = chest::observe_script(&target.channel.name, &target.href) else {
                return ControlFlow::Continue;
            };
            let (viewer,notify) = {
                let states=page.program.borrow();
                let state=&states[usize::from(account-1)];
                (state.viewer.clone(),state.saved.prefs.notify_chat)
            };
            let args=serde_json::to_string(&(&viewer,&target.href,notify)).expect("valid chat scope");
            let script = format!("(()=>{{let flags=0;try{{flags=({})(...{args})}}catch{{flags=4}}return JSON.stringify([flags,{script}])}})()",include_str!("lives_twitch_activity.js"));
            pending.set(true);
            let (weak, owner) = (Rc::downgrade(&page), view.downgrade());
            let (pending, revision, absent, observer) =
                (pending.clone(), revision.clone(), absent.clone(), observer.clone());
            view.evaluate_javascript(
                &script,
                Some("pokehub-free-bonus"),
                None,
                gtk::gio::Cancellable::NONE,
                move |result| {
                    pending.set(false);
                    let (Some(page), Some(view)) = (weak.upgrade(), owner.upgrade()) else { return };
                    if page.bonus_target(account, &view, revision.get()).as_ref() != Some(&target) {
                        absent.take();
                        return;
                    }
                    let Some(dir) = page.auto_dir.as_deref() else { return };
                    let Some(sample) = result.ok().filter(|v| v.is_string()) else {
                        absent.take();
                        return;
                    };
                    let Ok((flags,raw))=serde_json::from_str::<(u8,String)>(&sample.to_str()) else {absent.take();return};
                    if flags>0 && flags<=3 {
                        for (bit,notice) in [(1,"Mencionaram você no chat"),(2,"Sorteio anunciado no chat")] {
                            if flags & bit == 0 {continue}
                            let key=(target.channel.name.clone(),bit);
                            let mut accounts=page.program.borrow_mut();
                            let state=&mut accounts[usize::from(account-1)];
                            if !state.saved.prefs.notify_chat || state.chat_notices.get(&key).is_some_and(|at|at.elapsed() < Duration::from_secs(30)) { continue }
                            state.chat_notices.insert(key,std::time::Instant::now());
                            drop(accounts);
                            page.twitch_alert(account,&target.channel.name,notice,Some(options::Jump::Chat));
                        }
                    }
                    let result = observer.borrow_mut().observe(
                        account,
                        &target.channel.name,
                        &target.href,
                        target.revision,
                        &raw,
                    );
                    let path = attempt_path(dir, account, &target.channel.name);
                    if result == Observation::Absent {
                        let count = absent
                            .take()
                            .filter(|(last, _)| last == &target)
                            .map_or(1, |(_, count)| if count == 4 { 1 } else { count + 1 });
                        absent.replace(Some((target.clone(), count)));
                        if count == 4 {
                            page.chest_available(&target, false);
                        }
                        if count == 4
                            && let Err(e) = release_confirmed(&path)
                            && e.kind() != std::io::ErrorKind::NotFound
                        {
                            crate::chrome_activity::emit(
                                dir,
                                None,
                                "error",
                                "lives.bau.trava",
                                "Falha ao liberar a coleta anterior.",
                            );
                        }
                        return;
                    }
                    absent.take();
                    if let Observation::Found(offer) = result {
                        // Keep the click in the isolated world. Only the separate, read-only
                        // balance samples need the same page data as the channel list.
                        if path.exists() { return; }
                        page.chest_available(&target, true);
                        if page.bonus.busy.get() || !page.allows_bonus(&view, &target) {
                            observer.replace(Observer::default());
                            return;
                        }
                        pending.set(true);
                        gtk::glib::spawn_future_local(async move {
                            let before = channel_points(&view).await;
                            pending.set(false);
                            if !page.dispatch_bonus(&view, &target, &offer, revision, &path, observer.clone(), before) {
                                observer.replace(Observer::default());
                            }
                        });
                    }
                },
            );
            ControlFlow::Continue
        });
    }

    fn chest_available(&self, target: &Target, available: bool) {
        let mut accounts = self.program.borrow_mut();
        let state = &mut accounts[usize::from(target.account - 1)];
        let name = &target.channel.name;
        let live = state.channels.entry(name.clone()).or_default();
        if live.chest == available {return}
        live.chest = available;
        let prefs = &state.saved.prefs;
        let notify = available && !prefs.auto_chest && prefs.notify_chest
            && state.chest_notice.is_none_or(|t| t.elapsed() >= Duration::from_secs(900));
        if notify {state.chest_notice = Some(std::time::Instant::now());}
        drop(accounts);
        if self.shown_account.get() == target.account {
            self.update_twitch_detail(name);
        }
        if notify { self.twitch_alert(target.account, name, "Baú grátis disponível", Some(options::Jump::Chat)); }
    }

    fn allows_bonus(&self, view: &WebView, target: &Target) -> bool {
        let Some(dir) = self.auto_dir.as_deref() else { return false };
        let account = target.account;
        let accounts = self.program.borrow();
        let state = &accounts[usize::from(account - 1)];
        if state.file.as_ref() != Some(&target.profile) || !state.saved.prefs.auto_chest {return false}
        // During a supervised dev run the operator may restrict which otherwise
        // eligible chat can proceed. The restriction never grants authorization.
        match std::fs::read_to_string(dir.join("twitch-bonus/validation-only")) {
            // A free-only run keeps the existing spend interlock in place.
            Ok(rule) if rule.trim() == format!("{account} free-only") => {}
            Ok(rule) => {
                if target.reader_owner.is_some() { return false; }
                let screen = if self.root.is_mapped() && view.is_mapped() && !target.parked {
                    "visible"
                } else if !self.root.is_mapped() {
                    "background"
                } else {
                    return false;
                };
                if rule.trim() != format!("{account} {} {screen}", target.channel.name) {
                    return false;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return false,
        }
        true
    }

    fn dispatch_bonus(
        self: &Rc<Self>,
        view: &WebView,
        target: &Target,
        offer: &Offer,
        revision: Rc<Cell<u64>>,
        path: &Path,
        observer: Rc<RefCell<Observer>>,
        before: Option<u64>,
    ) -> bool {
        let Some(dir) = self.auto_dir.as_deref() else { return false };
        let account = target.account;
        if self.bonus.busy.get() || self.rewards.busy.get()
            || !offer.matches_current(account, &target.channel.name, &target.href, revision.get())
        {
            return false;
        }
        if !self.allows_bonus(view, target) || before.is_none() {
            return false;
        }
        let status = crate::chrome_restock::load_lives_status(dir, account);
        let Some(proof) = auto_twitch_scope(dir, account, &status) else { return false };
        if proof.character != target.character
            || proof.session != target.session
            || target
                .document
                .as_ref()
                .is_some_and(|(url, token)| *url != proof.href || *token != proof.token)
        {
            return false;
        }
        let scope = Scope {
            account,
            character: proof.character,
            session: proof.session,
            document_href: proof.href,
            document_token: proof.token,
        };
        let Some(script) = chest::claim_script(offer) else { return false };
        crate::chrome_restock::with_live_document(dir, &scope, || {
            if !self.bonus_current(view, target, revision.get()) {
                return false;
            }
            if let Err(error) = reserve(path) {
                if error.kind() != std::io::ErrorKind::AlreadyExists {
                    crate::chrome_activity::emit(
                        dir,
                        None,
                        "error",
                        "lives.bau.trava",
                        "Falha ao reservar a coleta.",
                    );
                }
                return true;
            }
            self.bonus.busy.set(true);
            crate::chrome_activity::emit(
                dir,
                None,
                "info",
                "lives.bau.oferta",
                "Coleta reservada no chat oficial.",
            );
            let weak = Rc::downgrade(self);
            let owner = view.downgrade();
            let (target, scope, path) = (target.clone(), scope.clone(), path.to_owned());
            let cancel = gtk::gio::Cancellable::new();
            let deadline = gtk::glib::timeout_add_local_once(Duration::from_secs(12), {
                let cancel = cancel.clone();
                move || cancel.cancel()
            });
            let pending = cancel.clone();
            view.call_async_javascript_function(
                &script,
                None,
                Some("pokehub-free-bonus"),
                None,
                Some(&cancel),
                move |result| {
                    if !pending.is_cancelled() {
                        deadline.remove();
                    }
                    let Some(page) = weak.upgrade() else { return };
                    page.bonus.busy.set(false);
                    let Some(dir) = page.auto_dir.as_deref() else { return };
                    let reply = result.ok().filter(|v| v.is_string()).map(|v| v.to_str());
                    if reply.as_deref() == Some("#withdrawn") {
                        if withdraw_before_click(&path, &observer).is_err() {
                            crate::chrome_activity::emit(
                                dir,
                                None,
                                "error",
                                "lives.bau.trava",
                                "Falha ao liberar oferta retirada.",
                            );
                        }
                        return;
                    }
                    if reply.is_some() {
                        crate::chrome_activity::emit(
                            dir,
                            None,
                            "info",
                            "lives.bau.clique",
                            "Clique único no baú gratuito da Twitch.",
                        );
                    }
                    page.bonus.busy.set(true);
                    gtk::glib::spawn_future_local(async move {
                        let mut after = None;
                        // A Twitch pode atualizar o saldo depois do aviso. A nova consulta só lê.
                        for delay in [0, 600, 900] {
                            if delay != 0 {
                                gtk::glib::timeout_future(std::time::Duration::from_millis(delay)).await;
                            }
                            let Some(view) = owner.upgrade() else { break };
                            if !page.bonus_current(&view, &target, revision.get()) {
                                break;
                            }
                            after = channel_points(&view).await;
                            if before.is_none() || reply.is_none() || (after.is_some() && after != before) {
                                break;
                            }
                        }
                        page.bonus.busy.set(false);
                        let Some(dir) = page.auto_dir.as_deref() else { return };
                        let same_channel = owner.upgrade().is_some_and(|view| page.bonus_current(&view, &target, revision.get()))
                                && crate::chrome_restock::with_live_document(dir, &scope, || {
                                    crate::chrome_restock::live_playback_preference(
                                        dir,
                                        account,
                                        &scope.character,
                                    )
                                }) == Some(true);
                        let receipt = confirmed_amount(before, after, reply.as_deref()).filter(|_| same_channel);
                        if let Some(points) = receipt {
                            if std::fs::write(&path, b"confirmed").is_err() {
                                crate::chrome_activity::emit(
                                    dir,
                                    None,
                                    "error",
                                    "lives.bau.trava",
                                    "Falha ao registrar a confirmação do baú.",
                                );
                            }
                            let saved = page.program.borrow_mut()[usize::from(account - 1)].credit_chest(&target.channel.name);
                            if !saved {
                                crate::chrome_activity::emit(dir,None,"error","lives.bau.historico","Falha ao salvar contagem do baú.");
                            }
                            if page.shown_account.get() == account { page.update_twitch_detail(&target.channel.name); }
                            #[cfg(test)]
                            page.bonus.credits.borrow_mut().push((account, target.channel.name.clone(), points));
                            crate::chrome_activity::emit(
                                dir,
                                None,
                                "info",
                                "lives.bau.confirmado",
                                "Crédito do baú confirmado no chat oficial.",
                            );
                            page.twitch_notice(account, &target.channel.name,
                                &format!("Baú confirmado. +{} pontos.", grouped_digits(points)));
                        } else {
                            crate::chrome_activity::emit(
                                dir,
                                None,
                                "warn",
                                "lives.bau.incerto",
                                "Coleta sem confirmação de crédito.",
                            );
                            if same_channel && reply.as_deref() == Some("#unconfirmed")
                                && let (Some(start), Some(end)) = (before, after)
                                && end > start
                            {
                                page.twitch_notice(account, &target.channel.name, &format!(
                                    "Após o clique, saldo de {} para {} pts (+{}). Baú sem recibo.",
                                    grouped_digits(start), grouped_digits(end), grouped_digits(end - start)
                                ));
                            } else if !target.parked && same_channel {
                                page.error.show("Baú sem confirmação.", "Confira o saldo na lista de canais.");
                            }
                        }
                    });
                },
            );
            true
        })
        .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_requires_exact_matching_receipt_and_positive_delta() {
        for (before, after, amount, expected) in [
            ("710", "760", "50", Some(50)),
            ("1.290", "1.350", "60", Some(60)),
            ("1.2K", "1.3K", "50", None),
            ("710", "720", "50", None),
            ("710", "760", "", None),
            ("710", "710", "0", None),
            ("760", "710", "50", None),
        ] {
            assert_eq!(confirmed_amount(parse_chat_balance(before), parse_chat_balance(after), Some(amount)), expected);
        }
        assert_eq!(confirmed_amount(Some(710), Some(760), Some("#unconfirmed")), None);
    }

    #[test]
    fn an_unconfirmed_attempt_survives_repeated_absence_and_restart() {
        let dir = std::env::temp_dir().join(format!("pokehub-chest-uncertain-{}", std::process::id()));
        let path = attempt_path(&dir, 1, "alpha");
        reserve(&path).unwrap();
        let age = || {
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(std::time::SystemTime::now() - Duration::from_secs(120))
                .unwrap()
        };
        age();
        for _ in 0..4 {
            release_confirmed(&path).unwrap();
            assert_eq!(reserve(&path).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        }
        std::fs::write(&path, b"confirmed").unwrap();
        release_confirmed(&path).unwrap();
        assert!(path.exists());
        age();
        release_confirmed(&path).unwrap();
        reserve(&path).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn withdrawn_before_click_can_reappear_in_the_same_document() {
        let dir = std::env::temp_dir().join(format!("pokehub-chest-withdrawn-{}", std::process::id()));
        let path = attempt_path(&dir, 1, "alpha");
        let observer = RefCell::new(Observer::default());
        let href = "https://www.twitch.tv/popout/alpha/chat?popout=";
        let raw = serde_json::json!({"kind":"free", "channel":"alpha", "href":href, "document":"doc-token-1",
           "marker":"claimable-bonus__icon", "label":"claim bonus", "cost":null})
        .to_string();
        let read = || observer.borrow_mut().observe(1, "alpha", href, 1, &raw);
        assert!(matches!(read(), Observation::Found(_)));
        reserve(&path).unwrap();
        assert_eq!(read(), Observation::Duplicate);
        withdraw_before_click(&path, &observer).unwrap();
        assert!(matches!(read(), Observation::Found(_)));
        reserve(&path).unwrap();
        assert_eq!(read(), Observation::Duplicate);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn interrupted_attempt_is_exclusive_across_instances_and_scoped() {
        let dir = std::env::temp_dir().join(format!("pokehub-chest-lock-{}", std::process::id()));
        let first = attempt_path(&dir, 1, "alpha");
        reserve(&first).unwrap();
        assert_eq!(reserve(&first).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        reserve(&attempt_path(&dir, 2, "alpha")).unwrap();
        reserve(&attempt_path(&dir, 1, "beta")).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
