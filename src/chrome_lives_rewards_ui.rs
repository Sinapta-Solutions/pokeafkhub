// Idleterino: queueRedeemAll and autoBonusTick. Keep free chests independent.
// A subscription to renewals is always scoped to the displayed channels and prices.
use super::{
    options::{Profile, caption, row, section},
    program::{Account, Package},
    rewards::{Purchase, Resolution},
    *,
};
use std::time::Instant;

fn renewal_prices(a: &Account) -> Vec<Purchase> {
    let p = &a.saved.prefs;
    a.all_offers(Instant::now())
        .into_iter()
        .filter(|item| {
            let kind = item.offer.package.kind as usize;
            p.enabled[kind] && !p.excluded.contains(&item.slug)
        })
        .collect()
}

fn package_label(p: Package) -> String {
    format!("{} · {} h", p.kind.label(), p.hours)
}

impl LivesPage {
    pub(super) fn rewards_on_hold(&self) -> bool {
        self.auto_dir.as_ref().is_none_or(|dir| {
            !matches!(
                dir.join("twitch-bonus/validation-only").try_exists(),
                Ok(false)
            )
        })
    }

    pub(super) fn fill_twitch_rewards(self: &Rc<Self>, body: &gtk::Box, profile: &Profile) {
        let states = self.program.borrow();
        let a = &states[self.account_index()];
        let prefs = &a.saved.prefs;
        section(body, "BÔNUS DE LIVE");
        if !a.recent_redemptions.is_empty() {
            let line = row(body, "Últimos resgates");
            let owner = a.owner.clone();
            self.reward_button(&line, profile, "Limpar lista", move |page, _| {
                let mut states = page.program.borrow_mut();
                let a = &mut states[page.account_index()];
                if Rc::ptr_eq(&owner, &a.owner) {
                    a.recent_redemptions.clear();
                    drop(states);
                    page.twitch_menu.popdown();
                }
            });
            for item in &a.recent_redemptions {
                caption(body, item);
            }
        }
        let hold = self.rewards_on_hold();
        if self.rewards.busy.get() || !self.rewards.waiting.borrow().is_empty() {
            caption(
                body,
                "Resgate em andamento. Confira o resultado em Alertas.",
            );
            let count = self
                .rewards
                .waiting
                .borrow()
                .iter()
                .filter(|entry| entry.manual.as_ref() == Some(profile))
                .count();
            if count > 0 {
                self.reward_button(
                    body,
                    profile,
                    &format!("Cancelar pendentes ({count})"),
                    |page, key| {
                        if page.cancel_twitch_queue(key) {
                            page.twitch_notice(
                                key.account,
                                "Bônus",
                                "Pedidos em espera cancelados",
                            );
                        }
                        page.twitch_menu.popdown();
                    },
                );
            }
            if prefs.automatic {
                self.stop_renewals(body, profile);
            }
            return;
        }
        if let Some(attempt) = a.saved.ledger.pending.clone() {
            section(body, "CONFERIR RESGATE");
            caption(body, &attempt.order.label());
            caption(
                body,
                "Sem confirmação. Confira na Twitch. Nenhum pedido será repetido durante a revisão.",
            );
            for (title, decision) in [
                ("Foi resgatado", Resolution::Reported),
                ("Não foi resgatado", Resolution::Cancelled),
            ] {
                let pending = attempt.clone();
                self.reward_button(body, profile, title, move |page, key| {
                    if page.rewards.busy.get() {
                        return;
                    }
                    let mut states = page.program.borrow_mut();
                    let a = &mut states[page.account_index()];
                    let ok = a.resolve(&pending, decision);
                    drop(states);
                    page.twitch_menu.popdown();
                    if ok {
                        page.twitch_notice(
                            key.account,
                            "Bônus",
                            "Registro conferido. Nenhum ponto foi gasto nesta revisão.",
                        )
                    } else {
                        page.error
                            .show("O resgate continua em revisão.", "Confira o histórico.")
                    }
                });
            }
            return;
        }
        if a.write_failed {
            caption(body, "Armazenamento indisponível. Resgates pausados.");
            return;
        }
        if hold {
            caption(
                body,
                "Modo de teste. A consulta de preços continua disponível e o gasto de pontos está suspenso.",
            );
        }
        if !a.partners.is_empty() {
            let stores: Vec<_> = a.partners.iter().cloned().collect();
            let owner = a.owner.clone();
            let list = body.downgrade();
            self.reward_button(
                body,
                profile,
                "Ver lojas em sequência",
                move |page, key| {
                    if let Some(body) = list.upgrade() {
                        page.show_twitch_store(&body, key, &owner, &stores);
                    }
                },
            );
        }
        let at = Instant::now();
        let prices = a.all_offers(at);
        self.sleep_stores(body, profile, a, &prices, at);
        if prices.is_empty() {
            caption(body, "Aguardando os preços no chat dos canais parceiros.");
        } else {
            self.offer_selector(body, profile, a, &prices, hold);
        }
        section(body, "RENOVAÇÃO AUTOMÁTICA");
        if prefs.automatic {
            caption(
                body,
                "Ativa com Auto de vídeo. Uma mudança nas opções pausa a renovação.",
            );
            self.stop_renewals(body, profile);
        } else {
            caption(
                body,
                "Desligada. Com Auto ativo, renova quando faltam até 5 minutos. Prioridades maiores têm reserva de pontos.",
            );
        }
        caption(body, "Escolha os bônus, a duração e a prioridade no painel Bônus de live.");
        self.copy_package_options(body, profile, &states[..]);
    }

    pub(super) fn review_renewal(self: &Rc<Self>, button: &gtk::Button, profile: &Profile) {
        let states = self.program.borrow();
        let a = &states[self.account_index()];
        if self.rewards_on_hold()
            || a.write_failed
            || a.saved.ledger.pending.is_some()
            || self.rewards.busy.get()
            || !self.rewards.waiting.borrow().is_empty()
        {
            self.error.show(
                "Renovação indisponível.",
                "Confira os resgates em Opções da Twitch.",
            );
            return;
        }
        let prices = renewal_prices(a);
        if prices.is_empty() {
            self.error.show(
                "Nenhum preço disponível.",
                "Selecione um bônus com oferta disponível.",
            );
            return;
        }
        let revision = a.revision;
        let owner = a.owner.clone();
        let key = profile.clone();
        drop(states);
        let pop = gtk::Popover::new();
        pop.add_css_class("tw-panel");
        pop.set_parent(button);
        pop.connect_closed(|p| p.unparent());
        let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
        section(&body, "AUTORIZAR RENOVAÇÃO");
        caption(
            &body,
            "Com o Auto de vídeo ligado, a Twitch poderá descontar estes valores em cada renovação. Se faltar o pacote escolhido, o Hub usa a duração autorizada mais próxima.",
        );
        let list = gtk::Box::new(gtk::Orientation::Vertical, 4);
        for item in &prices {
            caption(&list, &item.label());
        }
        body.append(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vscrollbar_policy(gtk::PolicyType::External)
                .propagate_natural_height(true)
                .max_content_height(190)
                .child(&list)
                .build(),
        );
        let ok = gtk::Button::with_label("Ativar com estes preços");
        ok.set_cursor_from_name(Some("pointer"));
        ok.add_css_class("tw-emphasis");
        let weak = Rc::downgrade(self);
        let panel = pop.downgrade();
        ok.connect_clicked(move |b| {
            let (Some(p), Some(pop)) = (weak.upgrade(), panel.upgrade()) else {
                return;
            };
            if !b.is_mapped() || !pop.is_visible() || !b.is_sensitive() {
                return;
            }
            pop.popdown();
            if p.shown_twitch_profile().as_ref() != Some(&key) {
                return;
            }
            let valid = {
                let states = p.program.borrow();
                let a = &states[p.account_index()];
                Rc::ptr_eq(&a.owner, &owner)
                    && a.revision == revision
                    && a.saved.ledger.pending.is_none()
                    && !a.saved.prefs.automatic
                    && !a.write_failed
                    && prices == renewal_prices(a)
            };
            if !valid
                || p.rewards_on_hold()
                || p.rewards.busy.get()
                || !p.rewards.waiting.borrow().is_empty()
            {
                p.error
                    .show("As ofertas mudaram.", "Confira os preços novamente.");
                return;
            }
            if p.set_twitch_option(&key, |s| {
                s.authorized = prices.clone();
                s.automatic = true;
            }) {
                p.refresh_dashboard();
                p.twitch_notice(
                    key.account,
                    "Bônus",
                    "Renovação automática permitida com Auto de vídeo",
                );
                p.rewards.checked.set(None);
            }
        });
        body.append(&ok);
        let cancel = gtk::Button::with_label("Cancelar");
        cancel.set_cursor_from_name(Some("pointer"));
        let panel = pop.downgrade();
        cancel.connect_clicked(move |_| {
            if let Some(pop) = panel.upgrade() {
                pop.popdown()
            }
        });
        body.append(&cancel);
        pop.set_child(Some(&body));
        pop.popup();
        cancel.grab_focus();
    }

    // Idleterino 0.3.10 twitch.js:886–915,1286–1293. Advance through the
    // account's official popout catalogues in the Hub without opening extra players.
    fn sleep_stores(
        self: &Rc<Self>,
        body: &gtk::Box,
        key: &Profile,
        a: &Account,
        prices: &[Purchase],
        at: Instant,
    ) {
        if !a.saved.prefs.sleep_mode {
            return;
        }
        let ready: Vec<_> = a
            .next_bonuses(prices, at)
            .into_iter()
            .filter(|(p, b)| *b >= p.offer.cost)
            .collect();
        if ready.is_empty() {
            return;
        }
        let total: u64 = ready.iter().map(|(p, b)| b / p.offer.cost).sum();
        section(body, "ANTES DE DORMIR");
        caption(
            body,
            &format!("Até {total} bônus. Escolha as lojas para consultar, sem gastar pontos."),
        );
        let mut picks = vec![];
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        for (p, b) in ready {
            let check = gtk::CheckButton::with_label(&format!(
                "{} · {} pts · {}×",
                p.slug,
                grouped_digits(b),
                b / p.offer.cost
            ));
            check.set_cursor_from_name(Some("pointer"));
            body.append(&check);
            picks.push((p.clone(), check));
        }
        let picks = Rc::new(picks);
        let all = picks.clone();
        self.reward_button(&actions, key, "Marcar todos", move |_, _| {
            for (_, c) in all.iter() {
                c.set_active(true);
            }
        });
        let owner = a.owner.clone();
        let panel = body.downgrade();
        let selected = picks.clone();
        let open = self.reward_button(&actions, key, "Ver selecionadas", move |page, key| {
            let Some(body) = panel.upgrade() else {
                return;
            };
            let at = Instant::now();
            let stores: Vec<_> = {
                let states = page.program.borrow();
                let a = &states[page.account_index()];
                if !Rc::ptr_eq(&a.owner, &owner) {
                    return;
                }
                selected
                    .iter()
                    .filter(|(p, c)| c.is_active() && a.can_pay(p, at))
                    .map(|(p, _)| p.slug.clone())
                    .collect()
            };
            page.show_twitch_store(&body, key, &owner, &stores);
        });
        open.set_sensitive(false);
        for (_, check) in picks.iter() {
            let weak = Rc::downgrade(&picks);
            let button = open.downgrade();
            check.connect_toggled(move |_| {
                if let (Some(list), Some(open)) = (weak.upgrade(), button.upgrade()) {
                    open.set_sensitive(list.iter().any(|(_, c)| c.is_active()));
                }
            });
        }

        body.append(&actions);
    }

    pub(super) fn show_twitch_store(
        self: &Rc<Self>,
        body: &gtk::Box,
        key: &Profile,
        owner: &Rc<()>,
        stores: &[String],
    ) {
        while let Some(child) = body.first_child() {
            body.remove(&child);
        }
        let Some((slug, tail)) = stores.split_first() else {
            self.fill_twitch_rewards(body, key);
            return;
        };
        let Some(target) = self
            .store_target(key.account, slug)
            .filter(|t| Rc::ptr_eq(&t.owner, owner))
        else {
            self.twitch_menu.popdown();
            return;
        };
        if target.checked(self, || ()).is_none() {
            self.twitch_menu.popdown();
            return;
        }
        let states = self.program.borrow();
        let a = &states[self.account_index()];
        let live = a.channels.get(slug);
        let at = Instant::now();
        section(body, &format!("LOJA · {slug}"));
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let panel = body.downgrade();
        let back = owner.clone();
        self.reward_button(&actions, key, "Voltar aos bônus", move |p, k| {
            if let Some(body) = panel.upgrade() {
                p.show_twitch_store(&body, k, &back, &[]);
            }
        });
        if !tail.is_empty() {
            let next = tail.to_vec();
            let owner = owner.clone();
            let panel = body.downgrade();
            self.reward_button(
                &actions,
                key,
                &format!("Próxima ({})", tail.len()),
                move |p, k| {
                    if let Some(body) = panel.upgrade() {
                        p.show_twitch_store(&body, k, &owner, &next);
                    }
                },
            );
        }
        body.append(&actions);
        if let Some(n) = live.and_then(|l| l.recent_balance(at)) {
            caption(body, &format!("Saldo de {} pts", grouped_digits(n)));
        }
        if let Some(change) = live.and_then(|l| l.changed_price(at)) {
            caption(body, &format!("Preço alterado · {change}"));
        }
        let offers = live.map(|l| l.current_offers(at)).unwrap_or_default();
        if offers.is_empty() {
            caption(
                body,
                "Sem ofertas confirmadas. Os preços são atualizados pelo chat do canal.",
            );
        }
        for offer in offers {
            let line = row(body, &package_label(offer.package));
            let text = if offer.available {
                format!("{} pts", grouped_digits(offer.cost))
            } else {
                "Indisponível".to_owned()
            };
            line.append(&label(&text, "tw-totals"));
        }
    }

    fn stop_renewals(self: &Rc<Self>, body: &gtk::Box, profile: &Profile) {
        self.reward_button(body, profile, "Desligar renovação", |page, key| {
            if page.set_twitch_option(key, |s| {
                s.automatic = false;
                s.authorized.clear();
            }) {
                page.twitch_menu.popdown();
                page.twitch_notice(key.account, "Bônus", "Renovação automática desligada");
            }
        });
    }

    pub(super) fn reward_button(
        self: &Rc<Self>,
        body: &gtk::Box,
        profile: &Profile,
        title: &str,
        action: impl Fn(&Rc<Self>, &Profile) + 'static,
    ) -> gtk::Button {
        let b = gtk::Button::with_label(title);
        b.set_cursor_from_name(Some("pointer"));
        let weak = Rc::downgrade(self);
        let key = profile.clone();
        b.connect_clicked(move |b| {
            if let Some(p) = weak.upgrade().filter(|p| {
                b.is_mapped()
                    && b.is_sensitive()
                    && p.twitch_menu.is_active()
                    && p.shown_twitch_profile().as_ref() == Some(&key)
            }) {
                action(&p, &key)
            }
        });
        body.append(&b);
        b
    }

    fn offer_selector(
        self: &Rc<Self>,
        body: &gtk::Box,
        profile: &Profile,
        a: &Account,
        prices: &[Purchase],
        hold: bool,
    ) {
        use std::collections::BTreeSet;
        let mut orders = Vec::<Vec<Purchase>>::new();
        let mut labels = vec![];
        for key in prices
            .iter()
            .map(|p| p.offer.package)
            .collect::<BTreeSet<_>>()
        {
            let batch: Vec<_> = prices
                .iter()
                .filter(|p| p.offer.package == key && a.can_pay(p, Instant::now()))
                .cloned()
                .collect();
            if batch.len() > 1 {
                labels.push(format!("{} · {} canais", package_label(key), batch.len()));
                orders.push(batch);
            }
            for p in prices.iter().filter(|p| p.offer.package == key) {
                labels.push(p.label());
                orders.push(vec![p.clone()]);
            }
        }
        let menu =
            gtk::DropDown::from_strings(&labels.iter().map(String::as_str).collect::<Vec<_>>());
        menu.update_property(&[gtk::accessible::Property::Label("Pacote e canal")]);
        menu.set_enable_search(true);
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, o| {
            let text = label("", "tw-text");
            text.set_max_width_chars(35);
            text.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            o.downcast_ref::<gtk::ListItem>()
                .unwrap()
                .set_child(Some(&text));
        });
        factory.connect_bind(|_, o| {
            let item = o.downcast_ref::<gtk::ListItem>().unwrap();
            if let Some(s) = item.item().and_downcast::<gtk::StringObject>()
                && let Some(text) = item.child().and_downcast::<gtk::Label>()
            {
                text.set_text(&s.string());
                text.set_tooltip_text(Some(s.string().as_str()));
            }
        });
        menu.set_factory(Some(&factory));
        body.append(&menu);
        let confirm = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let batch = Rc::new(orders);
        let choice = menu.downgrade();
        let area = confirm.downgrade();
        let owner = a.owner.clone();
        let button = self.reward_button(body, profile, "Revisar resgate", move |page, key| {
            let (Some(c), Some(area)) = (choice.upgrade(), area.upgrade()) else {
                return;
            };
            let Some(list) = batch.get(c.selected() as usize).cloned() else {
                return;
            };
            while let Some(b) = area.first_child() {
                area.remove(&b);
            }
            let valid = {
                let accounts = page.program.borrow();
                let a = &accounts[page.account_index()];
                Rc::ptr_eq(&a.owner, &owner) && list.iter().all(|o| a.can_pay(o, Instant::now()))
            };
            if !valid {
                caption(&area, "Confira o saldo e o preço atual de cada canal.");
                return;
            }
            let mut total = 0;
            for o in &list {
                caption(&area, &o.label());
                total += o.offer.cost;
            }
            let owner = owner.clone();
            let send = page.reward_button(
                &area,
                key,
                &format!("Confirmar gasto de {} pts", grouped_digits(total)),
                move |page, key| {
                    if Rc::ptr_eq(&page.program.borrow()[page.account_index()].owner, &owner)
                        && page.submit_rewards(key, list.clone())
                    {
                        page.twitch_menu.popdown();
                        page.twitch_notice(key.account, "Bônus", "Pedido em verificação");
                    } else {
                        page.twitch_menu.popdown();
                        page.error.show(
                            "Resgate indisponível.",
                            "Confira a conta, o preço e o saldo.",
                        );
                    }
                },
            );
            send.add_css_class("tw-emphasis");
        });
        button.set_sensitive(!hold);
        body.append(&confirm);
        menu.connect_selected_notify(move |_| {
            while let Some(b) = confirm.first_child() {
                confirm.remove(&b)
            }
        });
    }

    // Idleterino 0.3.90 renderer/app.js:355–362. Only package choices are portable.
    fn copy_package_options(self: &Rc<Self>, body: &gtk::Box, key: &Profile, states: &[Account]) {
        let mut others = vec![];
        for (i, other) in states.iter().enumerate() {
            if i == self.account_index()
                || other.saved.prefs.automatic
                || other.saved.ledger.pending.is_some()
            {
                continue;
            }
            if let Some(target) = other
                .partners
                .iter()
                .next()
                .and_then(|slug| self.store_target((i + 1) as u8, slug))
            {
                others.push(target);
            }
        }
        if others.is_empty() {
            return;
        }
        caption(
            body,
            "Copie prioridade e duração para outras contas conectadas. A renovação automática continua desligada nelas.",
        );
        let owner = states[self.account_index()].owner.clone();
        let ids = others
            .iter()
            .map(|t| t.scope.account.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        self.reward_button(
            body,
            key,
            &format!("Copiar pacotes · Contas {ids}"),
            move |page, k| {
                let mut count = 0;
                for target in &others {
                    if page.copy_twitch_packages(k, &owner, target) {
                        count += 1
                    }
                }
                page.twitch_menu.popdown();
                page.twitch_notice(
                    k.account,
                    "Bônus",
                    &format!("Pacotes copiados para {count} de {} contas.", others.len()),
                );
            },
        );
    }
    pub(super) fn copy_twitch_packages(
        &self,
        profile: &Profile,
        owner: &Rc<()>,
        target: &store::Target,
    ) -> bool {
        if self.shown_twitch_profile().as_ref() != Some(profile)
            || self.rewards.busy.get()
            || !self.rewards.waiting.borrow().is_empty()
            || profile.account == target.scope.account
        {
            return false;
        }
        let (order, hours, enabled) = {
            let states = self.program.borrow();
            let src = &states[self.account_index()];
            if !Rc::ptr_eq(owner, &src.owner) {
                return false;
            }
            let p = &src.saved.prefs;
            (p.order, p.hours, p.enabled)
        };
        target.checked(self, || {
            let mut states = self.program.borrow_mut();
            let a = &mut states[usize::from(target.scope.account - 1)];
            if a.saved.prefs.automatic || a.saved.ledger.pending.is_some() || a.write_failed {
                return false;
            }
            let previous = a.saved.prefs.clone();
            let p = &mut a.saved.prefs;
            p.order = order;
            p.hours = hours;
            p.enabled = enabled;
            p.authorized.clear();
            if !p.valid() || !a.save() {
                a.saved.prefs = previous;
                return false;
            }
            a.revision = a.revision.wrapping_add(1);
            true
        }) == Some(true)
    }
}
