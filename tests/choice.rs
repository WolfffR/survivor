// Выбор улучшения: N из пула, а не весь пул.
//
// Владелец запретил потолок «сколько влезет в меню». Здесь проверяется, что
// размер предложения — правило игры (limits.choice_count), что оно
// детерминировано от сида и не зависит от порядка загрузки контента,
// и что применить можно только показанное.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-choice-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

/// Арена с `count` улучшениями и `choice_count` в пределах.
fn arena(name: &str, seed: u64, count: usize, choice_count: u32) -> Battle {
    let d = scratch(name);
    let ups: Vec<String> = (0..count)
        .map(|i| format!(r#"{{"id":"u{i}","effects":[{{"kind":"add_damage","amount":1}}]}}"#))
        .collect();
    fs::write(
        d.join("c.json"),
        format!(
            r#"{{"mod":"core","seed":{seed},"hero":{{"hp":100,"speed":0}},
                "limits":{{"choice_count":{choice_count}}},
                "enemies":[{{"id":"slime","hp":1,"speed":0}}],
                "upgrades":[{}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":1}}]}},
                         {{"id":"w2","spawns":[{{"enemy":"core:slime","count":1}}]}},
                         {{"id":"w3","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#,
            ups.join(",")
        ),
    )
    .unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

/// Довести бой до открытого предложения, шагая по тику.
fn open_choice(mut b: Battle) -> Battle {
    b.kill_all_for_tests();
    // run() бросает ошибку, если открылся выбор: шагаем сами.
    for _ in 0..10 {
        if b.awaiting_choice() {
            break;
        }
        b.step_once().unwrap();
    }
    assert!(
        b.awaiting_choice(),
        "выбор обязан открыться после зачистки волны"
    );
    b
}

#[test]
fn offered_count_equals_the_rule_not_the_pool_size() {
    for (pool, n) in [(10usize, 3u32), (5, 2), (2, 3), (1, 3)] {
        let b = open_choice(arena(&format!("n{pool}-{n}"), 7, pool, n));
        let got = b.choice_options().len();
        let want = (n as usize).min(pool);
        assert_eq!(got, want, "пул {pool}, правило {n}: ожидалось {want}, дано {got}");
    }
}

#[test]
fn offered_keys_are_a_subset_of_the_pool_without_repeats() {
    let b = open_choice(arena("subset", 3, 10, 4));
    let got = b.choice_options();
    assert_eq!(got.len(), 4, "четыре варианта");
    let mut uniq = got.clone();
    uniq.sort();
    uniq.dedup();
    assert_eq!(uniq.len(), 4, "без повторов: {got:?}");
    for k in &got {
        assert!(k.starts_with("core:u"), "ключ из пула: {k}");
    }
}

#[test]
fn same_seed_gives_the_same_offer() {
    let a = open_choice(arena("seed-a", 4242, 10, 3)).choice_options();
    let b = open_choice(arena("seed-b", 4242, 10, 3)).choice_options();
    assert_eq!(a, b, "один сид — одно предложение, в том же порядке");
}

#[test]
fn different_seeds_give_different_offers() {
    let mut seen = std::collections::HashSet::new();
    for seed in 1..=12u64 {
        let got = open_choice(arena(&format!("s{seed}"), seed, 12, 3)).choice_options();
        seen.insert(got.join(","));
    }
    assert!(seen.len() > 3, "разные сиды не должны давать одно и то же: {seen:?}");
}

#[test]
fn offer_does_not_depend_on_content_load_order() {
    // Те же улучшения, записанные в обратном порядке в другой файл —
    // предложение обязано совпасть: пул сортируется, а не обходится как HashMap.
    let d1 = scratch("order-1");
    let d2 = scratch("order-2");
    let ups = |rev: bool| {
        let v: Vec<String> = (0..8)
            .map(|i| format!(r#"{{"id":"u{i}","effects":[{{"kind":"add_damage","amount":1}}]}}"#))
            .collect();
        if rev { v.into_iter().rev().collect::<Vec<_>>() } else { v }
    };
    for (d, rev) in [(&d1, false), (&d2, true)] {
        fs::write(
            d.join("c.json"),
            format!(
                r#"{{"mod":"core","seed":99,"hero":{{"hp":100,"speed":0}},
                    "limits":{{"choice_count":3}},
                    "enemies":[{{"id":"slime","hp":1,"speed":0}}],
                    "upgrades":[{}],
                    "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":1}}]}},
                             {{"id":"w2","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#,
                ups(rev).join(",")
            ),
        )
        .unwrap();
    }
    let a = open_choice(Battle::new(load_dir(&d1).unwrap()).unwrap()).choice_options();
    let b = open_choice(Battle::new(load_dir(&d2).unwrap()).unwrap()).choice_options();
    assert_eq!(a, b, "порядок в файле не должен влиять на предложение");
}

#[test]
fn reading_the_offer_twice_does_not_reroll_it() {
    let b = open_choice(arena("reroll", 5, 10, 3));
    let first = b.choice_options();
    let second = b.choice_options();
    let third = b.choice_options();
    assert_eq!(first, second, "повторное чтение не разыгрывает заново");
    assert_eq!(second, third, "и в третий раз тоже");
}

#[test]
fn choosing_a_key_outside_the_offer_is_refused() {
    let mut b = open_choice(arena("outside", 8, 10, 3));
    let offered = b.choice_options();
    // Находим ключ из пула, которого нет в предложении.
    let missing = (0..10)
        .map(|i| format!("core:u{i}"))
        .find(|k| !offered.contains(k))
        .expect("в пуле из 10 при предложении 3 обязан быть лишний ключ");

    let e = b.choose(&missing).expect_err("ключ вне предложения обязан отвергаться");
    assert!(
        format!("{e:?}").contains("нет в предложении"),
        "ошибка обязана объяснять причину: {e:?}"
    );
    assert!(b.awaiting_choice(), "выбор остался открыт");
    assert_eq!(b.bonus(), 0, "бонус не изменился");
}

#[test]
fn choosing_an_offered_key_applies_exactly_once() {
    let mut b = open_choice(arena("once", 11, 10, 3));
    let pick = b.choice_options()[0].clone();
    b.choose(&pick).expect("ключ из предложения принимается");
    assert_eq!(b.bonus(), 1, "применено ровно один раз");

    // повторный тап того же ключа — выбора уже нет
    let e = b.choose(&pick).expect_err("повторный тап обязан отвергаться");
    assert!(format!("{e:?}").contains("не открыт"), "{e:?}");
    assert_eq!(b.bonus(), 1, "бонус не удвоился");
}

#[test]
fn second_offer_is_a_new_draw() {
    let mut b = open_choice(arena("second", 13, 12, 3));
    let first = b.choice_options();
    let pick = first[0].clone();
    b.choose(&pick).unwrap();
    // следующая волна, зачистка, новое предложение
    b.kill_all_for_tests();
    b.run(20, None).unwrap();
    if b.awaiting_choice() {
        let second = b.choice_options();
        assert_eq!(second.len(), 3, "во втором предложении тоже три");
        assert!(
            second.iter().any(|k| k != &pick),
            "второе предложение — новый розыгрыш, а не копия первого"
        );
    }
}

#[test]
fn offer_is_stable_across_a_restart_with_the_same_seed() {
    // Бой пересоздан с нуля с тем же сидом — предложение обязано совпасть.
    let first = open_choice(arena("restart-1", 777, 10, 3)).choice_options();
    let second = open_choice(arena("restart-2", 777, 10, 3)).choice_options();
    assert_eq!(first, second);
}


#[test]
fn the_serial_grows_with_each_offer() {
    let mut b = open_choice(arena("serial", 33, 10, 2));
    let s1 = b.choice_serial();
    let pick = b.choice_options()[0].clone();
    b.choose_at(s1, &pick).unwrap();

    b.kill_all_for_tests();
    for _ in 0..10 {
        if b.awaiting_choice() {
            break;
        }
        b.step_once().unwrap();
    }
    if b.awaiting_choice() {
        assert!(b.choice_serial() > s1, "номер обязан расти: было {s1}, стало {}", b.choice_serial());
    }
}


#[test]
fn choose_at_refuses_any_serial_other_than_the_current_one() {
    // Охрана номера проверяется напрямую: бой сам номер не подделывает,
    // а UI может прислать и устаревший, и выдуманный.
    let mut b = open_choice(arena("serial-guard", 41, 10, 3));
    let current = b.choice_serial();
    let pick = b.choice_options()[0].clone();
    let bonus_before = b.bonus();

    for wrong in [current + 1, current + 99, current.wrapping_sub(1)] {
        if wrong == current {
            continue;
        }
        let e = b
            .choose_at(wrong, &pick)
            .expect_err("чужой номер обязан отвергаться");
        assert!(
            format!("{e:?}").contains("закрыто"),
            "номер {wrong} при текущем {current}: {e:?}"
        );
        assert_eq!(b.bonus(), bonus_before, "номер {wrong} не применил улучшение");
        assert!(b.awaiting_choice(), "меню осталось открыто после отказа");
    }

    // а с верным номером — принимается
    b.choose_at(current, &pick).expect("верный номер принимается");
    assert_eq!(b.bonus(), bonus_before + 1, "улучшение применилось");
}
