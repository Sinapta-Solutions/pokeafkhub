// Idleterino renderer/app.js:293–378,433–468 and the installed version:496–552.
use super::program::{Account, Gains, HOURS, KINDS, Package, Preferences};
use super::*;
use std::{cmp::Reverse, time::Instant};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Profile {
    pub account: u8,
    pub(super) file: PathBuf,
    session: String,
    selection: u64,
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
        if self.points.viewer.borrow().as_deref() != Some(&a.viewer)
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
        let policy_changed = saved.order != a.saved.prefs.order
            || saved.hours != a.saved.prefs.hours
            || saved.enabled != a.saved.prefs.enabled
            || saved.excluded != a.saved.prefs.excluded;
        if policy_changed {
            a.saved.prefs.automatic = false;
            a.saved.prefs.authorized.clear();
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
        let sort = saved.favorites != a.saved.prefs.favorites;
        drop(states);
        if policy_changed && saved.automatic {
            self.twitch_menu.popdown();
            self.twitch_notice(
                profile.account,
                "Bônus",
                "Renovação pausada. Confira as novas opções.",
            );
        }
        if sort {
            self.refresh();
        } else {
            self.update_twitch_details();
        }
        true
    }

    pub(super) fn setup_twitch_menu(self: &Rc<Self>, header: &gtk::Overlay) {
        let menu = &self.twitch_menu;
        menu.set_icon_name("emblem-system-symbolic");
        menu.set_halign(gtk::Align::End);
        menu.set_valign(gtk::Align::Center);
        menu.set_margin_end(12);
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
        header.add_overlay(menu);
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
        section(&settings, "BAÚ E AVISOS");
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
        let channels = tab(&stack, "channels", "Canais");
        self.channel_options(&channels, &profile, &prefs);
        let rewards = tab(&stack, "bonus", "Bônus");
        self.fill_twitch_rewards(&rewards, &profile);
        let history = tab(&stack, "history", "Histórico");
        self.history_options(&history, &profile);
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

    fn channel_options(self: &Rc<Self>, body: &gtk::Box, profile: &Profile, prefs: &Preferences) {
        let search = gtk::SearchEntry::new();
        search.set_placeholder_text(Some("Buscar canal"));
        body.append(&search);
        caption(
            body,
            "Fixe um canal na lista ou tire-o do rodízio. A escolha manual continua disponível.",
        );
        let list = gtk::Box::new(gtk::Orientation::Vertical, 6);
        body.append(&list);
        let mut names: Vec<_> = self
            .selection_buttons
            .borrow()
            .iter()
            .filter(|(c, _)| c.platform == Platform::Twitch)
            .map(|(c, _)| c.name.clone())
            .collect();
        for c in self
            .display_catalog
            .borrow()
            .iter()
            .chain(&self.manual.borrow()[self.account_index()])
            .filter(|c| c.platform == Platform::Twitch)
        {
            if !names.contains(&c.name) {
                names.push(c.name.clone());
            }
        }
        for name in prefs.excluded.iter().chain(&prefs.favorites) {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        let mut rows = vec![];
        for slug in names {
            let item = row(&list, &slug);
            for (title, favorite, active) in [
                ("Fixar", true, prefs.favorites.contains(&slug)),
                ("Pular", false, prefs.excluded.contains(&slug)),
            ] {
                let b = gtk::ToggleButton::with_label(title);
                b.set_active(active);
                b.update_property(&[gtk::accessible::Property::Label(&format!("{title} {slug}"))]);
                let weak = Rc::downgrade(self);
                let k = profile.clone();
                let name = slug.clone();
                b.connect_toggled(move |btn| {
                    if let Some(p) = weak
                        .upgrade()
                        .filter(|p| btn.is_mapped() && p.twitch_menu.is_active())
                    {
                        p.set_twitch_option(&k, |pref| {
                            let keys = if favorite {
                                &mut pref.favorites
                            } else {
                                &mut pref.excluded
                            };
                            if btn.is_active() {
                                keys.insert(name.clone());
                            } else {
                                keys.remove(&name);
                            }
                        });
                    }
                });
                item.append(&b);
            }
            rows.push((slug, item));
        }
        search.connect_search_changed(move |input| {
            let query = input.text().trim().to_ascii_lowercase();
            for (slug, row) in &rows {
                row.set_visible(slug.contains(&query));
            }
        });
        let refresh = gtk::Button::with_label("Atualizar saldos");
        let weak = Rc::downgrade(self);
        let key = profile.clone();
        refresh.connect_clicked(move |b| {
            if let Some(page) = weak
                .upgrade()
                .filter(|p| b.is_mapped() && p.shown_twitch_profile().as_ref() == Some(&key))
            {
                page.points.request_refresh();
                page.twitch_menu.popdown();
            }
        });
        body.append(&refresh);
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
        let rows = self.twitch_details.borrow();
        let Some(detail) = rows.get(slug) else { return };
        if self.shown_twitch_profile().is_none() {
            detail.set_visible(false);
            return;
        }
        let states = self.program.borrow();
        let a = &states[self.account_index()];
        let watching = self.watching_twitch(slug);
        let text = channel_detail(a, slug, watching, Instant::now());
        detail.set_visible(!text.is_empty());
        detail.set_tooltip_text((!text.is_empty()).then_some(text.as_str()));
        if detail.text().as_str() != text {
            detail.set_text(&text);
        }
    }
}
fn channel_detail(a: &Account, slug: &str, watching: bool, now: Instant) -> String {
    let prefs = &a.saved.prefs;
    let mut parts = vec![];
    if prefs.favorites.contains(slug) {
        parts.push("★".to_owned());
    }
    if prefs.excluded.contains(slug) {
        parts.push("Fora do Auto".into());
    }
    if let Some(ch) = a.channels.get(slug) {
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
        if ch.points_disabled {
            parts.push("Pontos desativados".into());
        }
        if ch.gain_shown > 0
            && (prefs.gains == Gains::Always || prefs.gains == Gains::Watching && watching)
        {
            parts.push(format!("+{} pts", grouped_digits(ch.gain_shown)));
        }
        if !watching && let Some(end) = ch.cooling.filter(|t| *t > now) {
            parts.push(format!(
                "Volta em {} min",
                end.saturating_duration_since(now).as_secs().div_ceil(60)
            ));
        }
        if watching && ch.balance.is_some() && !ch.points_disabled {
            let (_, left) = ch.goal(prefs.target(), now);
            parts.push(format!(
                "Meta em {} pts{} · ~{} min",
                grouped_digits(left),
                if ch.current_offers(now).is_empty() {
                    " (est.)"
                } else {
                    ""
                },
                ch.minutes_left(left)
            ));
        }
    }
    parts.join("  ·  ")
}

// Keep only short, local events. Chat contents are never carried into this list.
impl LivesPage {
    pub(crate) fn attach_twitch_feed(&self, alerts: &gtk::Box) {
        let scroll = gtk::ScrolledWindow::builder()
            .child(&self.twitch_feed)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        alerts.append(&scroll);
        self.refresh_twitch_feed();
    }

    pub(super) fn twitch_notice(&self, account: u8, channel: &str, message: &str) {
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
        state
            .notices
            .push_front((stamp.to_string(), channel.into(), message.into()));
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

    pub(super) fn refresh_twitch_feed(&self) {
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
        list.append(&heading(&format!(
            "Twitch  /  Conta {}",
            self.account.get()
        )));
        for (time, channel, message) in &state.notices {
            list.append(&note(&format!("{time}     {channel}   ·   {message}")));
        }
    }
}
