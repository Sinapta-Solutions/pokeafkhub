use super::*;
use crate::chrome_dashboard as dashboard;

struct Fixture {
    dir: PathBuf,
    now: u64,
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
        let fixture = Self {
            dir,
            now: epoch_seconds(),
        };
        fixture.connect("first");
        fixture
    }

    fn connect(&self, session: &str) {
        prepare(&self.dir).unwrap();
        let mut status = Status {
            connected: true,
            character: Some("fixture".into()),
            session: Some(session.into()),
            ..Status::default()
        };
        if let Some(control) = read_controls(&self.dir).unwrap().get("fixture") {
            control.publish(&mut status);
        }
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
            assert!(drawer_request(&self.dir, 1, serde_json::from_value(request).unwrap(),
                Some("fixture"), Some("first"), "first", &mut None).unwrap_err().contains("venda"));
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
        ["Loot ×4", "Pokémon ×2", "Poké Ball ×3"]
    );
    assert_eq!(texts("resumo-ledger-amount"), ["+₽200", "+₽1.000", "−₽150"]);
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
    dashboard::telemetry(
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
