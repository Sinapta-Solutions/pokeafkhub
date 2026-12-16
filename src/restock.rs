use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path, time::Duration};

pub const BALLS: [&str; 5] = [
    "Poké Ball",
    "Great Ball",
    "Super Ball",
    "Ultra Ball",
    "AFK Ball",
];
pub const POTIONS: [&str; 3] = ["Poção", "Superpoção", "Hiperpoção"];
pub const REVIVER: &str = "Reviver";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub hours: u32,
    pub ball_kind: u32,
    pub ball_target: u32,
    pub potion_kind: u32,
    pub potion_target: u32,
    pub revive_target: u32,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            hours: 2,
            ball_kind: 0,
            ball_target: 0,
            potion_kind: 0,
            potion_target: 0,
            revive_target: 0,
        }
    }
}

impl Preferences {
    pub fn read(path: &Path) -> Self {
        let prefs: Self = fs::read(path)
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        prefs.normalized()
    }

    pub fn normalized(mut self) -> Self {
        self.hours = self.hours.clamp(1, 168);
        self.ball_kind = self.ball_kind.min(BALLS.len() as u32 - 1);
        self.potion_kind = self.potion_kind.min(POTIONS.len() as u32 - 1);
        self.ball_target = self.ball_target.min(100_000);
        self.potion_target = self.potion_target.min(100_000);
        self.revive_target = self.revive_target.min(100_000);
        self
    }

    pub fn write(self, path: &Path) -> io::Result<()> {
        let temporary = path.with_extension("new");
        fs::write(&temporary, serde_json::to_vec_pretty(&self)?)?;
        fs::rename(temporary, path)
    }

    pub fn interval(self) -> Duration {
        Duration::from_secs(u64::from(self.hours) * 3600)
    }

    pub fn items(self) -> impl Iterator<Item = (&'static str, u32)> {
        [
            (BALLS[self.ball_kind as usize], self.ball_target),
            (POTIONS[self.potion_kind as usize], self.potion_target),
        ]
        .into_iter()
        .chain((self.revive_target > 0).then_some((REVIVER, self.revive_target)))
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct ItemStock {
    pub stock: u32,
    pub price: u32,
    pub available: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Order {
    pub quantity: u32,
    pub total: u64,
}

pub fn order(target: u32, item: &ItemStock) -> Result<Option<Order>, &'static str> {
    let quantity = target.saturating_sub(item.stock);
    if quantity == 0 {
        return Ok(None);
    }
    if !item.available || item.price == 0 {
        return Err("Item indisponível no Poké Mart.");
    }
    Ok(Some(Order {
        quantity,
        total: u64::from(quantity) * u64::from(item.price),
    }))
}

pub fn limit_order_to_budget(mut order: Order, price: u32, budget: u64) -> Option<Order> {
    if price == 0 {
        return None;
    }
    order.quantity = order
        .quantity
        .min((budget / u64::from(price)).min(u64::from(u32::MAX)) as u32);
    if order.quantity == 0 {
        return None;
    }
    order.total = u64::from(order.quantity) * u64::from(price);
    Some(order)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_selections_keep_their_meaning_when_new_items_are_added() {
        let old: Preferences = serde_json::from_str(
            r#"{"ball_kind":3,"ball_target":450,"potion_kind":1,"potion_target":385}"#,
        )
        .unwrap();
        assert_eq!(
            old.normalized().items().collect::<Vec<_>>(),
            [("Ultra Ball", 450), ("Superpoção", 385)]
        );
        let updated = Preferences {
            ball_kind: 4,
            potion_kind: 2,
            ..old
        };
        assert_eq!(
            updated.normalized().items().collect::<Vec<_>>(),
            [("AFK Ball", 450), ("Hiperpoção", 385)]
        );
    }

    #[test]
    fn fills_only_the_deficit() {
        let item = ItemStock {
            stock: 3200,
            price: 60,
            available: true,
        };
        assert_eq!(
            order(4000, &item),
            Ok(Some(Order {
                quantity: 800,
                total: 48_000
            }))
        );
        assert_eq!(order(3200, &item), Ok(None));
        assert_eq!(order(1000, &item), Ok(None));
        assert_eq!(order(0, &item), Ok(None));
    }

    #[test]
    fn limits_orders_to_whole_units_within_each_equal_budget() {
        for (quantity, price, budget, expected) in [
            (
                8,
                10,
                60,
                Some(Order {
                    quantity: 6,
                    total: 60,
                }),
            ),
            (
                4,
                30,
                60,
                Some(Order {
                    quantity: 2,
                    total: 60,
                }),
            ),
            (
                8,
                10,
                46,
                Some(Order {
                    quantity: 4,
                    total: 40,
                }),
            ),
            (
                4,
                20,
                46,
                Some(Order {
                    quantity: 2,
                    total: 40,
                }),
            ),
            (
                2,
                40,
                46,
                Some(Order {
                    quantity: 1,
                    total: 40,
                }),
            ),
            (
                1,
                10,
                60,
                Some(Order {
                    quantity: 1,
                    total: 10,
                }),
            ),
            (2, 50, 49, None),
            (2, 50, 0, None),
            (2, 0, 50, None),
        ] {
            assert_eq!(
                limit_order_to_budget(
                    Order {
                        quantity,
                        total: u64::from(quantity) * u64::from(price),
                    },
                    price,
                    budget,
                ),
                expected,
            );
        }
    }

    #[test]
    fn unavailable_item_does_not_produce_order() {
        let item = ItemStock {
            stock: 3200,
            price: 60,
            available: false,
        };
        assert!(order(4000, &item).is_err());
    }
}
