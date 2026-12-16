use super::*;
use crate::chrome_dashboard as dashboard;

struct Fixture {
    dir: PathBuf,
    now: u64,
    _host: std::fs::File,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.dir).unwrap();
    }
}

impl Fixture {
    fn new(case: &str) -> Self {
        let dir = env::temp_dir().join(format!("pokehub-summary-{case}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let host = std::fs::File::create(dir.join("conta-1.lock")).unwrap();
        host.try_lock().unwrap();
        let fixture = Self {
            dir,
            now: epoch_seconds(),
            _host: host,
        };
        fixture.connect("first");
        fixture
    }

    fn connect(&self, session: &str) {
        prepare(&self.dir).unwrap();
        let session = format!("{}:{session}", std::process::id());
        let mut status = Status {
            connected: true,
            character: Some("fixture".into()),
            session: Some(session.clone()),
            document_href: Some("https://pokeafk.io/".into()),
            document_token: Some(session),
            ..Status::default()
        };
        if let Some(control) = read_controls(&self.dir).unwrap().get("fixture") {
            control.publish(&mut status);
        }
        #[cfg(feature = "lives-media")]
        fixture_write_live_document(&self.dir, 1, &status).unwrap();
        #[cfg(not(feature = "lives-media"))]
        atomic_write(&status_file(&self.dir, 1), &status).unwrap();
    }

    fn drawer(&self, request: Value) -> Value {
        let status = load_status(&self.dir, 1);
        let session = status.session.as_deref().unwrap();
        drawer_request(
            &self.dir,
            1,
            serde_json::from_value(request).unwrap(),
            Some("fixture"),
            Some(session),
            session,
            &mut None,
        )
        .unwrap()
    }

    fn run(&self) {
        // Seed older receipts before SQLite imports the account. No clock changes or sleeps.
        let mut history = String::new();
        for (age, kind, name, amount) in [
            (25, "compra", "Fora da janela", 999),
            (18, "compra", "Reviver", 300),
            (10, "venda", "Pokémon", 500),
            (6, "compra", "Poção", 50),
        ] {
            history.push_str(&format!("{}\n", json!({
                "ts": self.now - age * 3600, "kind":kind, "name":name, "quantity":1, "amount":amount
            })));
            if kind == "venda" {
                history.push_str(&format!(
                    "{}\n",
                    json!({
                        "ts": self.now - age * 3600, "kind":"venda_tier", "name":"T2", "quantity":1,
                        "pokemon":{"tier":2,"shiny":false}
                    })
                ));
            }
        }
        fs::write(self.dir.join("resumo-1-historico.jsonl"), history).unwrap();
        dashboard::begin(&self.dir, 1).unwrap();
        dashboard::telemetry(
            &self.dir,
            1,
            Telemetry {
                hunt: Some(dashboard::Hunt {
                    shiny_seen: Some(7),
                    shiny_caught: Some(3),
                    details: vec![],
                }),
                ..Default::default()
            },
        )
        .unwrap();
        save_sale(
            &self.dir,
            2,
            "loot_result",
            &json!({"quantity":3,"partial":true}),
        )
        .unwrap();

        assert_eq!(self.drawer(json!({"action":"state"}))["sale_completed"], false);
        for request in [
            json!({"action":"set","field":"ball_target","value":10}),
            json!({"action":"set","field":"hours","value":1}),
            json!({"action":"auto","routine":"purchase","enabled":true}),
        ] {
            let session = load_status(&self.dir, 1).session.unwrap();
            assert!(drawer_request(&self.dir, 1, serde_json::from_value(request).unwrap(),
                Some("fixture"), Some(&session), &session, &mut None).unwrap_err().contains("venda"));
        }
        self.drawer(json!({"action":"set","field":"sales_hours","value":3}));
        self.drawer(json!({"action":"sales","settings":{
            "pokemon":true,"loot":true,"shiny":true,"minimum_iv":[95,90,null,null,null]
        }}));
        let before = self.drawer(json!({"action":"state"}));
        assert_eq!(before["enabled"], false);
        assert_eq!(before["sales_enabled"], false);
        assert!(
            dashboard::read_period(&self.dir, 1, self.now - 3600)
                .unwrap()
                .orders
                .is_empty()
        );

        for (routine, job) in [("sale", Job::Sale), ("purchase", Job::Refill)] {
            if job == Job::Refill {
                self.connect("after-sale");
                assert_eq!(self.drawer(json!({"action":"state"}))["sale_completed"], true);
                self.drawer(json!({"action":"set","field":"ball_target","value":10}));
                self.drawer(json!({"action":"set","field":"hours","value":1}));
            }
            self.drawer(json!({"action":"auto","routine":routine,"enabled":true}));
            let control = read_controls(&self.dir).unwrap()["fixture"];
            let now = epoch_seconds();
            assert_eq!(control.scheduled(now), Some(job));
            let mut returned = false;
            let hunt = json!({"name":"hunt","title":"fixture"});
            let result = match job {
                Job::Refill => run_cycle(
                    control.prefs,
                    true,
                    |request| match request["action"].as_str() {
                        Some("open") => Ok(json!({"opened":true,"return_to":hunt,"balance":500,
                            "stock":{"Poké Ball":{"stock":7,"price":50,"available":true}}})),
                        Some("buy") => {
                            assert_eq!(request["quantity"], 3);
                            assert_eq!(request["total"], 150);
                            Ok(json!({"stock":10,"quantity":3}))
                        }
                        Some("leave") => {
                            returned = request["return_to"] == hunt;
                            Ok(json!({}))
                        }
                        _ => panic!("unexpected purchase: {request}"),
                    },
                    || true,
                    |order| dashboard::record(&self.dir, 1, order).unwrap(),
                ),
                Job::Sale => run_sales(control.sales, false, &Cell::new(false), |request| {
                    let phase = request["phase"].as_str().unwrap_or_default();
                    let reply = match phase {
                        "" if matches!(request["action"].as_str(), Some("open" | "reopen")) => {
                            json!({"opened":true,"return_to":hunt})
                        }
                        "" if request["action"] == "leave" => {
                            returned = request["return_to"] == hunt;
                            json!({})
                        }
                        "close_mart" | "pc_locate" | "pokemon_confirm" | "pc_cleanup"
                        | "pc_closed" | "sell_tab" | "loot_tab" | "loot_confirm" => json!({}),
                        "protect" => json!({"message":"OK","in_pc":[5,3]}),
                        "pokemon_prepare" => json!({"count":2}),
                        "pokemon_result" => json!({"message":"OK","quantity":2,"amount":1000,
                        "pokemon":[
                            {"name":"Fixture A","tier":1,"shiny":false,"iv":89,"price":600},
                            {"name":"Fixture B","tier":2,"shiny":false,"iv":72,"price":400}
                        ]}),
                        "pc_collection" => json!({"in_pc":[4,2]}),
                        "loot_prepare" => json!({"count":4}),
                        "loot_result" => json!({"message":"OK","quantity":4,"amount":200,
                            "lines":[{"name":"Pedra","quantity":4,"price":50}]}),
                        _ => panic!("unexpected sale: {request}"),
                    };
                    save_sale(&self.dir, 1, phase, &reply).unwrap();
                    Ok(reply)
                }),
                _ => unreachable!(),
            }
            .unwrap();
            assert!(returned);
            assert_eq!(result.toast.unwrap().variant, ToastVariant::Success);
            let (updated, ()) = edit_control(&self.dir, 1, "fixture", |current| {
                current.sale_completed |= result.completed_sale;
                current.finished(control, now, job, None, false, false);
                Ok(())
            })
            .unwrap();
            assert_eq!(updated.scheduled(now), None);
        }
        self.connect("reopened");
        assert_eq!(self.drawer(json!({"action":"state"}))["sale_completed"], true);
        let (other, ()) = edit_control(&self.dir, 1, "other", |_| Ok(())).unwrap();
        assert!(!other.sale_completed);
    }
}

#[test]
fn parked_summary_survives_reopen_and_refreshes_only_for_the_verified_character() {
    let fixture = Fixture::new("offline-retention");
    let dir = &fixture.dir;
    dashboard::begin(dir, 1).unwrap();
    edit_control(dir, 1, "fixture", |control| { control.sale_completed = true; Ok(()) }).unwrap();
    fixture.connect("after-sale");
    save_sale(dir, 1, "loot_result", &json!({"quantity":1,"amount":50})).unwrap();
    fixture.drawer(json!({"action":"sales","settings":{"pokemon":false,"loot":true,"shiny":true,"minimum_iv":[95,90,null,null,null]}}));
    fixture.drawer(json!({"action":"auto","routine":"purchase","enabled":true}));
    fixture.drawer(json!({"action":"auto","routine":"sale","enabled":true}));
    dashboard::record_collection(dir, 1, [5, 3]).unwrap();
    let sample = |xp: &str, seen, caught, pc| Telemetry {
        effects: ["XP treinador", "XP Pokémon", "Drop", "Captura", "Shiny"]
            .into_iter()
            .map(|label| dashboard::Effect {
                label: label.into(),
                value: xp.into(),
                source: "Bônus ativo".into(),
            })
            .collect(),
        boosts: vec![dashboard::Boost {
            label: "Evento".into(),
            time: "10 min".into(),
            description: "Bônus ativo".into(),
        }],
        hunt: Some(dashboard::Hunt {
            shiny_seen: Some(seen),
            shiny_caught: Some(caught),
            details: vec![],
        }),
        hunt_target: Some(dashboard::HuntTarget {
            name: "Pikachu".into(),
            level: Some(35),
            sprite: None,
        }),
        species_history: dashboard::SummaryReading::Value(dashboard::SpeciesHistory {
            name: "Pikachu".into(),
            seen,
            caught,
        }),
        pc_counts: dashboard::SummaryReading::Value(pc),
        ..Default::default()
    };
    let old_token = load_status(dir, 1).document_token.unwrap();
    dashboard::telemetry_from_observation(dir, 1, sample("×1,5", 7, 2, [5, 3]), "fixture", &old_token)
        .unwrap();
    let mut telemetry = dashboard::read_telemetry(dir, 1).unwrap().unwrap();
    let old = fixture.now.saturating_sub(600);
    telemetry.effects_at = Some(old);
    telemetry.hunt_at = Some(old);
    telemetry.hunt_target_at = Some(old);
    telemetry.species_history_at = Some(old);
    telemetry.pc_counts_at = Some(old);
    atomic_write(&dir.join("resumo-1-jogo.json"), &telemetry).unwrap();

    set_offline_enabled(dir, 1, true).unwrap();
    offline_page(dir, true).unwrap();
    let settings = chrome_restock_offline::snapshot(dir).unwrap();
    chrome_restock_offline::write_account_state(
        dir,
        1,
        &chrome_restock_offline::AccountState {
            visit: settings.visit,
            character: "fixture".into(),
            ticket: "0123456789abcdef0123456789abcdef".into(),
            phase: chrome_restock_offline::Phase::Parking,
            purchase_due: None,
            sale_due: None,
            park_attempts: 0,
            park_sent_at_ms: None,
        },
    )
    .unwrap();
    let owner = parked_summary_character(dir, 1);
    assert!(!retaining_summary_on_departure(owner.as_deref(), Some("other"), None));
    assert!(!retaining_summary_on_departure(owner.as_deref(), Some("fixture"), Some("other")));
    assert!(!retaining_summary_on_departure(None, Some("fixture"), None));
    if !retaining_summary_on_departure(owner.as_deref(), Some("fixture"), None) {
        dashboard::invalidate_summary_identity(dir, 1).unwrap();
    }
    atomic_write(&status_file(dir, 1), &Status::default()).unwrap();
    assert!(dashboard::read_period(dir, 1, 0).unwrap().parked_offline);
    let mut state = chrome_restock_offline::read_account_state(dir, 1).unwrap().unwrap();
    assert_eq!(state.phase, chrome_restock_offline::Phase::Parking);
    state.phase = chrome_restock_offline::Phase::Parked;
    chrome_restock_offline::write_account_state(dir, 1, &state).unwrap();


    let retained = dashboard::read_period(dir, 1, 0).unwrap();
    assert!(retained.parked_offline);
    assert_eq!(retained.effects.len(), 5);
    assert_eq!(retained.boosts[0].label, "Evento");
    assert_eq!(retained.hunt_target.as_ref().unwrap().name, "Pikachu");
    assert_eq!(retained.species_history.as_ref().unwrap().seen, 7);
    assert_eq!(retained.in_pc, Some([5, 3]));
    assert_eq!(dashboard::read_period(dir, 1, 0).unwrap().in_pc, Some([5, 3]));
    let other_account = dashboard::read_period(dir, 2, 0).unwrap();
    assert!(other_account.effects.is_empty() && other_account.hunt_target.is_none());
    assert_eq!(other_account.in_pc, None);
    #[cfg(feature = "toolbar")]
    {
        let (control, schedule) = load_parked_schedule(dir, 1, &Status::default()).unwrap();
        assert!(control.enabled && control.runs_sales());
        assert!(schedule.purchase_next.is_some() && schedule.sale_next.is_some());
    }

    let mut changed_identity = load_status(dir, 1);
    changed_identity.connected = true;
    changed_identity.character = Some("other-character".into());
    changed_identity.session = Some(format!("{}:changed", std::process::id()));
    changed_identity.document_href = Some("https://pokeafk.io/".into());
    changed_identity.document_token = Some("other-document".into());
    #[cfg(feature = "lives-media")]
    fixture_write_live_document(dir, 1, &changed_identity).unwrap();
    #[cfg(not(feature = "lives-media"))]
    atomic_write(&status_file(dir, 1), &changed_identity).unwrap();
    let switched = dashboard::read_period(dir, 1, 0).unwrap();
    assert!(switched.effects.is_empty() && switched.hunt_target.is_none());
    assert!(switched.species_history.is_none());
    assert_eq!(switched.in_pc, None);

    fixture.connect("reconnected");
    let new_token = load_status(dir, 1).document_token.unwrap();
    let before_refresh = dashboard::read_period(dir, 1, 0).unwrap();
    assert!(!before_refresh.parked_offline);
    assert!(before_refresh.effects.is_empty());
    assert!(before_refresh.hunt_target.is_none());
    dashboard::telemetry_from_observation(
        dir,
        1,
        sample("×2", 8, 3, [6, 4]),
        "fixture",
        &new_token,
    )
    .unwrap();
    let refreshed = dashboard::read_period(dir, 1, 0).unwrap();
    assert!(!refreshed.parked_offline);
    assert!(refreshed.effects_at.is_some_and(|at| at >= fixture.now && at <= epoch_seconds()));
    #[cfg(feature = "lives-media")]
    assert_eq!(refreshed.species_history.as_ref().unwrap().seen, 8);
    #[cfg(not(feature = "lives-media"))]
    assert!(refreshed.species_history.is_none());
    #[cfg(feature = "lives-media")]
    assert_eq!(refreshed.in_pc, Some([6, 4]));
    #[cfg(not(feature = "lives-media"))]
    assert_eq!(refreshed.in_pc, None);

    offline_page(dir, false).unwrap();
    atomic_write(&status_file(dir, 1), &Status::default()).unwrap();
    let unknown = dashboard::read_period(dir, 1, 0).unwrap();
    assert!(!unknown.parked_offline);
    assert!(unknown.effects.is_empty());
    assert!(unknown.hunt_target.is_none());
    assert!(unknown.species_history.is_none());
    assert_eq!(unknown.in_pc, None);
    dashboard::invalidate_summary_identity(dir, 1).unwrap();
    assert!(dashboard::read_telemetry(dir, 1).unwrap().unwrap().observation.is_none());
    assert!(!dir.join("resumo-1-colecao.json").exists());
    let orders = dashboard::read_period(dir, 1, 0).unwrap().orders;
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].amount, Some(50));
}

#[test]
fn immediate_cycles_survive_reopen_and_reset_only_the_selected_account() {
    let fixture = Fixture::new("history");
    fixture.run();
    let dir = &fixture.dir;
    let state = fixture.drawer(json!({"action":"state"}));
    assert_eq!(state["enabled"], true);
    assert_eq!(state["sales_enabled"], true);
    assert_eq!(state["prefs"]["hours"], 1);
    assert_eq!(state["prefs"]["ball_target"], 10);
    assert_eq!(state["sales_hours"], 3);
    assert_eq!(
        state["sales"]["minimum_iv"],
        json!([95, 90, null, null, null])
    );

    for (hours, amounts) in [
        (1, vec![150, 200, 1000]),
        (8, vec![150, 200, 1000, 50]),
        (12, vec![150, 200, 1000, 50, 500]),
        (24, vec![150, 200, 1000, 50, 500, 300]),
    ] {
        let data = dashboard::read_period(dir, 1, fixture.now - hours * 3600).unwrap();
        assert_eq!(data.in_pc, Some([4, 2]));
        assert!(data.hunt.is_none(), "session counts are not Shiny history");
        let rows = data.orders;
        assert_eq!(
            rows.iter().filter_map(|r| r.amount).collect::<Vec<_>>(),
            amounts
        );
        let older_sale = hours >= 12;
        assert_eq!(rows.len(), amounts.len() + 2 + usize::from(older_sale));
        assert_eq!(rows.iter().any(|row| row.kind == "venda_tier"), older_sale);
        assert_eq!(rows[0].receipt.as_ref().unwrap().stock_after, Some(10));
        assert_eq!(rows[1].receipt.as_ref().unwrap().lines[0].quantity, 4);
        assert_eq!(rows[2].sold_tier(), Some(2));
        assert_eq!(rows[3].sold_tier(), Some(1));
        assert_eq!((rows[4].quantity, rows[0].quantity), (2, 3));
    }
    let other = dashboard::read(dir, 2).unwrap();
    assert_eq!(other.orders.len(), 1);
    assert_eq!(other.orders[0].amount, None);
    assert!(other.orders[0].receipt.as_ref().unwrap().partial);
    assert_eq!(other.in_pc, None);
    assert_eq!(
        dashboard::read(dir, 1)
            .unwrap()
            .orders
            .last()
            .unwrap()
            .amount,
        Some(999)
    );

    dashboard::reset(dir, 1).unwrap();
    assert!(dashboard::read_period(dir, 1, 0).unwrap().orders.is_empty());
    assert_eq!(dashboard::read(dir, 1).unwrap().in_pc, Some([4, 2]));
    assert_eq!(dashboard::read(dir, 2).unwrap().orders, other.orders);
    let db = rusqlite::Connection::open(dir.join("historico.sqlite3")).unwrap();
    let retained: i64 = db
        .query_row("SELECT count(*) FROM history WHERE account=1", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(retained, 10);
    let sale_only = fixture.drawer(json!({"action":"auto","routine":"purchase","enabled":false}));
    assert_eq!(sale_only["sales_enabled"], true);
    fixture.drawer(json!({"action":"auto","routine":"sale","enabled":false}));
    fixture.connect("off");
    let off = fixture.drawer(json!({"action":"state"}));
    assert_eq!(off["enabled"], false);
    assert_eq!(off["sales_enabled"], false);
    assert_eq!(off["prefs"]["ball_target"], 10);
}

#[cfg(feature = "toolbar")]
#[test]
#[ignore = "requires an isolated GTK display"]
fn summary_shows_immediate_receipts_and_filters_after_reopen() {
    use gtk::prelude::*;
    use gtk4 as gtk;
    use std::rc::Rc;

    fn widgets(root: &gtk::Widget, class: &str) -> Vec<gtk::Widget> {
        let mut found = Vec::new();
        let mut child = root.first_child();
        while let Some(item) = child {
            child = item.next_sibling();
            if item.has_css_class(class) {
                found.push(item);
            } else {
                found.extend(widgets(&item, class));
            }
        }
        found
    }

    gtk::init().unwrap();
    let fixture = Fixture::new("widgets");
    fixture.run();
    let page = crate::chrome_summary::build(
        &fixture.dir,
        Rc::new(Cell::new(1)),
        Rc::new(|_| {}),
        Rc::new(|| {}),
        None,
    );
    let find = |class: &str| widgets(page.upcast_ref(), class);
    let texts = |class: &str| {
        find(class)
            .into_iter()
            .map(|widget| widget.downcast::<gtk::Label>().unwrap().text().to_string())
            .collect::<Vec<_>>()
    };
    let periods = find("resumo-period");
    assert_eq!(periods.len(), 4);
    assert_eq!(find("resumo-timer-running").len(), 2);
    assert_eq!(find("resumo-timer-off").len(), 6);
    for (button, (title, totals, sold_t2)) in periods.iter().zip([
        ("1h", ["₽1.200", "₽150", "₽1.050"], "1"),
        ("8h", ["₽1.200", "₽200", "₽1.000"], "1"),
        ("12h", ["₽1.700", "₽200", "₽1.500"], "2"),
        ("24h", ["₽1.700", "₽500", "₽1.200"], "2"),
    ]) {
        let button = button.downcast_ref::<gtk::ToggleButton>().unwrap();
        assert_eq!(button.label().as_deref(), Some(title));
        button.set_active(true);
        assert_eq!(texts("resumo-money"), totals, "{title}");
        assert_eq!(
            texts("resumo-stat-value"),
            ["—", "—", "4", "1", "2", sold_t2]
        );
    }
    periods[0]
        .downcast_ref::<gtk::ToggleButton>()
        .unwrap()
        .set_active(true);
    assert_eq!(
        texts("resumo-ledger-name"),
        ["Pedra ×4", "Total da venda", "Pokémon ×2", "Poké Ball ×3"]
    );
    assert_eq!(texts("resumo-ledger-amount"), ["—", "+₽200", "+₽1.000", "−₽150"]);
    let times = texts("resumo-ledger-time");
    assert_eq!(times[0], times[1]);
    assert!(times[..3].iter().all(|time| time.len() == 11 && time.contains('/') && time.contains(':')));
    let tiers = find("resumo-tier");
    assert_eq!(tiers.len(), 5);
    let select = |index: usize, active| {
        tiers[index]
            .downcast_ref::<gtk::ToggleButton>()
            .unwrap()
            .set_active(active);
    };
    assert_eq!(texts("resumo-species-name"), ["Fixture B", "Fixture A"]);
    select(0, true);
    assert_eq!(texts("resumo-species-name"), ["Fixture A"]);
    select(1, true);
    assert_eq!(texts("resumo-species-name"), ["Fixture B", "Fixture A"]);
    select(0, false);
    assert_eq!(texts("resumo-species-name"), ["Fixture B"]);
    select(1, false);
    select(4, true);
    assert!(texts("resumo-species-name").is_empty());
    assert_eq!(texts("resumo-money"), ["₽1.200", "₽150", "₽1.050"]);
    select(4, false);

    let accounts = find("resumo-account");
    accounts[1]
        .downcast_ref::<gtk::Button>()
        .unwrap()
        .emit_clicked();
    assert_eq!(texts("resumo-money"), ["—", "₽0", "—"]);
    assert_eq!(texts("resumo-ledger-name"), ["Loot ×3"]);
    assert_eq!(texts("resumo-ledger-amount"), ["—"]);
    assert_eq!(texts("resumo-stat-value"), ["—", "—", "—", "0", "—", "0"]);
    assert!(texts("resumo-species-name").is_empty());
    accounts[0]
        .downcast_ref::<gtk::Button>()
        .unwrap()
        .emit_clicked();
    assert_eq!(texts("resumo-money"), ["₽1.200", "₽150", "₽1.050"]);
    assert_eq!(texts("resumo-species-name"), ["Fixture B", "Fixture A"]);

    // Jogo hides the page window. Returning within the refresh interval must still
    // pick up independent HUD and PC updates, without creating another receipt.
    let window = gtk::Window::builder().child(&page).build();
    window.set_visible(true);
    assert!(page.is_mapped());
    let receipts = find("resumo-ledger-name");
    window.set_visible(false);
    assert!(!page.is_mapped());
    dashboard::record_collection(&fixture.dir, 1, [9, 6]).unwrap();
    let status = load_status(&fixture.dir, 1);
    dashboard::telemetry_from_observation(
        &fixture.dir,
        1,
        dashboard::Telemetry {
            hunt_target: Some(dashboard::HuntTarget {
                name: "Wartortle".into(),
                level: Some(35),
                sprite: None,
            }),
            ..Default::default()
        },
        "fixture",
        status.document_token.as_deref().unwrap(),
    )
    .unwrap();
    assert_eq!(texts("resumo-stat-value"), ["—", "—", "4", "1", "2", "1"]);
    window.set_visible(true);
    assert!(page.is_mapped());
    assert_eq!(texts("resumo-stat-value"), ["—", "—", "9", "1", "6", "1"]);
    assert_eq!(texts("resumo-hunt-name")[0], "Wartortle");
    assert_eq!(find("resumo-ledger-name"), receipts, "unchanged receipts were rebuilt");
    assert_eq!(texts("resumo-money"), ["₽1.200", "₽150", "₽1.050"]);
    window.close();
}
