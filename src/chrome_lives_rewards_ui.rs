// Idleterino: queueRedeemAll and autoBonusTick. Keep free chests independent.
// A subscription to renewals is always scoped to the displayed channels and prices.
use super::{
    options::{Profile, caption, row, section},
    program::{Account, HOURS, KINDS, Package, Preferences},
    rewards::{Purchase, Resolution, now},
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
        let t = now();
        section(body, "BÔNUS DE LIVE");
        for k in KINDS {
            let line = row(body, k.label());
            let text = if let Some(end) = a.ends(k, t) {
                let mins = (end - t).div_ceil(60);
                format!("{} h {:02} min", mins / 60, mins % 60)
            } else {
                "Sem registro".into()
            };
            line.append(&label(&text, "tw-totals"));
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
        let at = Instant::now();
        let prices = a.all_offers(at);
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
        self.renewal_options(body, profile, prefs);
        if hold || prefs.automatic {
            return;
        }
        let weak = body.downgrade();
        self.reward_button(body,profile,"Revisar canais e preços",move|p,key|{
            let Some(root)=weak.upgrade() else {return};
            let states=p.program.borrow();
            let a=&states[p.account_index()];
            let prices=renewal_prices(a);
            if prices.is_empty() {p.error.show("Nenhum preço disponível.","Selecione um bônus com oferta disponível.");return}
            let revision=a.revision;
            let owner=a.owner.clone();
            while let Some(c)=root.first_child(){root.remove(&c);}
            section(&root,"AUTORIZAR RENOVAÇÃO");
            caption(&root,"A Twitch poderá descontar estes valores a cada renovação. Quando faltar o pacote escolhido será usada a duração mais próxima da lista.");
            for item in &prices {caption(&root, &item.label());}
            let ok=p.reward_button(&root,key,"Ativar com estes preços",move|p,key|{
                let valid={
                    let states=p.program.borrow();
                    let a=&states[p.account_index()];
                    Rc::ptr_eq(&a.owner,&owner) && a.revision==revision && a.saved.ledger.pending.is_none()
                        && !a.saved.prefs.automatic && !a.write_failed && prices==renewal_prices(a)
                };
                if !valid || p.rewards_on_hold(){p.error.show("As ofertas mudaram.","Revise os preços novamente.");p.twitch_menu.popdown();return}
                if p.set_twitch_option(key, |s|{s.authorized=prices.clone();s.automatic=true;}) {
                    p.twitch_menu.popdown();
                    p.twitch_notice(key.account,"Bônus","Renovação automática permitida com Auto de vídeo");
                }
            });
            p.reward_button(&root,key,"Cancelar",|p,_|p.twitch_menu.popdown());
            ok.set_tooltip_text(Some("Autorizar os gastos recorrentes nos canais e valores exibidos"));
            if let Some(scroll)=root.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>() {scroll.vadjustment().set_value(0.0);}
        });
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

    fn renewal_options(self: &Rc<Self>, body: &gtk::Box, key: &Profile, prefs: &Preferences) {
        let mut orders = vec![];
        for first in KINDS {
            for second in KINDS {
                if first != second {
                    let third = KINDS
                        .into_iter()
                        .find(|&k| k != first && k != second)
                        .unwrap();
                    orders.push([first, second, third]);
                }
            }
        }
        let titles: Vec<_> = orders
            .iter()
            .map(|p| p.map(|k| k.label()).join(" · "))
            .collect();
        self.choice(
            body,
            key,
            "Prioridade",
            &titles.iter().map(String::as_str).collect::<Vec<_>>(),
            orders.iter().position(|p| *p == prefs.order).unwrap_or(0),
            move |s, i| s.order = orders[i],
        );
        for k in KINDS {
            let i = k as usize;
            let current = if prefs.enabled[i] {
                1 + HOURS.iter().position(|h| *h == prefs.hours[i]).unwrap_or(0)
            } else {
                0
            };
            self.choice(
                body,
                key,
                k.label(),
                &["Desligado", "1 h", "3 h", "5 h", "10 h"],
                current,
                move |s, n| {
                    s.enabled[i] = n > 0;
                    if n > 0 {
                        s.hours[i] = HOURS[n - 1];
                    }
                },
            );
        }
    }
}
