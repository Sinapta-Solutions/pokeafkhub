use pokeafk_hub::restock;

#[allow(dead_code, unused_imports)]
mod chrome_activity;

use restock::{BALLS, ItemStock, POTIONS, Preferences, order};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
    time::Instant,
};
use webkit6::{CookiePersistentStorage, NetworkSession, WebView, glib, gtk, prelude::*};

const GAME: &str = "https://pokeafk.io";
const FIXTURE: &str = "https://pokeafk-hub.test";
const ADAPTER: &str = include_str!("../extension/shop.js");

#[derive(Deserialize, Serialize)]
struct Destination {
    name: String,
    title: String,
}

#[derive(Deserialize)]
struct Mart {
    opened: bool,
    return_to: Option<Destination>,
    stock: BTreeMap<String, ItemStock>,
}

#[derive(Deserialize)]
struct Purchase {
    stock: u32,
    quantity: u32,
}

#[derive(Deserialize)]
struct StoreReply<T> {
    ok: Option<T>,
    error: Option<String>,
}

fn on_origin(view: &WebView, origin: &str) -> bool {
    let parse = |text: &str| glib::Uri::parse(text, glib::UriFlags::NONE);
    if let (Some(uri), Ok(expected)) = (view.uri(), parse(origin))
        && let Ok(current) = parse(&uri)
    {
        return current.scheme() == expected.scheme()
            && current.host() == expected.host()
            && matches!(current.port(), -1 | 443)
            && current.userinfo().is_none();
    }
    false
}

async fn call_store<T: DeserializeOwned>(
    view: &WebView,
    origin: &str,
    mut spec: Value,
) -> Result<T, String> {
    if !on_origin(view, origin) {
        return Err("Abra o PokéAFK neste painel.".to_owned());
    }
    spec["origin"] = json!(origin);
    let body = format!("{ADAPTER}\nreturn await run({spec});");
    let value = view
        .call_async_javascript_function_future(&body, None, Some("pokeafk-hub"), None)
        .await
        .map_err(|_| "O painel saiu da tela esperada ou não respondeu.")?;
    let answer: StoreReply<T> = serde_json::from_str(&value.to_str())
        .map_err(|_| "A resposta do painel não pôde ser lida.")?;
    answer.ok.ok_or_else(|| {
        answer
            .error
            .unwrap_or_else(|| "A loja não retornou um resultado.".into())
    })
}

fn localized(value: u32) -> String {
    let raw = value.to_string();
    let first = raw.len() % 3;
    let mut output = raw[..first].to_owned();
    for group in raw.as_bytes()[first..].chunks_exact(3) {
        if !output.is_empty() {
            output.push('.');
        }
        output.push_str(std::str::from_utf8(group).expect("decimal digits are ASCII"));
    }
    output
}

async fn consult_or_restock(
    view: &WebView,
    origin: &str,
    prefs: Preferences,
    buy: bool,
) -> Result<String, String> {
    let items: Vec<_> = prefs
        .items()
        .filter(|(_, target)| !buy || *target > 0)
        .collect();
    if items.is_empty() {
        return Err("Defina a meta de pelo menos um item.".to_owned());
    }
    let names: Vec<_> = items.iter().map(|(name, _)| *name).collect();
    let mut mart: Mart = call_store(view, origin, json!({"action":"open","items": names})).await?;
    let mut results = Vec::new();
    for (name, target) in items {
        let stock = mart
            .stock
            .get_mut(name)
            .ok_or_else(|| format!("Estoque de {name} ausente."))?;
        if buy
            && let Some(plan) = order(target, stock).map_err(|error| format!("{name}: {error}"))?
        {
            let result: Purchase = call_store(
                view,
                origin,
                json!({
                    "action":"buy", "name":name, "before":stock.stock,
                    "quantity":plan.quantity, "total":plan.total,
                }),
            )
            .await
            .map_err(|error| {
                if results.is_empty() {
                    error
                } else {
                    format!("{} · {error}", results.join(" · "))
                }
            })?;
            if result.quantity > plan.quantity || result.stock != stock.stock + result.quantity {
                return Err(format!("{name}: o estoque após a compra não corresponde ao recibo."));
            }
            stock.stock = result.stock;
            if result.quantity == 0 {
                results.push(format!("{name}: {} (sem saldo)", localized(stock.stock)));
            } else {
                results.push(format!(
                    "{name}: +{} → {}",
                    localized(result.quantity),
                    localized(stock.stock)
                ));
            }
        } else {
            results.push(format!("{name}: {}", localized(stock.stock)));
        }
    }
    if mart.opened {
        let left: Result<Value, _> = call_store(
            view,
            origin,
            json!({
                "action":"leave", "return_to":mart.return_to,
            }),
        )
        .await;
        if let Err(error) = left {
            return Err(format!("{} · {error}", results.join(" · ")));
        }
    }
    Ok(results.join(" · "))
}

fn profile_view(path: &Path, parent: &gtk::ApplicationWindow) -> std::io::Result<WebView> {
    std::fs::create_dir_all(path)?;
    let data = path.join("data");
    let cache = path.join("cache");
    let session = NetworkSession::new(data.to_str(), cache.to_str());
    if let Some(manager) = session.cookie_manager() {
        manager.set_persistent_storage(
            path.join("cookies.sqlite")
                .to_str()
                .expect("session paths are UTF-8"),
            CookiePersistentStorage::Sqlite,
        );
    }
    let view = WebView::builder()
        .network_session(&session)
        .hexpand(true)
        .vexpand(true)
        .build();
    let parent = parent.downgrade();
    view.connect_create(move |opener, _| {
        let parent = parent.upgrade()?;
        let popup = gtk::Window::builder()
            .transient_for(&parent)
            .title("Entrar na conta")
            .default_width(780)
            .default_height(760)
            .build();
        let related = WebView::builder().related_view(opener).build();
        popup.set_child(Some(&related));
        let weak = popup.downgrade();
        related.connect_ready_to_show(move |_| {
            if let Some(popup) = weak.upgrade() {
                popup.present();
            }
        });
        let weak = popup.downgrade();
        related.connect_close(move |_| {
            if let Some(popup) = weak.upgrade() {
                popup.close();
            }
        });
        Some(related.upcast())
    });
    Ok(view)
}

struct Panel {
    view: WebView,
    status: gtk::Label,
    result: gtk::MenuButton,
    ball: gtk::DropDown,
    balls: gtk::SpinButton,
    potion: gtk::DropDown,
    potions: gtk::SpinButton,
    revives: gtk::SpinButton,
    hours: gtk::SpinButton,
    automatic: gtk::Switch,
    inspect: gtk::Button,
    replenish: gtk::Button,
    reload: gtk::Button,
    due: Cell<Option<Instant>>,
    busy: Cell<bool>,
    prefs_path: PathBuf,
    log_dir: PathBuf,
    account: u8,
}

impl Panel {
    fn prefs(&self) -> Preferences {
        Preferences {
            hours: self.hours.value_as_int() as u32,
            ball_kind: self.ball.selected(),
            ball_target: self.balls.value_as_int() as u32,
            potion_kind: self.potion.selected(),
            potion_target: self.potions.value_as_int() as u32,
            revive_target: self.revives.value_as_int() as u32,
        }
    }

    fn status(&self, value: &str, error: bool) {
        self.status.set_label(value);
        self.result.set_tooltip_text(Some(value));
        self.result.set_icon_name(if error {
            "dialog-warning-symbolic"
        } else {
            "dialog-information-symbolic"
        });
    }

    fn show_error(&self, code: &str, message: &str, display: &str) {
        chrome_activity::shown_error(&self.log_dir, Some(self.account), code, message);
        self.status(display, true);
    }

    fn save(&self) {
        if let Err(error) = self.prefs().write(&self.prefs_path) {
            self.show_error(
                "webkit.metas",
                "Não deu para salvar as metas.",
                &format!("Não deu para salvar as metas: {error}"),
            );
        }
    }

    fn start(self: &Rc<Self>, buy: bool) {
        if self.busy.replace(true) {
            return;
        }
        let settings = self.prefs();
        self.inspect.set_sensitive(false);
        self.replenish.set_sensitive(false);
        self.reload.set_sensitive(false);
        self.status(
            if buy {
                "Conferindo e repondo no Poké Mart…"
            } else {
                "Conferindo o estoque…"
            },
            false,
        );
        let panel = self.clone();
        glib::spawn_future_local(async move {
            let result = consult_or_restock(&panel.view, GAME, settings, buy).await;
            panel.busy.set(false);
            panel.inspect.set_sensitive(true);
            panel.replenish.set_sensitive(true);
            panel.reload.set_sensitive(true);
            match result {
                Ok(message) => panel.status(&message, false),
                Err(error) => {
                    panel.automatic.set_active(false);
                    panel.show_error(
                        "webkit.operacao",
                        "Não foi possível concluir a operação no Poké Mart.",
                        &error,
                    );
                }
            }
        });
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.reload.connect_clicked(move |_| {
            if let Some(panel) = weak.upgrade() {
                panel.view.reload();
            }
        });
        for (button, buy) in [(&self.inspect, false), (&self.replenish, true)] {
            let weak = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(panel) = weak.upgrade() {
                    panel.start(buy);
                }
            });
        }
        let weak = Rc::downgrade(self);
        self.automatic.connect_active_notify(move |switch| {
            let Some(panel) = weak.upgrade() else {
                return;
            };
            if !switch.is_active() {
                panel.due.set(None);
                if !panel.busy.get() {
                    panel.status("Agendamento pausado.", false);
                }
            } else if panel.prefs().items().all(|(_, target)| target == 0) {
                switch.set_active(false);
                let message = "Defina a meta de pelo menos um item.";
                panel.show_error("webkit.meta_ausente", message, message);
            } else {
                let prefs = panel.prefs();
                panel.due.set(Some(Instant::now() + prefs.interval()));
                panel.status(
                    &format!("Reposição agendada a cada {} h.", prefs.hours),
                    false,
                );
            }
        });
        for control in [&self.balls, &self.potions, &self.revives, &self.hours] {
            let weak = Rc::downgrade(self);
            control.connect_value_changed(move |_| {
                if let Some(panel) = weak.upgrade() {
                    panel.save();
                }
            });
        }
        let weak = Rc::downgrade(self);
        self.hours.connect_value_changed(move |_| {
            if let Some(panel) = weak.upgrade()
                && panel.automatic.is_active()
            {
                panel
                    .due
                    .set(Some(Instant::now() + panel.prefs().interval()));
            }
        });
        for control in [&self.ball, &self.potion] {
            let weak = Rc::downgrade(self);
            control.connect_selected_notify(move |_| {
                if let Some(panel) = weak.upgrade() {
                    panel.save();
                }
            });
        }
        let weak = Rc::downgrade(self);
        glib::timeout_add_seconds_local(3, move || {
            let Some(panel) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let now = Instant::now();
            if !panel.busy.get() && panel.due.get().is_some_and(|due| due <= now) {
                panel.due.set(Some(now + panel.prefs().interval()));
                panel.start(true);
            }
            glib::ControlFlow::Continue
        });
    }
}

fn describe(widget: &(impl IsA<gtk::Widget> + IsA<gtk::Accessible>), label: &str, tooltip: &str) {
    widget.update_property(&[gtk::accessible::Property::Label(label)]);
    widget.set_tooltip_text(Some(tooltip));
}

fn icon_button(icon: &str, label: &str, tooltip: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.add_css_class("flat");
    describe(&button, label, tooltip);
    button
}

fn panel(
    number: u32,
    root: &Path,
    window: &gtk::ApplicationWindow,
) -> std::io::Result<(gtk::Box, Rc<Panel>)> {
    let account = root.join(format!("conta-{number}"));
    let view = profile_view(&account, window)?;
    let prefs_path = account.join("metas.json");
    let preferences = Preferences::read(&prefs_path);
    let spin = |min: f64, max: f64, width: i32, value: u32| {
        let spin = gtk::SpinButton::with_range(min, max, 1.);
        spin.set_numeric(true);
        spin.set_value(f64::from(value));
        spin.set_width_chars(width);
        spin.set_max_width_chars(width);
        spin
    };
    let status = gtk::Label::builder()
        .label("Entre no jogo para consultar o estoque.")
        .xalign(0.)
        .wrap(true)
        .max_width_chars(44)
        .margin_start(10)
        .margin_end(10)
        .margin_top(8)
        .margin_bottom(8)
        .build();
    let popover = gtk::Popover::new();
    popover.set_child(Some(&status));
    let result = gtk::MenuButton::new();
    result.set_icon_name("dialog-information-symbolic");
    result.set_popover(Some(&popover));
    result.add_css_class("flat");
    describe(
        &result,
        "Resultado",
        "Mostrar o resultado da última execução.",
    );
    let controls = Rc::new(Panel {
        view,
        status,
        result,
        ball: gtk::DropDown::from_strings(&BALLS),
        balls: spin(0., 100_000., 6, preferences.ball_target),
        potion: gtk::DropDown::from_strings(&POTIONS),
        potions: spin(0., 100_000., 6, preferences.potion_target),
        revives: spin(0., 100_000., 6, preferences.revive_target),
        hours: spin(1., 168., 3, preferences.hours),
        automatic: gtk::Switch::new(),
        inspect: icon_button("view-list-symbolic", "Ver estoque", "Ver estoque na conta."),
        replenish: icon_button(
            "list-add-symbolic",
            "Repor agora",
            "Repor agora até as metas.",
        ),
        reload: icon_button(
            "view-refresh-symbolic",
            "Atualizar",
            "Atualizar só a aba desta conta.",
        ),
        due: Cell::new(None),
        busy: Cell::new(false),
        prefs_path,
        log_dir: root.join("automacao"),
        account: number as u8,
    });
    controls.ball.set_selected(preferences.ball_kind);
    controls.potion.set_selected(preferences.potion_kind);
    controls.automatic.set_valign(gtk::Align::Center);
    describe(&controls.ball, "Tipo de bola", "Tipo de bola.");
    describe(
        &controls.balls,
        "Meta de bolas",
        "Meta de bolas. Use 0 para pular o item.",
    );
    describe(&controls.potion, "Tipo de poção", "Tipo de poção.");
    describe(
        &controls.potions,
        "Meta de poções",
        "Meta de poções. Use 0 para pular o item.",
    );
    describe(
        &controls.revives,
        "Meta de Reviver",
        "Meta de Reviver. Use 0 para pular o item.",
    );
    describe(
        &controls.hours,
        "Intervalo em horas",
        "Intervalo em horas entre reposições.",
    );
    describe(
        &controls.automatic,
        "Reposição automática",
        "Ativar a reposição automática desta conta.",
    );

    let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
    card.add_css_class("account");
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    header.add_css_class("account-controls");
    let title = gtk::Label::new(Some(&format!("Conta {number}")));
    title.add_css_class("heading");
    header.append(&title);
    header.append(&controls.ball);
    header.append(&controls.balls);
    header.append(&controls.potion);
    header.append(&controls.potions);
    header.append(&gtk::Label::new(Some("Reviver")));
    header.append(&controls.revives);
    header.append(&controls.hours);
    header.append(&gtk::Label::new(Some("h")));
    header.append(&controls.automatic);
    let spacing = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacing.set_hexpand(true);
    header.append(&spacing);
    header.append(&controls.reload);
    header.append(&controls.inspect);
    header.append(&controls.replenish);
    header.append(&controls.result);
    card.append(&header);
    card.append(&controls.view);
    controls.view.load_uri(GAME);
    controls.connect();
    Ok((card, controls))
}

fn application_window(app: &gtk::Application, state: &Path) -> std::io::Result<()> {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("PokéHUB")
        .default_width(1440)
        .default_height(950)
        .build();
    let mosaic = gtk::Grid::builder()
        .column_homogeneous(true)
        .row_homogeneous(true)
        .column_spacing(8)
        .row_spacing(8)
        .margin_bottom(8)
        .margin_top(8)
        .margin_start(8)
        .margin_end(8)
        .build();
    window.set_child(Some(&mosaic));
    let mut controllers = Vec::new();
    for number in 1..=4 {
        let (card, controller) = panel(number, state, &window)?;
        let index = (number - 1) as i32;
        mosaic.attach(&card, index % 2, index / 2, 1, 1);
        controllers.push(controller);
    }
    window.connect_close_request(move |_| {
        for controller in &controllers {
            controller.automatic.set_active(false);
        }
        glib::Propagation::Proceed
    });
    let css = gtk::CssProvider::new();
    css.load_from_data(
        "
        .account { border: 1px solid alpha(@theme_fg_color,0.20); }
        .account-controls { padding: 3px 6px; background: @theme_bg_color; }
        .account-controls button, .account-controls spinbutton { min-height: 23px; padding: 0 4px; }
        .account-controls button { min-width: 20px; }
        .account-controls spinbutton > button { min-width: 12px; padding: 0 1px; }
        .account-controls .heading { padding-right: 3px; }
    ",
    );
    if let Some(display) = webkit6::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
    window.present();
    Ok(())
}

fn main() -> glib::ExitCode {
    glib::set_application_name("PokéHUB");
    let test = std::env::args().any(|arg| arg == "--self-test");
    let state = std::env::var_os("POKEAFK_HUB_STATE")
        .map(PathBuf::from)
        .unwrap_or_else(|| glib::user_data_dir().join("pokeafk-hub"));
    let app = gtk::Application::builder()
        .application_id(if test {
            "io.pokeafk.HubTest"
        } else {
            "io.pokeafk.Hub"
        })
        .build();
    let result = Rc::new(Cell::new(if test { 1 } else { 0 }));
    let code = result.clone();
    app.connect_activate(move |app| {
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        if test {
            self_test(app, &state, code.clone());
        } else if let Err(error) = application_window(app, &state) {
            chrome_activity::shown_error(
                &state.join("automacao"),
                None,
                "webkit.abertura",
                "Não foi possível abrir o PokéHUB.",
            );
            eprintln!("Não foi possível abrir o PokéHUB: {error}");
            code.set(1);
            app.quit();
        }
    });
    app.run_with_args::<&str>(&[]);
    glib::ExitCode::from(result.get())
}

fn self_test(app: &gtk::Application, state: &Path, result: Rc<Cell<u8>>) {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("PokéHUB · Teste local")
        .default_width(700)
        .default_height(630)
        .build();
    let view = profile_view(&state.join("fixture"), &window).expect("create temporary profile");
    window.set_child(Some(&view));
    let application = app.clone();
    let started = Cell::new(false);
    view.connect_load_changed(move |view, event| {
        if event != webkit6::LoadEvent::Finished || started.replace(true) { return; }
        let (view, app, result) = (view.clone(), application.clone(), result.clone());
        glib::spawn_future_local(async move {
            let prefs = Preferences { ball_target: 4000, potion_target: 621, revive_target: 201, ..Preferences::default() };
            let outcome = async {
                let before = consult_or_restock(&view, FIXTURE, prefs, false).await?;
                let bought = consult_or_restock(&view, FIXTURE, prefs, true).await?;
                let again = consult_or_restock(&view, FIXTURE, prefs, true).await?;
                if before == "Poké Ball: 3.200 · Poção: 620 · Reviver: 200"
                    && bought == "Poké Ball: +800 → 4.000 · Poção: +1 → 621 · Reviver: +1 → 201"
                    && again == "Poké Ball: 4.000 · Poção: 621 · Reviver: 201"
                {
                    Ok(())
                } else {
                    Err(format!("Resultado inesperado: {before} / {bought} / {again}"))
                }
            }.await;
            match outcome {
                Ok(()) => {
                    println!("PASS: confirmou as metas de bolas, poções e Reviver. A segunda verificação não comprou.");
                    result.set(0);
                }
                Err(error) => eprintln!("FAIL: {error}"),
            }
            app.quit();
        });
    });
    let app = app.clone();
    glib::timeout_add_seconds_local_once(40, move || app.quit());
    view.load_html(include_str!("shop_fixture.html"), Some(FIXTURE));
    window.present();
}
