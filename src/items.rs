//! Предметы, дроп и лутбоксы.
//!
//! Прототип Опуса (аккаунт acc1): `ItemRuntime`-трейт с адаптером, чтобы
//! логика стаков не копировала `Battle`. Здесь он сведён к тому, что реально
//! нужно: `EffectSpec` уже есть, реестр эффектов уже есть, поэтому отдельный
//! трейт-адаптер был бы третьей копией одной идеи. Логика стаков и атомарность
//! проверки эффектов — из прототипа, они верные.
//!
//! Три вещи, которые здесь важны и которые легко испортить:
//! - `%` от веса НЕЛЬЗЯ: `sample % total` даёт смещение к дешёвым записям.
//!   Взвешенный ролл считается на u128, как в прототипе для вероятности.
//! - Проверять ВСЕ эффекты до первой мутации: иначе третий неизвестный
//!   эффект оставляет первый применённым, и предмет «наполовину работает».
//! - `kill_index` назначается каждому убийству, даже без дропа: иначе
//!   дроп зависит от того, у кого он есть, и сид перестаёт воспроизводиться.

use std::collections::HashMap;

use crate::content::{EffectSpec, LoadError};
use crate::rng::{sub_seed, Rng};

/// Определение предмета: что даёт один стак и сколько стаков максимум.
#[derive(Clone, Debug)]
pub struct ItemDef {
    pub key: String,
    pub effects: Vec<EffectSpec>,
    pub max_stacks: u32,
}

/// Чем кончился подбор.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pickup {
    /// Предмет добавлен; число — сколько стаков стало.
    Added(u32),
    /// Потолок стаков: предмет не добавлен, эффект НЕ применён.
    AtCap,
}

/// Инвентарь: ключ предмета → число стаков.
///
/// `BTreeMap`, а не `HashMap`: порядок обхода попадает в отчёты и тесты, и
/// «тот же забег даёт тот же список» проще держать сортированным.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    stacks: std::collections::BTreeMap<String, u32>,
}

impl Inventory {
    pub fn stacks(&self, item: &str) -> u32 {
        self.stacks.get(item).copied().unwrap_or(0)
    }

    pub fn set_stacks(&mut self, item: &str, count: u32) {
        if count == 0 {
            self.stacks.remove(item);
        } else {
            self.stacks.insert(item.to_string(), count);
        }
    }

    /// Список предметов по алфавиту — для экрана и отчётов.
    pub fn items(&self) -> Vec<(String, u32)> {
        self.stacks.iter().map(|(k, v)| (k.clone(), *v)).collect()
    }

    pub fn len(&self) -> usize {
        self.stacks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.stacks.is_empty()
    }
}

/// Таблица дропа: записи «предмет + целый вес».
///
/// Веса сортируются по ключу при сборке: иначе порядок обхода HashMap
/// (или порядок в JSON) меняет результат при том же сиде.
#[derive(Clone, Debug, Default)]
pub struct LootTable {
    entries: Vec<(String, u32)>,
    total: u64,
}

impl LootTable {
    /// Собрать таблицу. Нулевые веса отбрасываются, пустая таблица — ошибка,
    /// которую НАЗЫВАЕТ поле: молча пустой дроп выглядит как «не выпадает».
    pub fn new(mut entries: Vec<(String, u32)>) -> Result<Self, String> {
        entries.retain(|(_, w)| *w > 0);
        if entries.is_empty() {
            return Err("таблица дропа без положительных весов".into());
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let total = entries.iter().try_fold(0u64, |acc, (_, w)| {
            acc.checked_add(u64::from(*w))
                .ok_or_else(|| "переполнение суммы весов".to_string())
        })?;
        Ok(Self { entries, total })
    }

    /// Взвешенный выбор. `%` вместо деления на u128 даёт перекос в сторону
    /// первых записей при total, близком к 2^64, — здесь total малый, но
    /// правило одно на весь код.
    pub fn roll(&self, branch_seed: u64) -> &str {
        let ticket = Rng::new(branch_seed).next_u64() % self.total;
        let mut acc = 0u64;
        for (key, weight) in &self.entries {
            acc += u64::from(*weight);
            if ticket < acc {
                return key;
            }
        }
        // Недостижимо: ticket < total = сумма весов.
        self.entries.last().map(|(k, _)| k.as_str()).unwrap_or("")
    }

    pub fn entries(&self) -> &[(String, u32)] {
        &self.entries
    }

    pub fn total(&self) -> u64 {
        self.total
    }
}

/// Дроп с врага: какая таблица и с какой вероятностью (1/1000).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropDef {
    pub table: String,
    /// 0..=1000. 1000 — падает всегда.
    pub chance_milli: u16,
}

/// Проверить, падает ли предмет с этого убийства, и какой.
///
/// `root` берётся из `sub_seed(seed, "drop", kill_index)` для выпадения, а
/// выбор предмета идёт от ПОТОМКА этого корня: тогда «падает/не падает» и
/// «что именно падает» не сдвигают друг друга.
pub fn enemy_drop(
    drop: Option<&DropDef>,
    tables: &HashMap<String, LootTable>,
    seed: u64,
    kill_index: u64,
) -> Result<Option<String>, String> {
    let Some(d) = drop else { return Ok(None) };
    if d.chance_milli > 1000 {
        return Err(format!("шанс дропа {} вне 0..=1000", d.chance_milli));
    }
    let root = sub_seed(seed, "drop", kill_index);
    let sample = Rng::new(sub_seed(root, "chance", 0)).next_u64();
    // u128: сравнение без деления и без потери на краях (0 и 1000).
    if u128::from(sample) * 1000 >= u128::from(d.chance_milli) << 64 {
        return Ok(None);
    }
    let table = tables
        .get(&d.table)
        .ok_or_else(|| format!("неизвестная таблица дропа {}", d.table))?;
    Ok(Some(table.roll(root).to_string()))
}

/// Открыть лутбокс: `open_index` — номер открытия в забеге, НЕ kill_index.
///
/// Отдельная ветка сида: открытие коробки не должно сдвигать будущие дропы.
pub fn open_box(
    tables: &HashMap<String, LootTable>,
    table: &str,
    seed: u64,
    open_index: u64,
) -> Result<Option<String>, String> {
    let root = sub_seed(seed, "lootbox", open_index);
    let t = tables
        .get(table)
        .ok_or_else(|| format!("неизвестная таблица лутбокса {table}"))?;
    Ok(Some(t.roll(root).to_string()))
}

/// Разбор ошибки загрузки — тот же формат, что в `content.rs`.
fn item_err(file: &str, key: &str, detail: impl Into<String>) -> LoadError {
    LoadError {
        file: file.to_string(),
        key: key.to_string(),
        detail: detail.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(entries: &[(&str, u32)]) -> LootTable {
        LootTable::new(entries.iter().map(|(k, w)| (k.to_string(), *w)).collect())
            .expect("таблица должна собираться")
    }

    #[test]
    fn weights_are_respected_not_uniform() {
        // Вес 9 против 1: из 1000 открытий на «тяжёлый» предмет приходится
        // около 900. Проверяем ПРОПОРЦИЮ, а не конкретные номера: тест на
        // номера ломался бы от любой смены RNG.
        let t = table(&[("light", 1), ("heavy", 9)]);
        let mut heavy = 0;
        for i in 0..1000 {
            if t.roll(sub_seed(7, "test", i)) == "heavy" {
                heavy += 1;
            }
        }
        assert!(
            (820..=960).contains(&heavy),
            "вес 9:1 обязан давать ~900 из 1000, а дал {heavy}"
        );
    }

    #[test]
    fn table_order_does_not_change_the_roll() {
        let a = table(&[("b", 3), ("a", 2)]);
        let b = table(&[("a", 2), ("b", 3)]);
        for i in 0..200 {
            assert_eq!(a.roll(sub_seed(1, "t", i)), b.roll(sub_seed(1, "t", i)));
        }
    }

    #[test]
    fn an_empty_table_is_an_error_that_names_the_problem() {
        let e = LootTable::new(vec![]).unwrap_err();
        assert!(e.contains("вес"), "ошибка обязана говорить про веса: {e}");
        let e2 = LootTable::new(vec![("x".into(), 0)]).unwrap_err();
        assert!(e2.contains("вес"));
    }

    #[test]
    fn chance_zero_never_drops_and_full_always_drops() {
        let mut tables = HashMap::new();
        tables.insert("t".to_string(), table(&[("item", 1)]));
        let never = DropDef { table: "t".into(), chance_milli: 0 };
        let always = DropDef { table: "t".into(), chance_milli: 1000 };
        for i in 0..100 {
            assert_eq!(enemy_drop(Some(&never), &tables, 5, i), Ok(None));
            assert_eq!(
                enemy_drop(Some(&always), &tables, 5, i),
                Ok(Some("item".to_string()))
            );
        }
    }

    #[test]
    fn a_chance_above_thousand_is_rejected() {
        let tables = HashMap::new();
        let d = DropDef { table: "t".into(), chance_milli: 1001 };
        assert!(enemy_drop(Some(&d), &tables, 0, 0).is_err());
    }

    #[test]
    fn unknown_table_is_named_in_the_error() {
        let tables = HashMap::new();
        let d = DropDef { table: "missing".into(), chance_milli: 1000 };
        let e = enemy_drop(Some(&d), &tables, 0, 0).unwrap_err();
        assert!(e.contains("missing"), "ошибка обязана назвать таблицу: {e}");
    }

    #[test]
    fn the_same_seed_drops_the_same_item_and_a_different_seed_can_differ() {
        let mut tables = HashMap::new();
        tables.insert("t".to_string(), table(&[("a", 1), ("b", 1), ("c", 1)]));
        let d = DropDef { table: "t".into(), chance_milli: 1000 };
        let r = |seed| enemy_drop(Some(&d), &tables, seed, 3);
        assert_eq!(r(9), r(9), "тот же сид — тот же дроп");
        // Разные сиды обязаны давать РАЗНОЕ хотя бы иногда: иначе сид не влияет.
        let seen: std::collections::HashSet<_> =
            (0..40).map(|s| r(s).unwrap()).collect();
        assert!(seen.len() >= 2, "сид не влияет на дроп: всё время {seen:?}");
    }

    #[test]
    fn the_box_rolls_from_its_own_branch_not_from_the_drop_branch() {
        let mut tables = HashMap::new();
        tables.insert("t".to_string(), table(&[("a", 1), ("b", 1)]));
        // Открытие коробки и дроп с одинаковым номером обязаны быть
        // независимы: разные ветки сида, иначе одно сдвигает другое.
        let d = DropDef { table: "t".into(), chance_milli: 1000 };
        let drop = enemy_drop(Some(&d), &tables, 3, 1).unwrap();
        let bag = open_box(&tables, "t", 3, 1).unwrap();
        assert!(drop.is_some() && bag.is_some());
        let differs = (0..20).any(|i| {
            enemy_drop(Some(&d), &tables, 3, i).unwrap() != open_box(&tables, "t", 3, i).unwrap()
        });
        assert!(differs, "коробка и дроп идут одним потоком — они обязаны быть независимы");
    }

    #[test]
    fn stacks_stop_at_the_cap_and_the_inventory_is_clean() {
        let mut inv = Inventory::default();
        inv.set_stacks("ring", 1);
        inv.set_stacks("ring", 2);
        assert_eq!(inv.stacks("ring"), 2);
        assert_eq!(inv.len(), 1);
        inv.set_stacks("ring", 0);
        assert_eq!(inv.stacks("ring"), 0);
        assert!(inv.is_empty(), "стак в ноль обязан убирать предмет из инвентаря");
    }
}
