// Idleterino renderer/app.js:293–378,433–468 and the installed version:496–552.
use super::program::{Account, Gains, HOURS, KINDS, Package, Preferences};
use super::*;
use std::{cmp::Reverse, time::Instant};

struct TwitchHome {
    playing: usize,
    total: usize,
    balance: String,
    gain: String,
    details: String,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Profile {
    pub account: u8,
    pub(super) file: PathBuf,
    session: String,
    generation: u64,
    selection: u64,
}

#[derive(Default)]
pub(super) struct ChannelTools {
    pub(super) bar: gtk::Box,
    pub(super) search: gtk::Entry,
    pub(super) restore: gtk::MenuButton,
    pub(super) restore_label: gtk::Label,
    pub(super) refresh: gtk::Button,
    pub(super) accordion: gtk::Overlay,
    pub(super) disclosure: gtk::Button,
    chevron: gtk::CenterBox,
    width: Cell<i32>,
    profile: RefCell<Option<Profile>>,
    rows: RefCell<Vec<(String, gtk::Box, gtk::Box)>>,
}

impl ChannelTools {
    pub(super) fn layout(&self, width: i32) {
        self.width.set(width);
        self.restore_label.set_visible(width >= 245);
        for (_, item, line) in self.rows.borrow().iter() {
            self.layout_row(item, line);
        }
    }

    fn layout_row(&self, item: &gtk::Box, line: &gtk::Box) {
        let width = self.width.get();
        let direction = |inline| {
            if inline { gtk::Orientation::Horizontal } else { gtk::Orientation::Vertical }
        };
        let inline = width >= 280;
        item.set_spacing(if inline { 6 } else { 0 });
        item.set_orientation(direction(inline));
        line.set_orientation(direction(width >= 210));
    }

    fn filter(&self) {
        let query = self.search.text().trim().to_ascii_lowercase();
        for (slug, item, _) in self.rows.borrow().iter() {
            item.set_visible(slug.contains(&query));
        }
    }

    pub(super) fn focused_action(&self) -> Option<(String, usize)> {
        self.rows.borrow().iter().find_map(|(slug, _, line)| {
            let mut child = line.last_child()?.last_child()?;
            for index in 0..3 {
                if child.has_focus() {
                    return Some((slug.clone(), index));
                }
                child = child.prev_sibling()?;
            }
            None
        })
    }

    pub(super) fn restore_focus(&self, focus: Option<(String, usize)>) {
        self.filter();
        let Some((slug, index)) = focus else { return };
        let rows = self.rows.borrow();
        let mut action = rows
            .iter()
            .find(|(name, _, _)| *name == slug)
            .and_then(|(_, _, line)| line.last_child()?.last_child());
        for _ in 0..index {
            action = action.and_then(|w| w.prev_sibling());
        }
        if !action.is_some_and(|w| w.grab_focus()) {
            self.search.grab_focus();
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum ChannelIcon {
    Pin,
    Skip,
    Remove,
    Open,
    Chevron(bool),
}

pub(super) fn channel_icon(icon: ChannelIcon) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_width(16);
    area.set_content_height(16);
    area.set_halign(gtk::Align::Center);
    area.set_valign(gtk::Align::Center);
    area.set_draw_func(move |widget, cr, _, _| {
        let c = widget.color();
        cr.set_source_rgb(c.red().into(), c.green().into(), c.blue().into());
        cr.scale(16.0 / 24.0, 16.0 / 24.0);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        cr.set_line_width(1.9);
        let path = |points: &[(f64, f64)]| {
            cr.move_to(points[0].0, points[0].1);
            for &(x, y) in &points[1..] {
                cr.line_to(x, y);
            }
        };
        match icon {
            ChannelIcon::Pin => {
                path(&[
                    (13., 2.),
                    (22., 11.),
                    (18.7, 11.7),
                    (14.6, 15.9),
                    (13.9, 19.9),
                    (4., 10.),
                    (8., 9.4),
                    (12.2, 5.3),
                ]);
                cr.close_path();
                path(&[(9., 15.), (2., 22.)]);
            }
            ChannelIcon::Skip => {
                cr.set_line_width(2.4);
                path(&[(5., 4.7), (5., 19.3), (16., 12.)]);
                cr.close_path();
                path(&[(19.5, 4.5), (19.5, 19.5)]);
            }
            ChannelIcon::Remove => {
                path(&[(2.8, 6.), (21.2, 6.)]);
                path(&[(9., 6.), (9., 3.), (15., 3.), (15., 6.)]);
                path(&[(5.2, 6.), (6.2, 21.), (17.8, 21.), (18.8, 6.)]);
                path(&[(10., 10.), (10., 17.)]);
                path(&[(14., 10.), (14., 17.)]);
            }
            ChannelIcon::Chevron(open) => {
                cr.set_line_width(2.5);
                let (edge, tip) = if open { (15., 9.) } else { (9., 15.) };
                path(&[(5., edge), (12., tip), (19., edge)]);
            }
            ChannelIcon::Open => {
                cr.set_line_width(2.1);
                path(&[(13., 4.), (20., 4.), (20., 11.)]);
                path(&[(20., 4.), (10., 14.)]);
                path(&[(10., 5.), (4., 5.), (4., 20.), (19., 20.), (19., 14.)]);
            }
        }
        let _ = cr.stroke();
    });
    area
}

pub(super) fn row(parent: &gtk::Box, title: &str) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let text = label(title, "tw-text");
    text.set_hexpand(true);
    text.set_ellipsize(gtk::pango::EllipsizeMode::End);
    row.append(&text);
    parent.append(&row);
    row
}
pub(super) fn caption(parent: &gtk::Box, title: &str) {
    let hint = label(title, "tw-caption");
    hint.set_wrap(true);
    hint.set_max_width_chars(43);
    parent.append(&hint);
}
pub(super) fn section(parent: &gtk::Box, title: &str) {
    parent.append(&label(title, "tw-section"));
}
pub(super) fn tab(stack: &gtk::Stack, id: &str, title: &str) -> gtk::Box {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    body.set_margin_end(10);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::External)
        .vexpand(true)
        .child(&body)
        .build();
    stack.add_titled(&scroll, Some(id), title);
    body
}
impl LivesPage {
    pub(super) fn shown_twitch_profile(&self) -> Option<Profile> {
        let slot = self.account.get();
        self.direct_points_session()?;
        let accounts = self.program.try_borrow().ok()?;
        let a = accounts.get(self.account_index())?;
        let file = a.file.clone()?;
        if a.generation != 0 {
            if !a.matches_owner(&self.twitch_owner(slot)?) {
                return None;
            }
        } else if self.points.viewer.borrow().as_deref() != Some(&a.viewer)
            || !self
                .auto_scope
                .borrow()
                .as_ref()
                .is_some_and(|(c, s)| *c == a.character && *s == a.session)
        {
            return None;
        }
        Some(Profile {
            account: slot,
            file,
            session: a.session.clone(),
            generation: a.generation,
            selection: self.rewards.selection.get(),
        })
    }

    pub(super) fn set_twitch_option(
        self: &Rc<Self>,
        profile: &Profile,
        change: impl FnOnce(&mut Preferences),
    ) -> bool {
        if self.shown_twitch_profile().as_ref() != Some(profile) {
            return false;
        }
        let mut states = self.program.borrow_mut();
        let a = &mut states[self.account_index()];
        let saved = a.saved.prefs.clone();
        change(&mut a.saved.prefs);
        let changed = saved.removed != a.saved.prefs.removed || saved.added != a.saved.prefs.added;
        if changed
            && (a.saved.ledger.pending.is_some()
                || self.rewards.busy.get()
                || !self.rewards.waiting.borrow().is_empty())
        {
            a.saved.prefs = saved;
            drop(states);
            self.twitch_menu.popdown();
            self.error
                .show("Aguarde a confirmação do bônus.", "A lista foi mantida.");
            return false;
        }
        let package_changed = saved.hours != a.saved.prefs.hours
            || saved.enabled != a.saved.prefs.enabled;
        let stop_renewal = saved.removed != a.saved.prefs.removed
            || saved.excluded != a.saved.prefs.excluded;
        let policy_changed = saved.order != a.saved.prefs.order
            || saved.hours != a.saved.prefs.hours
            || saved.enabled != a.saved.prefs.enabled
            || saved.removed != a.saved.prefs.removed
            || saved.excluded != a.saved.prefs.excluded;
        let enabling = !saved.automatic && a.saved.prefs.automatic;
        if enabling
            && (self.rewards_on_hold()
                || a.write_failed
                || a.saved.ledger.pending.is_some()
                || self.rewards.busy.get()
                || !self.rewards.waiting.borrow().is_empty())
        {
            a.saved.prefs = saved;
            drop(states);
            self.twitch_menu.popdown();
            self.error.show(
                "Renovação indisponível.",
                "Confira os resgates em Opções da Twitch.",
            );
            return false;
        }
        if stop_renewal {
            a.saved.prefs.automatic = false;
            a.saved.prefs.authorized.clear();
        } else if saved.automatic && !a.saved.prefs.automatic {
            a.saved.prefs.authorized.clear();
        } else if enabling {
            let selected = a.saved.prefs.enabled;
            let hours = a.saved.prefs.hours;
            let excluded = a.saved.prefs.excluded.clone();
            a.saved.prefs.authorized = a
                .all_offers(Instant::now())
                .into_iter()
                .filter(|quote| {
                    let kind = quote.offer.package.kind as usize;
                    selected[kind]
                        && quote.offer.package.hours == hours[kind]
                        && !excluded.contains(&quote.slug)
                })
                .collect();
        } else if saved.automatic && package_changed {
            let refresh: [bool; 3] = std::array::from_fn(|i| {
                saved.enabled[i] != a.saved.prefs.enabled[i]
                    || saved.hours[i] != a.saved.prefs.hours[i]
            });
            let selected = a.saved.prefs.enabled;
            let hours = a.saved.prefs.hours;
            let excluded = a.saved.prefs.excluded.clone();
            let current = a
                .all_offers(Instant::now())
                .into_iter()
                .filter(|quote| {
                    let kind = quote.offer.package.kind as usize;
                    refresh[kind]
                        && selected[kind]
                        && quote.offer.package.hours == hours[kind]
                        && !excluded.contains(&quote.slug)
                })
                .collect::<Vec<_>>();
            a.saved.prefs.authorized.retain(|quote| {
                let kind = quote.offer.package.kind as usize;
                selected[kind]
                    && hours[kind] == quote.offer.package.hours
                    && !excluded.contains(&quote.slug)
                    && !refresh[kind]
            });
            a.saved.prefs.authorized.extend(current);
        }
        let prefs = &mut a.saved.prefs;
        for i in 0..3 {
            if !prefs.automatic || !prefs.enabled[i] {
                prefs.awaiting_price[i] = false;
            } else if enabling || !saved.enabled[i] || saved.hours[i] != prefs.hours[i] {
                prefs.awaiting_price[i] = !prefs.authorized.iter().any(|p| p.offer.package.kind as usize == i);
            }
        }
        if !a.saved.prefs.valid() || !a.save() {
            a.saved.prefs = saved;
            drop(states);
            self.twitch_menu.popdown();
            self.error.show(
                "Não foi possível salvar as opções da Twitch.",
                "As opções anteriores foram mantidas.",
            );
            return false;
        }
        if policy_changed
            || saved.automatic != a.saved.prefs.automatic
            || saved.authorized != a.saved.prefs.authorized
        {
            a.revision = a.revision.wrapping_add(1);
        }
        if saved.rotation != a.saved.prefs.rotation
            || saved.limit != a.saved.prefs.limit
            || saved.excluded != a.saved.prefs.excluded
        {
            a.trial = None;
        }
        if changed {
            // Invalidate even a request that left and came back in the same toolbar tick.
            a.owner = Rc::new(());
            a.trial = None;
            a.partners
                .retain(|name| !a.saved.prefs.removed.contains(name));
            for name in a.saved.prefs.removed.difference(&saved.removed) {
                a.channels.remove(name);
            }
        }
        let sort = saved.favorites != a.saved.prefs.favorites
            || saved.excluded != a.saved.prefs.excluded;
        drop(states);
        if stop_renewal && saved.automatic {
            self.twitch_menu.popdown();
            self.twitch_notice(
                profile.account,
                "Bônus",
                "Renovação pausada. Confira as novas opções.",
            );
        }
        if changed {
            self.points.cancel();
            self.refresh_twitch_feed();
        }
        if changed || sort {
            self.refresh();
        } else {
            self.update_twitch_details();
        }
        true
    }

    pub(super) fn setup_twitch_menu(self: &Rc<Self>) {
        self.setup_channel_tools();
        self.setup_renewal_controls();
        let menu = &self.twitch_menu;
        menu.set_icon_name("emblem-system-symbolic");
        menu.set_halign(gtk::Align::End);
        menu.set_valign(gtk::Align::Center);
        menu.set_cursor_from_name(Some("pointer"));
        menu.add_css_class("tw-menu");
        menu.set_tooltip_text(Some("Opções da Twitch"));
        menu.update_property(&[gtk::accessible::Property::Label("Opções da Twitch")]);
        let panel = gtk::Popover::new();
        panel.add_css_class("tw-panel");
        panel.set_has_arrow(false);
        panel.set_autohide(true);
        let weak = Rc::downgrade(self);
        panel.connect_show(move |pop| {
            if let Some(page) = weak.upgrade() {
                page.fill_twitch_options(pop);
            }
        });
        panel.connect_closed(|pop| {
            if !pop.is_visible() {
                pop.set_child(gtk::Widget::NONE);
            }
        });
        menu.set_popover(Some(&panel));
        let tools = &self.channel_tools;
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        actions.set_halign(gtk::Align::End);
        actions.set_valign(gtk::Align::Center);
        // The right inset, the 24 px disclosure and one action gap.
        actions.set_margin_end(5 + 24 + 4);
        actions.append(&tools.refresh);
        actions.append(menu);
        tools.accordion.add_overlay(&actions);
    }

    fn fill_twitch_options(self: &Rc<Self>, pop: &gtk::Popover) {
        let body = gtk::Box::new(gtk::Orientation::Vertical, 10);
        body.set_width_request(356);
        pop.set_child(Some(&body));
        let Some(profile) = self.shown_twitch_profile() else {
            section(&body, "TWITCH");
            caption(
                &body,
                "Conecte a Twitch à conta atual para configurar canais e recompensas.",
            );
            return;
        };
        let (prefs, viewer) = {
            let accounts = self.program.borrow();
            let a = &accounts[self.account_index()];
            (a.saved.prefs.clone(), a.viewer.clone())
        };
        let title = row(&body, &format!("TWITCH   /   CONTA {}", profile.account));
        let name = label(&viewer, "tw-user");
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        name.set_max_width_chars(20);
        title.append(&name);
        let stack = gtk::Stack::new();
        stack.set_size_request(350, (self.root.height() - 242).clamp(255, 415));
        let tabs = gtk::StackSwitcher::new();
        tabs.set_stack(Some(&stack));
        tabs.set_halign(gtk::Align::Fill);
        body.append(&tabs);
        body.append(&stack);

        let settings = tab(&stack, "auto", "Auto");
        section(&settings, "REPRODUÇÃO");
        self.choice(
            &settings,
            &profile,
            "Canais por conta",
            &["1", "2"],
            prefs.limit - 1,
            |p, i| p.limit = i + 1,
        );
        self.toggle(
            &settings,
            &profile,
            "Rodízio por meta",
            prefs.rotation,
            |p, b| p.rotation = b,
        );
        self.toggle(
            &settings,
            &profile,
            "Menor qualidade ao abrir",
            prefs.minimum,
            |p, b| p.minimum = b,
        );
        let mut goals = vec!["Próximo bônus".to_owned()];
        let packages: Vec<_> = KINDS
            .into_iter()
            .flat_map(|kind| HOURS.map(|hours| Package { kind, hours }))
            .collect();
        for p in &packages {
            goals.push(format!("{} · {} h", p.kind.label(), p.hours));
        }
        let active = packages
            .iter()
            .position(|p| Some(*p) == prefs.target)
            .map_or(0, |i| i + 1);
        self.choice(
            &settings,
            &profile,
            "Meta",
            &goals.iter().map(String::as_str).collect::<Vec<_>>(),
            active,
            move |p, i| p.target = i.checked_sub(1).and_then(|i| packages.get(i).copied()),
        );
        self.choice(
            &settings,
            &profile,
            "Mostrar ganhos",
            &["Em reprodução", "Sempre", "Nunca"],
            prefs.gains as usize,
            |p, i| p.gains = [Gains::Watching, Gains::Always, Gains::Never][i],
        );
        self.reward_button(&settings, &profile, "Zerar ganhos exibidos", |page, _| {
            page.program.borrow_mut()[page.account_index()].clear_gains();
            page.update_twitch_details();
            page.twitch_menu.popdown();
        })
        .set_tooltip_text(Some("Preserva o saldo e o histórico de ganhos."));
        section(&settings, "AUTOMAÇÕES E AVISOS");
        self.toggle(
            &settings,
            &profile,
            "Seguir automaticamente os canais em reprodução",
            prefs.auto_follow,
            |p, b| p.auto_follow = b,
        );
        self.toggle(
            &settings,
            &profile,
            "Coletar baús gratuitos com Auto",
            prefs.auto_chest,
            |p, b| p.auto_chest = b,
        );
        if self.rewards_on_hold() {
            caption(
                &settings,
                "Modo de teste ativo. Coletas e resgates estão suspensos.",
            );
        }
        self.toggle(
            &settings,
            &profile,
            "Avisar sobre baús",
            prefs.notify_chest,
            |p, b| p.notify_chest = b,
        );
        self.toggle(
            &settings,
            &profile,
            "Avisar sobre metas e bônus",
            prefs.notify_bonus,
            |p, b| p.notify_bonus = b,
        );
        self.toggle(
            &settings,
            &profile,
            "Menções e sorteios no chat",
            prefs.notify_chat,
            |p, b| p.notify_chat = b,
        );
        self.toggle(
            &settings,
            &profile,
            "Modo silencioso",
            prefs.quiet,
            |p, b| p.quiet = b,
        );
        self.toggle(
            &settings,
            &profile,
            "Antes de dormir",
            prefs.sleep_mode,
            |p, b| p.sleep_mode = b,
        );
        self.toggle(
            &settings,
            &profile,
            "Evitar suspensão com Auto",
            prefs.keep_awake,
            |p, b| p.keep_awake = b,
        );
        caption(
            &settings,
            "Durante a reprodução, pede ao sistema para evitar a suspensão. A tela pode desligar.",
        );
        self.trial_controls(&settings, &profile);
        self.profile_options(&settings, &profile, &prefs);
        let rewards = tab(&stack, "bonus", "Bônus");
        if let Some(target) = self
            .twitch_alert_store
            .take()
            .filter(|t| t.scope.account == profile.account && t.current(self))
        {
            self.show_twitch_store(
                &rewards,
                &profile,
                &target.owner,
                std::slice::from_ref(&target.channel.name),
            );
            stack.set_visible_child_name("bonus");
        } else {
            self.fill_twitch_rewards(&rewards, &profile);
        }
    }

    // Idleterino twitch.js:1142,1307,1336–1356. Removal is scoped as in
    // Atauan provider-connection-service.js:20–36 because a slot shares its WebKit session.
    fn profile_options(self: &Rc<Self>, body: &gtk::Box, key: &Profile, prefs: &Preferences) {
        const VERSION: &str = crate::chrome_activity::HUB_VERSION;
        if prefs.intro_version != VERSION {
            section(
                body,
                if prefs.intro_version.is_empty() {
                    "PRIMEIROS PASSOS"
                } else {
                    "NOVIDADES DA TWITCH"
                },
            );
            caption(
                body,
                "O Auto mantém até dois canais em outras telas. Escolha um deles para abrir o chat. Use o botão de cada prévia para alternar entre foto e vídeo.",
            );
            caption(
                body,
                "O anel indica tempo de reprodução. O saldo vem da Twitch. Renovar bônus usa pontos e exige sua autorização.",
            );
            self.reward_button(body, key, "Entendi", |p, k| {
                if p.set_twitch_option(k, |prefs| prefs.intro_version = VERSION.into()) {
                    p.twitch_menu.popdown();
                }
            });
        }
        section(body, "CONTA");
        let confirm = gtk::Expander::new(Some("Sair da Twitch"));
        let panel = gtk::Box::new(gtk::Orientation::Vertical, 8);
        caption(
            &panel,
            &format!(
                "Desconectar a Twitch da Conta {} neste Hub? Os vídeos serão fechados. Para voltar a juntar pontos, entre de novo.",
                key.account
            ),
        );
        let owner = self.program.borrow()[self.account_index()].owner.clone();
        self.reward_button(&panel, key, "Confirmar saída", move |p, k| {
            if Rc::ptr_eq(&p.program.borrow()[p.account_index()].owner, &owner) {
                p.disconnect_twitch(k);
            }
        });
        confirm.set_child(Some(&panel));
        body.append(&confirm);
    }

    pub(super) fn disconnect_twitch(self: &Rc<Self>, key: &Profile) {
        if self.shown_twitch_profile().as_ref() != Some(key)
            || self.twitch_disconnecting.get().is_some()
            || self.login_owner.get().is_some()
        {
            return;
        }
        let Some(session) = self.direct_points_session() else {
            return;
        };
        let slot = key.account;
        let i = usize::from(slot - 1);
        if self.bonus.busy.get()
            || self.rewards.busy.get()
            || !self.rewards.waiting.borrow().is_empty()
        {
            self.error.show(
                "Há uma coleta em andamento.",
                "Aguarde o fim da fila para sair.",
            );
            return;
        }
        // A new login must never inherit an earlier approval to spend. Keep the ledger.
        if !self.set_twitch_option(key, |p| {
            p.automatic = false;
            p.authorized.clear()
        }) {
            return;
        }
        self.twitch_disconnecting.set(Some(slot));
        self.points.cancel();
        if let Some(task) = self.store_task.take() {
            task.abort()
        }
        self.cancel_profile_recheck();
        self.auto_twitch_foreground_waiting.set(false);
        if self
            .auto_twitch_work
            .borrow()
            .as_ref()
            .is_some_and(|work| work.scope.account == slot)
        {
            self.cancel_auto_twitch_work();
        }
        let mut logged_out = self.twitch_logged_out.get();
        logged_out[i] = true;
        self.twitch_logged_out.set(logged_out);
        self.forget_twitch_confirmation(slot);
        if self.saved_selection.borrow()[i]
            .as_ref()
            .is_some_and(|c| c.platform == Platform::Twitch)
        {
            self.forget_saved_selection(slot)
        }
        if self
            .selected
            .borrow()
            .as_ref()
            .is_some_and(|c| c.platform == Platform::Twitch)
        {
            self.cancel_selection_resume();
            self.selected.take();
            self.show_selection(false);
        }
        let weak = Rc::downgrade(self);
        gtk::glib::spawn_future_local(async move {
            // The normal Auto reconciliation owns teardown, including parked chats.
            let idle =
                || {
                    weak.upgrade().is_some_and(|page| {
                        !page.direct_players.borrow().keys().any(|(id, url)| {
                            *id == slot && url.starts_with("https://www.twitch.tv/")
                        })
                    })
                };
            for _ in 0..60 {
                if idle() {
                    break;
                }
                gtk::glib::timeout_future(std::time::Duration::from_millis(100)).await;
            }
            let ok = idle() && clear_account_twitch(&session).await;
            let Some(page) = weak.upgrade() else { return };
            page.twitch_disconnecting.set(None);
            if !ok {
                eprintln!("Twitch: não foi possível confirmar a limpeza do perfil local.");
                if page.shown_account.get() == slot {
                    page.error.show(
                        "Saída da Twitch sem confirmação.",
                        "Confira a conta antes de entrar de novo.",
                    );
                }
            }
        });
    }

    fn trial_controls(self: &Rc<Self>, body: &gtk::Box, key: &Profile) {
        section(body, "MEDIR DOIS CANAIS");
        let states = self.program.borrow();
        let a = &states[self.account_index()];
        if let Some(trial) = &a.trial {
            caption(body, &trial.status());
            self.reward_button(body, key, "Parar medição", |p, _| {
                p.program.borrow_mut()[p.account_index()].trial = None;
                p.twitch_menu.popdown();
            });
        } else {
            caption(
                body,
                "20 min com o mesmo par. Os 7 primeiros ficam fora do cálculo. A estimativa inclui aumentos de saldo por baús.",
            );
            self.reward_button(body, key, "Medir por 20 minutos", |p, key| {
                p.twitch_menu.popdown();
                if p.start_twitch_trial(key.account) {
                    p.twitch_notice(
                        key.account,
                        "Dois canais",
                        "Medição iniciada. Rodízio pausado por até 20 min.",
                    );
                } else {
                    p.error.show(
                        "Não foi possível iniciar a medição.",
                        "Ligue o Auto e aguarde dois vídeos com saldos confirmados.",
                    );
                }
            });
        }
        if let Some(result) = &a.saved.measurement {
            caption(body, &format!("Última medição · {}", result.summary()));
        }
    }

    pub(super) fn toggle(
        self: &Rc<Self>,
        body: &gtk::Box,
        key: &Profile,
        name: &str,
        active: bool,
        change: impl Fn(&mut Preferences, bool) + 'static,
    ) {
        let toggle = gtk::Switch::new();
        toggle.set_cursor_from_name(Some("pointer"));
        toggle.set_active(active);
        toggle.set_valign(gtk::Align::Center);
        toggle.update_property(&[gtk::accessible::Property::Label(name)]);
        let weak = Rc::downgrade(self);
        let key = key.clone();
        toggle.connect_active_notify(move |w| {
            if let Some(p) = weak
                .upgrade()
                .filter(|p| w.is_mapped() && p.twitch_menu.is_active())
            {
                p.set_twitch_option(&key, |s| change(s, w.is_active()));
            }
        });
        row(body, name).append(&toggle);
    }
    pub(super) fn choice(
        self: &Rc<Self>,
        body: &gtk::Box,
        key: &Profile,
        name: &str,
        labels: &[&str],
        current: usize,
        change: impl Fn(&mut Preferences, usize) + 'static,
    ) {
        let picker = gtk::DropDown::from_strings(labels);
        picker.set_selected(current as u32);
        picker.update_property(&[gtk::accessible::Property::Label(name)]);
        let count = labels.len();
        let weak = Rc::downgrade(self);
        let key = key.clone();
        picker.connect_selected_notify(move |picker| {
            let i = picker.selected() as usize;
            if i < count
                && let Some(p) = weak
                    .upgrade()
                    .filter(|p| picker.is_mapped() && p.twitch_menu.is_active())
            {
                p.set_twitch_option(&key, |s| change(s, i));
            }
        });
        row(body, name).append(&picker);
    }

    pub(crate) fn sync_twitch_list(self: &Rc<Self>) {
        if self.points.list_changed.replace(false) {
            self.refresh();
        }
    }

    fn change_channel(self: &Rc<Self>, key: &Profile, name: &str, restore: bool) -> bool {
        let Some(channel) = Channel::named(Platform::Twitch, name) else {
            return false;
        };
        if self.shown_twitch_profile().as_ref() != Some(key)
            || self.program.borrow()[self.account_index()].saved.prefs.removed.contains(name) != restore
        {
            return false;
        }
        let focused = self.selected.borrow().as_ref() == Some(&channel);
        let partner = self.display_catalog.borrow().contains(&channel);
        if !self.set_twitch_option(key, |pref| {
            if restore {
                pref.removed.remove(name);
                if !partner {
                    pref.added.insert(name.to_owned());
                }
            } else {
                pref.added.remove(name);
                pref.favorites.remove(name);
                pref.excluded.remove(name);
                pref.removed.insert(name.to_owned());
            }
        }) {
            return false;
        }
        if !restore {
            self.manual.borrow_mut()[self.account_index()].retain(|c| c != &channel);
            if focused {
                self.selected.take();
                self.invalidate_chat_balance();
                self.forget_saved_selection(key.account);
                self.show_selection(false);
            }
        }
        true
    }

    fn setup_channel_tools(self: &Rc<Self>) {
        let tools = &self.channel_tools;
        let platform = Platform::Twitch;
        let caption = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        caption.append(&platform.icon());
        let brand = label(platform.title(), "lives-platform-name");
        brand.set_hexpand(true);
        brand.set_ellipsize(gtk::pango::EllipsizeMode::End);
        caption.append(&brand);
        tools.chevron.set_size_request(24, 24);
        tools.chevron.set_valign(gtk::Align::Center);
        tools.chevron.add_css_class("tw-chevron");
        tools.chevron.set_margin_start(2 * (24 + 4) - 4);
        caption.append(&tools.chevron);
        let header = &tools.disclosure;
        header.set_child(Some(&caption));
        header.add_css_class("lives-platform");
        header.add_css_class(platform.class());
        header.set_cursor_from_name(Some("pointer"));
        header.update_property(&[gtk::accessible::Property::Label(platform.title())]);
        let weak = Rc::downgrade(self);
        header.connect_clicked(move |button| {
            if let Some(page) = weak.upgrade().filter(|_| button.is_mapped()) {
                let expanded = &page.expanded[platform.index()];
                expanded.set(!expanded.get());
                page.refresh();
            }
        });
        tools.accordion.add_css_class("tw-accordion");
        tools.accordion.set_child(Some(header));

        let search = &tools.search;
        tools.bar.set_spacing(6);
        tools.bar.add_css_class("tw-channel-tools");
        search.set_hexpand(true);
        search.add_css_class("search");
        search.set_icon_from_icon_name(gtk::EntryIconPosition::Primary, Some("system-search-symbolic"));
        search.set_width_chars(3);
        search.set_max_width_chars(12);
        search.set_placeholder_text(Some("Buscar canal"));
        search.update_property(&[gtk::accessible::Property::Label("Buscar canal")]);
        let weak = Rc::downgrade(self);
        search.connect_changed(move |_| {
            if let Some(page) = weak.upgrade() {
                page.channel_tools.filter();
            }
        });
        tools.bar.append(search);
        let restore = &tools.restore;
        let caption = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        caption.append(&gtk::Image::from_icon_name("edit-undo-symbolic"));
        tools.restore_label.set_label("Restaurar");
        tools.restore_label.add_css_class("tw-restore-label");
        tools.restore_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        caption.append(&tools.restore_label);
        restore.set_child(Some(&caption));
        restore.add_css_class("tw-restore");
        restore.set_cursor_from_name(Some("pointer"));
        restore.set_tooltip_text(Some("Restaurar canais removidos"));
        restore.update_property(&[gtk::accessible::Property::Label(
            "Restaurar canais removidos",
        )]);
        let pop = gtk::Popover::new();
        pop.add_css_class("tw-panel");
        pop.set_has_arrow(false);
        let weak = Rc::downgrade(self);
        pop.connect_show(move |pop| {
            if let Some(page) = weak.upgrade() {
                page.fill_removed_channels(pop);
            }
        });
        pop.connect_closed(|pop| {
            if !pop.is_visible() {
                pop.set_child(gtk::Widget::NONE);
            }
        });
        restore.set_popover(Some(&pop));
        tools.bar.append(restore);

        let refresh = &tools.refresh;
        refresh.set_icon_name("view-refresh-symbolic");
        refresh.add_css_class("tw-channel-refresh");
        refresh.set_cursor_from_name(Some("pointer"));
        refresh.set_tooltip_text(Some("Atualizar saldos"));
        refresh.update_property(&[gtk::accessible::Property::Label("Atualizar saldos")]);
        refresh.set_halign(gtk::Align::End);
        refresh.set_valign(gtk::Align::Center);
        let weak = Rc::downgrade(self);
        refresh.connect_clicked(move |b| {
            if let Some(page) = weak.upgrade()
                && b.is_mapped()
                && let Some(key) = page.shown_twitch_profile()
                && page.channel_tools.profile.borrow().as_ref() == Some(&key)
            {
                for live in page.program.borrow_mut()[page.account_index()].channels.values_mut() {
                    live.shop_checked = None;
                }
                page.points.request_refresh();
            }
        });
    }

    pub(super) fn sync_channel_tools(&self) {
        let tools = &self.channel_tools;
        tools.rows.borrow_mut().clear();
        let visible = idleterino::enabled() && self.filter.get() != Some(Platform::Kick);
        tools.bar.set_visible(visible);
        tools.accordion.set_visible(visible);
        let open = self.expanded[Platform::Twitch.index()].get();
        tools.disclosure.update_state(&[gtk::accessible::State::Expanded(Some(open))]);
        tools.chevron.set_center_widget(Some(&channel_icon(ChannelIcon::Chevron(open))));
        tools.refresh.set_visible(visible);
        self.twitch_menu.set_visible(visible);
        let profile = self.shown_twitch_profile();
        if tools.profile.replace(profile.clone()) != profile {
            tools.restore.popdown();
            tools.search.set_text("");
        }
        tools.refresh.set_sensitive(profile.is_some());
        tools.restore.set_sensitive(
            profile.is_some()
                && !self.program.borrow()[self.account_index()]
                    .saved
                    .prefs
                    .removed
                    .is_empty(),
        );
    }

    fn fill_removed_channels(self: &Rc<Self>, pop: &gtk::Popover) {
        let Some(key) = self
            .shown_twitch_profile()
            .filter(|p| self.channel_tools.profile.borrow().as_ref() == Some(p))
        else {
            pop.popdown();
            return;
        };
        let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let list = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::External)
            .min_content_width(190)
            .max_content_height(230)
            .propagate_natural_height(true)
            .child(&list)
            .build();
        let removed = &self.program.borrow()[self.account_index()]
            .saved
            .prefs
            .removed;
        if removed.len() > 1 {
            let search = gtk::SearchEntry::new();
            search.set_placeholder_text(Some("Buscar canal removido"));
            search.update_property(&[gtk::accessible::Property::Label("Buscar canal removido")]);
            let list = list.clone();
            search.connect_changed(move |entry| {
                let query = entry.text().trim().to_ascii_lowercase();
                let mut child = list.first_child();
                while let Some(widget) = child {
                    child = widget.next_sibling();
                    if let Some(button) = widget.downcast_ref::<gtk::Button>() {
                        button
                            .set_visible(button.label().is_some_and(|text| text.contains(&query)));
                    }
                }
            });
            body.append(&search);
        }
        body.append(&scroll);
        pop.set_child(Some(&body));
        for name in removed {
            let button = gtk::Button::with_label(name);
            let title = format!("Restaurar {name}");
            button.set_tooltip_text(Some(&title));
            button.update_property(&[gtk::accessible::Property::Label(&title)]);
            let name = name.clone();
            let key = key.clone();
            let weak = Rc::downgrade(self);
            button.connect_clicked(move |b| {
                if let Some(page) = weak.upgrade()
                    && b.is_mapped()
                    && page.channel_tools.restore.is_active()
                    && page.change_channel(&key, &name, true)
                {
                    page.channel_tools.restore.popdown();
                }
            });
            list.append(&button);
        }
    }

    fn channel_actions(self: &Rc<Self>, line: &gtk::Box, slug: &str) {
        let Some(profile) = self.channel_tools.profile.borrow().clone() else {
            return;
        };
        let accounts = self.program.borrow();
        let prefs = &accounts[self.account_index()].saved.prefs;
        for (icon, title, class, favorite, active) in [
            (
                ChannelIcon::Pin,
                "Fixar",
                "tw-pin",
                true,
                prefs.favorites.contains(slug),
            ),
            (
                ChannelIcon::Skip,
                "Pular",
                "tw-skip",
                false,
                prefs.excluded.contains(slug),
            ),
        ] {
            let button = gtk::ToggleButton::new();
            button.set_active(active);
            button.set_child(Some(&channel_icon(icon)));
            button.add_css_class("tw-channel-action");
            button.add_css_class(class);
            button.set_valign(gtk::Align::Center);
            button.set_cursor_from_name(Some("pointer"));
            let action = format!("{title} {slug}");
            button.set_tooltip_text(Some(&action));
            button.update_property(&[gtk::accessible::Property::Label(&action)]);
            let weak = Rc::downgrade(self);
            let key = profile.clone();
            let name = slug.to_owned();
            button.connect_toggled(move |b| {
                // Either preference rebuilds the rows on success. A rollback also emits toggled.
                if b.is_active() == active {
                    return;
                }
                let saved = weak.upgrade().is_some_and(|page| {
                    b.is_mapped()
                        && b.is_ancestor(&page.list)
                        && page.set_twitch_option(&key, |prefs| {
                            let set = if favorite {
                                &mut prefs.favorites
                            } else {
                                &mut prefs.excluded
                            };
                            if active {
                                set.remove(&name);
                            } else {
                                set.insert(name.clone());
                            }
                        })
                });
                if !saved {
                    b.set_active(active);
                }
            });
            line.append(&button);
        }
        let remove = gtk::Button::new();
        remove.set_child(Some(&channel_icon(ChannelIcon::Remove)));
        remove.set_valign(gtk::Align::Center);
        remove.add_css_class("tw-channel-action");
        remove.add_css_class("tw-remove");
        remove.set_cursor_from_name(Some("pointer"));
        let action = format!("Remover {slug}");
        remove.set_tooltip_text(Some(&action));
        remove.update_property(&[gtk::accessible::Property::Label(&action)]);
        let weak = Rc::downgrade(self);
        let name = slug.to_owned();
        remove.connect_clicked(move |b| {
            if let Some(page) = weak
                .upgrade()
                .filter(|p| b.is_mapped() && b.is_ancestor(&p.list))
            {
                page.change_channel(&profile, &name, false);
            }
        });
        line.append(&remove);
    }

    pub(super) fn append_twitch_line(
        self: &Rc<Self>,
        item: &gtk::Box,
        row: &gtk::Box,
        slug: &str,
        stats: &gtk::Box,
    ) {
        item.add_css_class("tw-channel");
        row.set_hexpand(true);
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        line.add_css_class("tw-channel-line");
        line.set_hexpand(false);
        self.channel_tools.layout_row(item, &line);
        stats.set_valign(gtk::Align::Center);
        line.append(stats);
        let detail = label("", "twitch-channel-detail");
        detail.set_ellipsize(gtk::pango::EllipsizeMode::End);
        row.append(&detail);
        // The selection button and the balance already have their own action/amount hints.
        let title = self
            .selection_buttons
            .borrow()
            .last()
            .filter(|(channel, _)| channel.platform == Platform::Twitch && channel.name == slug)
            .and_then(|(_, button)| button.child())
            .or_else(|| item.first_child());
        if let Some(title) = title {
            detail
                .bind_property("tooltip-text", &title, "tooltip-text")
                .sync_create()
                .build();
        }
        self.twitch_details
            .borrow_mut()
            .insert(slug.to_owned(), detail);
        self.update_twitch_detail(slug);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        buttons.set_hexpand(true);
        buttons.set_halign(gtk::Align::End);
        self.channel_actions(&buttons, slug);
        buttons.set_visible(buttons.first_child().is_some());
        line.append(&buttons);
        item.append(&line);
        self.channel_tools
            .rows
            .borrow_mut()
            .push((slug.to_owned(), item.clone(), line));
    }

    pub(super) fn append_saved_twitch_channels(self: &Rc<Self>) {
        if self.channel_tools.profile.borrow().is_none() {
            return;
        }
        let accounts = self.program.borrow();
        let prefs = &accounts[self.account_index()].saved.prefs;
        for slug in prefs.favorites.union(&prefs.excluded) {
            if prefs.removed.contains(slug) || self.twitch_details.borrow().contains_key(slug) {
                continue;
            }
            let item = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let name = label(slug, "lives-name");
            name.set_ellipsize(gtk::pango::EllipsizeMode::End);
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            name.set_hexpand(true);
            row.append(&name);
            item.append(&row);
            let status = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            let caption = label("Fora da lista", "lives-caption");
            caption.set_ellipsize(gtk::pango::EllipsizeMode::End);
            status.append(&caption);
            self.append_twitch_line(&item, &row, slug, &status);
            self.list.append(&item);
        }
    }

    fn watching_twitch(&self, slug: &str) -> bool {
        let account = self.shown_account.get();
        self.loaded_channel
            .borrow()
            .as_ref()
            .is_some_and(|c| c.platform == Platform::Twitch && c.name == slug)
            || self
                .direct_players
                .try_borrow()
                .is_ok_and(|v| v.contains_key(&(account, format!("https://www.twitch.tv/{slug}"))))
    }
    pub(super) fn sort_twitch_rows(&self, items: &mut [(&Channel, bool)]) {
        if self.shown_twitch_profile().is_none() {
            return;
        }
        let accounts = self.program.borrow();
        let a = &accounts[self.account_index()];
        items.sort_by_cached_key(|(ch, live)| {
            let data = a.channels.get(&ch.name);
            (
                !(a.saved.prefs.favorites.contains(&ch.name) || data.is_some_and(|v| v.tier > 0)),
                !self.watching_twitch(&ch.name),
                !*live,
                Reverse(data.and_then(|v| v.balance).unwrap_or_default()),
            )
        });
    }
    pub(super) fn update_twitch_details(&self) {
        for slug in self.twitch_details.borrow().keys() {
            self.update_twitch_detail(slug);
        }
    }
    pub(super) fn update_twitch_detail(&self, slug: &str) {
        let data = if self.shown_twitch_profile().is_some() {
            let states = self.program.borrow();
            channel_detail(
                &states[self.account_index()],
                slug,
                self.watching_twitch(slug),
                Instant::now(),
            )
        } else {
            ChannelDetail::default()
        };
        for slot in &self.previews {
            if slot.footer.caption.text() == slug && slot.footer.root.is_visible() {
                let covered = self.video_cover.is_visible()
                    && self.loaded_channel.borrow().as_ref().is_some_and(|c| c.name == slug);
                let visible = self.root.is_mapped() && self.twitch_pair.get() && !covered;
                if visible {
                    slot.footer.set_metrics(&data.metrics, &data.compact);
                } else {
                    slot.footer.set_metrics("", "");
                }
            }
        }
        let rows = self.twitch_details.borrow();
        let Some(detail) = rows.get(slug) else { return };
        detail.set_visible(!data.notices.is_empty());
        let hint = (!data.tooltip.is_empty()).then_some(data.tooltip.as_str());
        if detail.tooltip_text().as_deref() != hint {
            detail.set_tooltip_text(hint);
        }
        if detail.text().as_str() != data.notices {
            detail.set_text(&data.notices);
        }
    }
}

#[derive(Default)]
struct ChannelDetail {
    notices: String,
    tooltip: String,
    metrics: String,
    compact: String,
}

fn channel_detail(a: &Account, slug: &str, watching: bool, now: Instant) -> ChannelDetail {
    let prefs = &a.saved.prefs;
    let mut parts = vec![];
    let mut metrics = vec![];
    let mut compact = vec![];
    let mut activity = vec![];
    let mut brief = vec![];
    if prefs.excluded.contains(slug) {
        parts.push("Fora do Auto".into());
    }
    let channel = a.channels.get(slug);
    if let Some(ch) = channel {
        if ch.chest {
            parts.push("Baú grátis".into());
        }
        if ch.tier != 0 {
            parts.push(if ch.tier <= 3 {
                format!("Sub {}", ch.tier)
            } else {
                "Sub".into()
            });
        }
        if let Some(change) = ch.changed_price(now) {
            parts.push(format!("Novo preço · {change}"));
        }
        if ch.points_disabled {
            parts.push("Pontos desativados".into());
        }
    }
    let mut tooltip = parts.clone();
    if let Some(ch) = channel {
        if ch.gain_shown > 0
            && (prefs.gains == Gains::Always || prefs.gains == Gains::Watching && watching)
        {
            let gain = format!("+{} pts", grouped_digits(ch.gain_shown));
            tooltip.push(gain.clone());
            brief.push(gain.clone());
            activity.push(gain);
        }
        if !watching && let Some(end) = ch.cooling.filter(|t| *t > now) {
            let cooldown = format!(
                "Volta em {} min",
                end.saturating_duration_since(now).as_secs().div_ceil(60)
            );
            tooltip.push(cooldown.clone());
            parts.push(cooldown);
        }
        if watching && ch.balance.is_some() && !ch.points_disabled {
            // goal() falls back to estimates for missing prices. Only display confirmed offers.
            let offers = ch.current_offers(now);
            let target = prefs.target();
            let priced = match target {
                Some(package) => offers.iter().any(|o| o.available && o.package == package),
                None => KINDS.iter().all(|kind| {
                    offers.iter().any(|o| o.available && o.package.kind == *kind)
                }),
            };
            if priced {
                let (_, left) = ch.goal(target, now);
                let estimate = format!(
                    "{} pts · ~{} min",
                    grouped_digits(left),
                    ch.minutes_left(left)
                );
                tooltip.push(format!("Meta em {estimate}"));
                let verb = if left == 1 { "Falta" } else { "Faltam" };
                metrics.push(format!("{verb} {estimate}"));
                compact.push(format!("{} pts · ~{}m", grouped_digits(left), ch.minutes_left(left)));
            }
        }
        let minutes = ch.watched.as_secs() / 60;
        if minutes > 0 {
            let video = format!("{minutes} min de vídeo");
            tooltip.push(video.clone());
            brief.push(format!("{minutes} min"));
            activity.push(video);
        }
    }
    if watching && !activity.is_empty() {
        metrics.push(activity.join(" · "));
        compact.push(brief.join(" · "));
    }
    ChannelDetail {
        notices: parts.join("  ·  "),
        tooltip: tooltip.join("  ·  "),
        metrics: metrics.join("\n"),
        compact: compact.join("\n"),
    }
}

#[test]
fn twitch_preview_metrics_follow_balance_preferences_and_confirmed_prices() {
    use std::time::Duration;

    let now = Instant::now();
    let mut account = Account::default();
    let package = Package { kind: program::Kind::Xp, hours: 1 };
    account.saved.prefs.target = Some(package);
    let ch = account.channels.entry("alpha".into()).or_default();
    ch.balance = Some(20);
    ch.gain_shown = 10;
    ch.watched = Duration::from_secs(299);
    ch.chest = true;
    ch.offers_at = Some(now);
    ch.offers.push(program::Offer {
        package,
        cost: 300,
        available: true,
        title: "XP".into(),
    });
    let detail = channel_detail(&account, "alpha", true, now);
    assert_eq!(detail.notices, "Baú grátis");
    assert_eq!(detail.compact, "280 pts · ~140m\n+10 pts · 4 min");
    assert_eq!(detail.metrics, "Faltam 280 pts · ~140 min\n+10 pts · 4 min de vídeo");
    assert_eq!(detail.tooltip, "Baú grátis  ·  +10 pts  ·  Meta em 280 pts · ~140 min  ·  4 min de vídeo");
    assert!(!channel_detail(&account, "alpha", false, now).tooltip.contains("+10"));
    account.saved.prefs.gains = Gains::Always;
    let idle = channel_detail(&account, "alpha", false, now);
    assert!(idle.tooltip.contains("+10 pts") && idle.metrics.is_empty());
    account.saved.prefs.gains = Gains::Never;
    account.channels.get_mut("alpha").unwrap().balance = Some(30);
    assert_eq!(channel_detail(&account, "alpha", true, now).metrics,
        "Faltam 270 pts · ~135 min\n4 min de vídeo");
    let expired = now + Duration::from_secs(181);
    assert_eq!(channel_detail(&account, "alpha", true, expired).metrics, "4 min de vídeo");
    assert!(channel_detail(&account, "beta", true, now).metrics.is_empty());
}

// Idleterino twitch.js:326–346,450–460,546,594. Notices contain no chat text.
#[derive(Clone, Copy)]
pub(super) enum Jump {
    Chat,
    Store,
}
pub(super) struct Notice {
    pub(super) text: String,
    channel: String,
    action: Option<Jump>,
    owner: std::rc::Weak<()>,
}
impl LivesPage {
    pub(crate) fn attach_twitch_feed(self: &Rc<Self>, alerts: &gtk::Box, lives: &gtk::Button) {
        self.twitch_feed
            .set_selection_mode(gtk::SelectionMode::None);
        self.twitch_feed.add_css_class("twitch-alerts");
        let weak = Rc::downgrade(self);
        let nav = lives.downgrade();
        self.twitch_feed.connect_row_activated(move |list, row| {
            let Some(page) = weak
                .upgrade()
                .filter(|_| row.is_mapped() && row.is_ancestor(list))
            else {
                return;
            };
            let Some(index) = usize::try_from(row.index())
                .ok()
                .and_then(|i| i.checked_sub(1))
            else {
                return;
            };
            let Some(profile) = page.shown_twitch_profile() else {
                return;
            };
            let (action, target) = {
                let states = page.program.borrow();
                let Some(event) = states[page.account_index()].notices.get(index) else {
                    return;
                };
                let Some(action) = event.action else { return };
                let Some(target) = page
                    .store_target(profile.account, &event.channel)
                    .filter(|t| event.owner.ptr_eq(&Rc::downgrade(&t.owner)))
                else {
                    return;
                };
                (action, target)
            };
            let Some(nav) = nav
                .upgrade()
                .filter(|_| target.checked(&page, || ()).is_some())
            else {
                return;
            };
            nav.emit_clicked();
            if !page.root.is_mapped()
                || page.shown_twitch_profile().as_ref() != Some(&profile)
                || !target.current(&page)
            {
                return;
            }
            if page.filter.get() != Some(Platform::Twitch) {
                page.tabs[1].emit_clicked();
            }
            match action {
                Jump::Store => {
                    page.twitch_alert_store.set(Some(target));
                    page.twitch_menu.popup();
                    page.twitch_alert_store.take();
                }
                Jump::Chat if page.selected.borrow().as_ref() != Some(&target.channel) => {
                    let button = page
                        .selection_buttons
                        .borrow()
                        .iter()
                        .find(|(c, _)| c == &target.channel)
                        .map(|(_, button)| button.clone());
                    if let Some(button) = button {
                        button.emit_clicked();
                    }
                }
                Jump::Chat => {}
            }
        });
        let scroll = gtk::ScrolledWindow::builder()
            .child(&self.twitch_feed)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::External)
            .build();
        alerts.append(&scroll);
        self.refresh_twitch_feed();
    }

    pub(super) fn twitch_notice(&self, account: u8, channel: &str, message: &str) {
        self.twitch_alert(account, channel, message, None);
    }

    pub(super) fn twitch_alert(
        &self,
        account: u8,
        channel: &str,
        message: &str,
        action: Option<Jump>,
    ) {
        let Ok(now) = gtk::glib::DateTime::now_local() else {
            return;
        };
        let Ok(stamp) = now.format("%H:%M") else {
            return;
        };
        let mut accounts = self.program.borrow_mut();
        let Some(state) = account
            .checked_sub(1)
            .and_then(|i| accounts.get_mut(usize::from(i)))
        else {
            return;
        };
        if state.file.is_none() {
            return;
        }
        let quiet = state.saved.prefs.quiet;
        state.notices.push_front(Notice {
            text: format!("{stamp}     {channel}   ·   {message}"),
            channel: channel.to_owned(),
            action,
            owner: Rc::downgrade(&state.owner),
        });
        state.notices.truncate(40);
        drop(accounts);
        if self
            .shown_twitch_profile()
            .is_some_and(|p| p.account == account)
        {
            if !quiet && self.root.is_mapped() {
                self.error.inform(&format!("{channel} · {message}"));
            }
            self.refresh_twitch_feed();
        }
    }

    // Idleterino renderer/app.js:53–82 and platforms/twitch.js:1417–1423.
    // Reuse the selected account's live readings. This surface never starts a player.
    fn twitch_home(&self) -> Option<TwitchHome> {
        let slot = self.account.get();
        let states = self.program.try_borrow().ok()?;
        let a = states.get(usize::from(slot.checked_sub(1)?))?;
        if slot != self.shown_account.get() {
            return None;
        }
        if a.generation != 0 {
            if !a.matches_owner(&self.twitch_owner(slot)?) {
                return None;
            }
        } else {
            if !self
                .auto_scope
                .borrow()
                .as_ref()
                .is_some_and(|(c, s)| *c == a.character && *s == a.session)
            {
                return None;
            }
            self.store_target(slot, a.partners.first()?)?;
        }
        let at = Instant::now();
        let mut playing = Vec::new();
        let mut total = 0u64;
        let mut known = 0usize;
        let mut saved = 0usize;
        // Playback can precede the next catalog tick after a channel is restored.
        let advancing = self.advancing_channels(slot, at);
        let live = a.partners.union(&advancing).count();
        if live == 0 {
            return None;
        }
        for slug in a.partners.union(&advancing) {
            let balance = a.channels.get(slug).and_then(|ch| {
                let points = ch.balance?;
                if ch.recent_balance(at).is_none() { saved += 1; }
                Some(points)
            });
            if let Some(n) = balance {
                total = total.saturating_add(n);
                known += 1;
            }
            if advancing.contains(slug) {
                playing.push(match balance {
                    Some(n) => format!("{slug}  ·  {} pts", grouped_digits(n)),
                    None => format!("{slug}  ·  Aguardando saldo"),
                });
            }
        }
        let n = playing.len();
        let sum = if known == 0 {
            "Aguardando saldo".into()
        } else {
            let suffix = if known < live { " parciais" } else { "" };
            format!("{} pts{suffix}", grouped_digits(total))
        };
        let gain = format!("+{} hoje", grouped_digits(a.earned_today()?));
        let mut details = vec![format!(
            "Twitch · Conta {slot}\n{n} em reprodução · {live} ao vivo"
        )];
        details.extend(playing);
        if saved == 0 {
            details.push(format!("Saldos atuais {known}/{live} · {gain}"));
        } else {
            details.push(format!("Saldos conhecidos {known}/{live} · {saved} em cache · {gain}"));
        }
        let auto = if self.auto.is_active() {
            "ligado"
        } else {
            "desligado"
        };
        let renewal = if a.saved.ledger.pending.is_some() {
            "em revisão"
        } else if !a.saved.prefs.automatic {
            "desligada"
        } else if (a.scope.is_none() && a.generation == 0) || self.rewards_on_hold() {
            "suspensa"
        } else {
            "ligada"
        };
        details.push(format!("Auto {auto} · Renovação de bônus {renewal}"));
        let now = rewards::now();
        for k in KINDS {
            if let Some(end) = a.display_end(k, now) {
                let mins = (end - now).div_ceil(60);
                details.push(format!(
                    "{} · {} h {:02} min",
                    k.label(),
                    mins / 60,
                    mins % 60
                ));
            }
        }
        Some(TwitchHome {
            playing: n,
            total: live,
            balance: sum,
            gain,
            details: details.join("\n"),
        })
    }

    // Render cached playback samples only; periodic point reads stay on the feed path.
    pub(crate) fn refresh_twitch_overview(&self) {
        let view = &self.twitch_overview;
        let Some(home) = self.twitch_home() else {
            if view.button.get_visible() || !view.total.text().is_empty() {
                view.button.set_visible(false);
                view.button.set_tooltip_text(None);
                view.button
                    .update_property(&[gtk::accessible::Property::Label("Abrir Lives")]);
                for label in [&view.playing, &view.total, &view.balance, &view.gain] {
                    label.set_text("");
                }
            }
            return;
        };
        let playing = home.playing.to_string();
        let total = format!("/{}", home.total);
        let mut changed = false;
        for (label, value) in [
            (&view.playing, playing.as_str()),
            (&view.total, total.as_str()),
            (&view.balance, home.balance.as_str()),
            (&view.gain, home.gain.as_str()),
        ] {
            if label.text() != value {
                label.set_text(value);
                changed = true;
            }
        }
        if changed {
            let name = format!(
                "Abrir Lives · Twitch, {} de {} em reprodução, {}, {}",
                home.playing, home.total, home.balance, home.gain,
            );
            view.button
                .update_property(&[gtk::accessible::Property::Label(&name)]);
        }
        if view.button.tooltip_text().as_deref() != Some(home.details.as_str()) {
            view.button.set_tooltip_text(Some(&home.details));
        }
        view.button.set_visible(true);
    }

    #[cfg(test)]
    pub(crate) fn fixture_alert_links(&self) -> (gtk::ListBox, gtk::MenuButton) {
        assert!(
            self.shown_twitch_profile().is_some(),
            "expected the current Twitch login"
        );
        self.twitch_alert(
            1,
            "beta",
            "Meta atingida · XP de 1 h por 300 pts",
            Some(Jump::Store),
        );
        self.twitch_alert(1, "alpha", "Mencionaram você no chat", Some(Jump::Chat));
        self.twitch_alert(1, "beta", "Sorteio anunciado no chat", Some(Jump::Chat));
        (self.twitch_feed.clone(), self.twitch_menu.clone())
    }

    pub(super) fn refresh_twitch_feed(&self) {
        self.refresh_twitch_overview();
        let list = &self.twitch_feed;
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        if self.shown_twitch_profile().is_none() {
            return;
        }
        let accounts = self.program.borrow();
        let state = &accounts[self.account_index()];
        if state.notices.is_empty() {
            return;
        }
        let title = gtk::ListBoxRow::new();
        title.set_activatable(false);
        title.set_child(Some(&heading(&format!(
            "Twitch  /  Conta {}",
            self.account.get()
        ))));
        list.append(&title);
        let owner = Rc::downgrade(&state.owner);
        for notice in &state.notices {
            let row = gtk::ListBoxRow::new();
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            let message = note(&notice.text);
            message.set_hexpand(true);
            line.append(&message);
            let action = notice.action.filter(|_| {
                notice.owner.ptr_eq(&owner) && state.partners.contains(&notice.channel)
            });
            row.set_activatable(action.is_some());
            row.set_focusable(action.is_some());
            if let Some(action) = action {
                let label = match action {
                    Jump::Chat => "Abrir chat",
                    Jump::Store => "Ver loja",
                };
                line.append(&super::label(label, "tw-link"));
                row.set_cursor_from_name(Some("pointer"));
            }
            row.set_child(Some(&line));
            list.append(&row);
        }
    }
}

// WebKit removes opaque website records. Never read login material or clear the shared profile.
async fn clear_account_twitch(session: &webkit6::NetworkSession) -> bool {
    use webkit6::WebsiteDataTypes as Data;
    let Some(manager) = session.website_data_manager() else {
        return false;
    };
    let types = Data::COOKIES
        | Data::LOCAL_STORAGE
        | Data::SESSION_STORAGE
        | Data::INDEXEDDB_DATABASES
        | Data::SERVICE_WORKER_REGISTRATIONS
        | Data::DOM_CACHE
        | Data::DISK_CACHE
        | Data::MEMORY_CACHE;
    let twitch = |r: &webkit6::WebsiteData| {
        r.name()
            .is_some_and(|n| n == "twitch.tv" || n.ends_with(".twitch.tv"))
    };
    let Ok(records) = manager.fetch_future(types).await else {
        return false;
    };
    let scoped: Vec<_> = records.into_iter().filter(twitch).collect();
    if scoped.is_empty() {
        return true;
    }
    if gtk::gio::GioFuture::new(&manager, move |m, cancel, send| {
        m.remove(
            types,
            &scoped.iter().collect::<Vec<_>>(),
            Some(cancel),
            move |res| send.resolve(res),
        );
    })
    .await
    .is_err()
    {
        return false;
    }
    manager
        .fetch_future(Data::COOKIES | Data::LOCAL_STORAGE | Data::INDEXEDDB_DATABASES)
        .await
        .is_ok_and(|after| !after.iter().any(twitch))
}
