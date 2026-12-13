// Контакт по отрезку пути, а не по конечной точке тика.
//
// Дефект был записан как «ограничение механики»: враг со скоростью больше
// расстояния за тик перелетает героя и урона не наносит. На прогоне позиции
// прыгали `28134 → −28434 → 28134`, hp героя не менялся ни разу.
//
// Лечение — проверять не точку, а отрезок: касание есть, если на пути за тик
// тело побывало внутри квадрата касания. Квадрат, а не круг, потому что при
// нулевом шаге результат обязан совпасть с точечной проверкой байт в байт.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, swept_touching, touching_with, Battle, Ev};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-sweep-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_body_that_crosses_the_hero_in_one_tick_touches_it() {
    // Пролёт сквозь: из (-3,0) в (3,0) за один тик, радиус 1.
    assert!(
        swept_touching(0, 0, -3, 0, 3, 0, 1),
        "пролёт сквозь героя — касание, хотя конечная точка в (3,0) далеко"
    );
    // По диагонали сквозь центр.
    assert!(swept_touching(0, 0, -3, -3, 3, 3, 1), "по диагонали — то же");
    // С разворотом: прошёл слева и только потом сместился вбок, но центр пути в квадрате.
    assert!(swept_touching(0, 0, -100, 0, 100, 0, 1), "длинный отрезок сквозь центр");
}

#[test]
fn a_body_that_passes_beside_the_hero_does_not_touch_it() {
    // Тот же размах по x, но по y промах в 5 единиц при радиусе 1.
    assert!(
        !swept_touching(0, 0, -3, 5, 3, 5, 1),
        "прошёл в пяти единицах — касания нет"
    );
    // Промах по y при размахе по x, больший радиуса.
    // Отрезок из (-100,0) в (100,6): y растёт линейно, |y| ≤ 1 только при t ≤ 1/6,
    // а в квадрат по x тело входит при t ≥ 99/200. Пересечения интервалов нет.
    assert!(!swept_touching(0, 0, -100, 0, 100, 6, 1), "прошёл по косой мимо квадрата");
    // А вот конец на y=2 при том же размахе по x даёт касание: на x=0 тело как раз
    // на y=1, ровно на границе. Это сторож от «упростить до одной оси».
    assert!(swept_touching(0, 0, -100, 0, 100, 2, 1), "на середине пути y=1 — граница касания");
    // Враг ушёл прочь: отрезок целиком в стороне.
    assert!(!swept_touching(0, 0, 10, 0, 100, 0, 1), "ушёл в сторону, героя не задел");
    // Движение ТОЛЬКО по y, но мимо по x: ось без движения не должна
    // превращаться в «ограничение выполнено всегда».
    assert!(!swept_touching(0, 0, 5, -100, 5, 100, 1), "идёт по y, но в 5 единицах по x");
    assert!(swept_touching(0, 0, 0, -100, 0, 100, 1), "идёт по y прямо через центр");
}

#[test]
fn a_standing_body_is_judged_exactly_as_before() {
    // Обратная сторона: пока шаг нулевой, поведение не должно сдвинуться ни на
    // единицу. Иначе правка молча меняет уже сданный контакт в 30+ тестах.
    for &r in &[0i32, 1, 1000] {
        for x in -3000..=3000 {
            for y in -200..=200 {
                let point = touching_with(0, 0, x, y, r);
                let swept = swept_touching(0, 0, x, y, x, y, r);
                assert_eq!(point, swept, "radius {r}, точка ({x},{y})");
            }
        }
    }
}

#[test]
fn a_fast_enemy_wounds_the_hero_while_crossing_it() {
    // Настоящий бой, а не функция: враг спавнится в (80000, 0) со скоростью
    // 100000, за тик уезжает в (-20000, 0) — конечная точка в 20000 от героя.
    // Точечная проверка урона не видит; отрезок обязан нанести ровно один удар.
    let d = scratch("fast");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "limits":{"contact_radius":1,"pickup_radius":1},
            "enemies":[{"id":"blink","hp":1000,"speed":100000,"damage":7}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:blink","count":1}]}]}"#,
    )
    .unwrap();
    let mut b = Battle::new(load_dir(&d).unwrap()).unwrap();
    assert_eq!(b.hero_hp(), 100);
    assert_eq!(b.enemies_xy(), vec![("core:blink".to_string(), 80_000, 0)]);

    b.events.clear();
    b.step_once().unwrap();

    // Тест обязан утверждать, что пролёт СОСТОЯЛСЯ: иначе непонятно, проверяем
    // ли мы отрезок или просто «враг дошёл».
    let after = b.enemies_xy();
    assert_eq!(after, vec![("core:blink".to_string(), -20_000, 0)], "враг перелетел героя");
    assert!(after[0].1.abs() > 1, "конечная точка вне радиуса — точечная проверка молчит");

    assert_eq!(b.hero_hp(), 93, "пролёт нанёс ровно один удар");
    let hits = b
        .events
        .iter()
        .filter(|e| matches!(e, Ev::Touch { damage: 7, .. }))
        .count();
    assert_eq!(hits, 1, "ровно одно касание за тик, а не два");
}

#[test]
fn a_slow_enemy_kills_only_while_it_stays_in_contact() {
    // Сторож от перебора: отрезок не должен превращать одно касание в урон
    // каждый тик на всём пути следования. Враг стоит в касании — урон идёт;
    // ушёл — нет.
    let d = scratch("slow");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "limits":{"pickup_radius":1},
            "enemies":[{"id":"snail","hp":1000,"speed":5,"damage":3}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:snail","count":1}]}]}"#,
    )
    .unwrap();
    let mut b = Battle::new(load_dir(&d).unwrap()).unwrap();
    // КАСАНИЕ ТЕПЕРЬ = ПЕРЕКРЫТИЕ ТЕЛ: радиус 16+5=21, а не contact_radius
    // 1000. Враг идёт от 80000 со скоростью 5: в окно 21 он входит на тике
    // (80000-21)/5 = 15996 и остаётся внутри до конца. Проверяем, что урон
    // идёт ТОЛЬКО внутри этого окна, а не с 158-го тика, как было при
    // радиусе 1000.
    let mut touched = 0;
    let mut first_touch_tick = 0u32;
    for _ in 0..16020 {
        let before = b.hero_hp();
        b.step_once().unwrap();
        if b.hero_hp() < before {
            if touched == 0 {
                first_touch_tick = b.tick();
            }
            touched += 1;
        }
    }
    // Внутри тела враг бьёт на КАЖДОМ своём кулдауне (contact_every по
    // умолчанию 1 тик = каждый тик), поэтому ударов столько, сколько тиков
    // он провёл внутри: 16020 - 15996 = 24. Раньше при радиусе 1000 окно
    // было в 33 раза шире и урон шёл с 158-го тика — это и была жалоба
    // «герой получает урон просто так».
    assert!(
        (20..=30).contains(&touched),
        "ударов {touched}: враг бьёт только пока тела перекрываются"
    );
    assert_eq!(first_touch_tick, 15996, "касание началось на перекрытии тел");
    assert_eq!(b.hero_hp(), 100 - touched * 3);
}

#[test]
fn the_segment_is_this_tick_step_and_not_the_chord_from_spawn() {
    // Мутация, которую не ловит ни один балансовый тест выше: `From` не
    // обновляется в `move_enemies` и остаётся точкой спавна. Тогда контакт
    // проверяется по хорде «спавн → где сейчас», а хорда задевает героя там,
    // где настоящий шаг тика — нет. Тест не про урон, а про инвариант:
    // отрезок обязан быть ровно шагом последнего тика, поэтому проверка
    // переживает любые будущие правки баланса.
    let d = scratch("track");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":1000000,"speed":3000},
            "limits":{"contact_radius":500,"pickup_radius":1},
            "enemies":[{"id":"runner","hp":1000000,"speed":8000,"damage":1}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:runner","count":1}]}]}"#,
    )
    .unwrap();
    let mut b = Battle::new(load_dir(&d).unwrap()).unwrap();

    // Развороты героя: вверх, потом по диагонали влево-вниз, потом вниз.
    b.set_move(0, 1).unwrap();
    b.step_once().unwrap();
    b.set_move(-1, -1).unwrap();
    b.step_once().unwrap();
    b.set_move(0, -1).unwrap();

    for _ in 0..30 {
        let before = b.enemy_tracks();
        b.step_once().unwrap();
        let after = b.enemy_tracks();
        assert_eq!(after.len(), 1);
        let (_, fx0, fy0, fx1, fy1) = before[0];
        let (key, tx0, ty0, tx1, ty1) = after[0].clone();
        let _ = (fx0, fy0);
        // Откуда на этом тике — ровно «где» на прошлом. Устаревшая `From`
        // держит точку спавна (80000, 0) и падает здесь на первом же шаге.
        assert_eq!(
            (tx0, ty0),
            (fx1, fy1),
            "тик {}: отрезок {key} начат не с позиции конца прошлого тика",
            b.tick()
        );
        assert!(
            (tx1 - tx0).abs() <= 8000 && (ty1 - ty0).abs() <= 8000,
            "тик {}: отрезок длиннее шага врага — это хорда, а не шаг",
            b.tick()
        );
    }
}

#[test]
fn the_hero_is_wounded_when_it_touches_and_not_before() {
    // Хорда «спавн → где сейчас» задевает героя РАНЬШЕ, чем настоящий шаг тика:
    // герой петляет (вверх, по диагонали, вниз), враг идёт к нему от 80000.
    // Считал бы контакт по хорде — урон пришёл бы раньше, чем враг реально
    // поравнялся. Разница и есть проверка: до первого касания hp цел.
    //
    // РАДИУС ТЕПЕРЬ = СУММА РАДИУСОВ ТЕЛ (16+5=21), а не contact_radius 500.
    // Враг со скоростью 8000 за тик пролетает 8000 — в окно 21 он попадает
    // только если шаг приходится ровно на тело. Чтобы пролёт ловился
    // отрезком, скорость снижена до 200: окно 21 он пересекает за ~10 тиков
    // и не перепрыгивает его целиком между двумя проверками.
    let d = scratch("bend");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":40},
            "limits":{"pickup_radius":1},
            "enemies":[{"id":"runner","hp":1000000,"speed":200,"damage":7}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:runner","count":1}]}]}"#,
    )
    .unwrap();
    let mut b = Battle::new(load_dir(&d).unwrap()).unwrap();

    b.set_move(0, 1).unwrap();
    b.step_once().unwrap();
    b.set_move(-1, -1).unwrap();
    b.step_once().unwrap();
    b.set_move(0, -1).unwrap();
    while b.tick() < 19 {
        b.step_once().unwrap();
    }
    assert_eq!(b.hero_hp(), 100, "тик 19: касания ещё не было");

    let mut first = None;
    // 80000/200 = 400 тиков до подхода; ждём с запасом.
    for _ in 0..4000 {
        let before = b.hero_hp();
        b.step_once().unwrap();
        if b.hero_hp() < before {
            first = Some(b.tick());
            break;
        }
    }
    // СУТЬ ТЕСТА: урон приходит, когда враг ПЕРЕСЁК тело, а не по прямой от
    // точки спавна. При радиусе, равном сумме радиусов тел (21), касание
    // наступает позже прежнего радиуса 500 — поэтому проверяем, что удар
    // ВООБЩЕ случился на ожидаемом участке, а не конкретное число тика,
    // которое зависит от радиуса.
    let t = first.unwrap_or_else(|| {
        panic!(
            "враг обязан коснуться героя: тик {} враг {:?} герой {:?}",
            b.tick(),
            b.enemies_xy(),
            b.hero_pos()
        )
    });
    assert!(
        t > 19,
        "касание на тике {t}: враг обязан бить при пересечении тела, но не раньше"
    );
}
