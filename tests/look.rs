// Граница «вид» / «бой».
//
// Опус (оба аккаунта) дал критерий: цвет и радиус РИСУНКА меняются модом без
// пересборки, а радиус ПОПАДАНИЯ принадлежит симуляции. Проверяемое свойство:
// смена скина не должна менять ни одного состояния боя.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle, Camera, Frame};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-look-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

/// Арена с заданным блоком look (или без него).
fn arena(name: &str, look: &str) -> Battle {
    let d = scratch(name);
    fs::write(
        d.join("c.json"),
        format!(
            r#"{{"mod":"core","seed":1234,"hero":{{"hp":100,"speed":10}},
                {look}
                "enemies":[{{"id":"slime","hp":30,"speed":5}}],
                "spells":[{{"id":"bolt","trigger":{{"kind":"interval","every":2}},
                           "effects":[{{"kind":"damage","amount":7}}]}}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":2}}]}}]}}"#
        ),
    )
    .unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

/// Арена, где враги ДОХОДЯТ до героя: иначе касание не наступает
/// и разница в радиусе попадания не видна — тест был бы пустым.
fn tight_arena(name: &str, look: &str) -> Battle {
    let d = scratch(name);
    fs::write(
        d.join("c.json"),
        format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                "limits":{{"max_alive":64}},
                {look}
                "enemies":[{{"id":"slime","hp":100000,"speed":8000,"damage":7}}],
                "spells":[{{"id":"bolt","trigger":{{"kind":"interval","every":1000}},
                           "effects":[{{"kind":"damage","amount":1}}]}}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":2}}]}}]}}"#
        ),
    )
    .unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

#[test]
fn a_skin_change_does_not_change_the_battle() {
    // Враги бегут на героя с большой скоростью: касание точно наступает,
    // и любой перенос радиуса рисунка в попадание сразу испортит HP.
    let mut a = tight_arena("plain", "");
    let mut b = tight_arena(
        "wild",
        r#""look":{"bg":[0,0,0],"hero_color":[1,2,3],"enemy_color":[4,5,6],
                   "shot_color":[7,8,9],"hero_radius":40,"enemy_radius":60,"shot_radius":30},"#,
    );

    let mut ta = Vec::new();
    let mut tb = Vec::new();
    for _ in 0..200 {
        a.step_once().unwrap();
        b.step_once().unwrap();
        ta.push((a.tick(), a.hero_pos(), a.hero_hp(), a.living_count(), a.bonus()));
        tb.push((b.tick(), b.hero_pos(), b.hero_hp(), b.living_count(), b.bonus()));
    }
    // Сначала убеждаемся, что бой вообще состоялся: HP обязан упасть.
    assert!(
        ta.iter().any(|s| s.2 < 100),
        "герой обязан получить урон — иначе тест ничего не проверяет: {ta:?}"
    );
    assert_eq!(ta, tb, "скин не должен менять ни одно состояние боя");
}

#[test]
fn look_defaults_are_used_when_the_block_is_absent() {
    let b = arena("default", "");
    let look = b.look();
    assert_eq!(look.bg, [12, 12, 16], "фон по умолчанию");
    assert_eq!(look.enemy_radius, 5, "радиус врага по умолчанию");
}

#[test]
fn look_is_loaded_from_content() {
    let b = arena(
        "loaded",
        r#""look":{"enemy_color":[200,10,20],"enemy_radius":9},"#,
    );
    let look = b.look();
    assert_eq!(look.enemy_color, [200, 10, 20], "цвет из контента");
    assert_eq!(look.enemy_radius, 9, "радиус из контента");
    // не заданное остаётся по умолчанию
    assert_eq!(look.hero_color, [80, 200, 255], "остальное по умолчанию");
}

#[test]
fn a_bad_color_is_rejected_with_the_field_name() {
    let d = scratch("bad-color");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "look":{"enemy_color":[300,0,0]},
            "enemies":[{"id":"slime","hp":10,"speed":0}],
            "waves":[{"id":"w","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    )
    .unwrap();
    let e = survivor::load_dir(&d).expect_err("300 вне 0..255 обязан падать");
    assert!(format!("{e:?}").contains("color") || format!("{e:?}").contains("цвет"), "{e:?}");
}

#[test]
fn drawing_uses_the_look_from_content() {
    // Меняем цвет врага на ровный и проверяем, что в кадре именно он.
    // Героя убираем из кадра его же цветом фона, чтобы не мешал проверке.
    let b = arena(
        "draw",
        r#""look":{"bg":[0,0,0],"hero_color":[0,0,0],"enemy_color":[1,2,3],
                   "enemy_radius":3,"hero_radius":2,"grid_step":0},"#,
    );
    let w = 200u32;
    let h = 200u32;
    let (hx, hy) = b.hero_pos();
    let frame = Frame::render(&b, w, h, Camera::new(hx, hy, 0.0008));

    let mut seen_enemy = false;
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let px = frame.pixel(x, y);
            if px == [1, 2, 3] {
                seen_enemy = true;
            }
            assert!(
                px == [1, 2, 3] || px == [0, 0, 0],
                "в кадре только цвет врага и фон, а встретилось {px:?} в ({x},{y})"
            );
        }
    }
    assert!(seen_enemy, "враги обязаны быть видны цветом из контента");
}

#[test]
fn the_drawn_radius_and_the_hit_radius_are_independent() {
    // Рисунок огромный, попадание маленькое: враг рисуется в 40 пикселях,
    // но касание считается по contact_radius в мировых единицах. Это и есть
    // граница, которую требовал Опус: скин не двигает столкновения.
    let d = scratch("independent");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "limits":{"contact_radius":1000},
            "look":{"enemy_radius":40,"hero_radius":1},
            "enemies":[{"id":"slime","hp":10,"speed":0}],
            "waves":[{"id":"w","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    )
    .unwrap();
    let b = Battle::new(load_dir(&d).unwrap()).unwrap();
    let look = b.look();
    assert_eq!(look.enemy_radius, 40, "рисунок крупный");
    // касание по-прежнему ровно 1000 мировых единиц через публичный предикат
    assert!(survivor::touching(0, 0, 1_000, 0), "ровно 1000 — касание");
    assert!(!survivor::touching(0, 0, 1_001, 0), "1001 — уже нет");
}
