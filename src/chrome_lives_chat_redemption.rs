// Idleterino d98ba6bb platforms/twitch.js:386–426. The chat submits its own order.
// WebKit has no Electron debugger, so pair just this operation in its original document.
use super::*;
use serde::Deserialize;
use std::{collections::BTreeMap, time::Instant};
use webkit6::{WebView, prelude::*};

#[derive(Deserialize)]
#[serde(tag = "phase", rename_all = "lowercase", deny_unknown_fields)]
enum Event {
    Reading {
        id: String,
        slug: String,
    },
    Read {
        id: String,
    },
    Start {
        id: String,
        request: Option<String>,
        order: rewards::Purchase,
    },
    End {
        id: String,
        ok: bool,
    },
}

#[derive(Clone)]
struct Pending {
    target: store::Target,
    order: Option<rewards::Purchase>,
    started: Instant,
    login_generation: u64,
}

fn observe(view: &WebView, on_event: impl Fn(Event) + 'static) {
    const HANDLER: &str = "pokehubChatReceipt";
    let Some(manager) = view.user_content_manager() else {
        return;
    };
    if !manager.register_script_message_handler(HANDLER, None) {
        return;
    }
    let key = gtk::glib::uuid_string_random();
    let script = include_str!("lives_twitch_chat_redemption.js")
        .replace("__PK_RECEIPT_KEY__", &key)
        .replace("__PK_LOCAL__", if cfg!(test) { "true" } else { "false" });
    manager.add_script(&webkit6::UserScript::new(
        &script,
        webkit6::UserContentInjectedFrames::TopFrame,
        webkit6::UserScriptInjectionTime::Start,
        &[
            "https://www.twitch.tv/popout/*/chat*",
            #[cfg(test)]
            "http://127.0.0.1/popout/*/chat*",
        ],
        &[],
    ));
    manager.connect_script_message_received(Some(HANDLER), move |_, value| {
        if !value.is_string() {
            return;
        }
        let raw = value.to_str();
        let Some(event) = raw
            .strip_prefix(key.as_str())
            .filter(|s| s.len() <= 512)
            .and_then(|s| serde_json::from_str::<Event>(s).ok())
        else {
            return;
        };
        on_event(event);
    });
}

// A shop reader belongs to one order. It never writes the separate chat ledger.
pub(super) fn shop_receipt(
    view: &WebView,
    order: &rewards::Purchase,
) -> (Rc<Cell<bool>>, Rc<Cell<bool>>) {
    let confirmed = Rc::new(Cell::new(false));
    let result = confirmed.clone();
    let order = order.clone();
    let request = RefCell::new(None);
    let active = Rc::new(Cell::new(false));
    let current = active.clone();
    let valid = confirmed.clone();
    view.connect_load_changed(move |_, event| {
        if event == webkit6::LoadEvent::Started {
            current.set(false);
            valid.set(false);
        }
    });
    let armed = active.clone();
    observe(view, move |event| match event {
        Event::Start {
            id, order: actual, ..
        } if active.get() && actual == order && !id.is_empty() && id.len() <= 64 => {
            request.replace(Some(id));
        }
        Event::End { id, ok: true } if active.get() && request.borrow().as_ref() == Some(&id) => {
            result.set(true);
        }
        _ => {}
    });
    (armed, confirmed)
}

impl LivesPage {
    fn current_receipt_chat(&self, target: &store::Target, view: &WebView) -> bool {
        let account = target.scope.account;
        self.points_current(&target.scope, &target.session)
            && self.points.viewer.borrow().as_deref()
                == Some(&self.program.borrow()[self.account_index()].viewer)
            && view.network_session().as_ref() == Some(&target.session)
            && view.uri().as_deref() == Some(target.channel.direct_routes().chat.as_str())
            && !view.is_loading()
            && self.is_mounted_twitch_chat(account, &target.channel, view)
    }

    pub(super) fn observe_chat_redemptions(self: &Rc<Self>, view: &WebView, account: u8) {
        let pending = Rc::new(RefCell::new(BTreeMap::<String, Pending>::new()));
        view.connect_uri_notify({
            let pending = pending.clone();
            move |_| pending.borrow_mut().clear()
        });
        view.connect_load_changed({
            let pending = pending.clone();
            move |_, event| {
                if matches!(
                    event,
                    webkit6::LoadEvent::Started | webkit6::LoadEvent::Committed
                ) {
                    pending.borrow_mut().clear();
                }
            }
        });
        view.connect_parent_notify({
            let pending = pending.clone();
            let panel = self.chat.root.downgrade();
            move |v| {
                if v.parent().is_none() && !pending.borrow().is_empty() {
                    // A default chat moves to the selected slot in the same GTK turn.
                    let (chat, panel, pending) = (v.downgrade(), panel.clone(), pending.clone());
                    gtk::glib::idle_add_local_once(move || {
                        if !panel.upgrade().is_some_and(|panel| {
                            chat.upgrade().and_then(|v| v.parent()).as_ref()
                                == Some(panel.upcast_ref())
                        }) {
                            pending.borrow_mut().clear();
                        }
                    });
                }
            }
        });
        let weak = Rc::downgrade(self);
        let chat = view.downgrade();
        observe(view, move |event| {
            let (Some(page), Some(view)) = (weak.upgrade(), chat.upgrade()) else {
                return;
            };
            let begin = |slug: &str| {
                let target = page.store_target(account, slug)?;
                page.current_receipt_chat(&target, &view).then(|| Pending {
                    target,
                    started: Instant::now(),
                    login_generation: page.login_generation.get(),
                    order: None,
                })
            };
            let mut waiting = pending.borrow_mut();
            waiting.retain(|_, p| p.started.elapsed().as_secs() < 120);
            match event {
                Event::Reading { id, slug } => {
                    if waiting.len() < 16
                        && !id.is_empty()
                        && id.len() <= 64
                        && let Some(p) = begin(&slug)
                    {
                        waiting.entry(id).or_insert(p);
                    }
                }
                Event::Read { id } => {
                    waiting.remove(&id);
                }
                Event::Start { id, request, order } => {
                    if !order.valid() || id.is_empty() || id.len() > 64 || waiting.len() >= 16 {
                        return;
                    }
                    let context = match request {
                        Some(key) => waiting
                            .get(&key)
                            .filter(|p| p.order.is_none() && p.target.channel.name == order.slug)
                            .cloned(),
                        None => begin(&order.slug),
                    };
                    if let Some(mut p) = context {
                        p.order = Some(order);
                        waiting.entry(id).or_insert(p);
                    }
                }
                Event::End { id, ok } => {
                    let Some(p) = waiting.remove(&id) else {
                        return;
                    };
                    drop(waiting);
                    let Some(order) = p.order else { return };
                    if !ok
                        || p.login_generation != page.login_generation.get()
                        || !page.current_receipt_chat(&p.target, &view)
                    {
                        return;
                    }
                    match p.target.checked(&page, || {
                        page.program.borrow_mut()[page.account_index()]
                            .record_chat_receipt(&order, p.started)
                    }) {
                        Some(true) => page.refresh_dashboard(),
                        Some(false) => page.error.show(
                            "Não foi possível registrar o bônus.",
                            "Confira o histórico antes de resgatar de novo.",
                        ),
                        None => {}
                    }
                }
            }
        });
    }
}
