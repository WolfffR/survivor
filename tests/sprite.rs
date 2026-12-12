// Спрайт вместо круга: проверка границы, которую требовал Опус.
//
// Условие готовности слоя визуализации: если заменить круг спрайтом,
// КАРТИНКА меняется, а СОСТОЯНИЕ БОЯ с тем же сидом и вводом совпадает
// по тикам. Тогда спрайты можно вводить, не трогая sim и hecs.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::content::Sprite;
use survivor::{load_dir, Battle, Camera, Frame};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-sprite-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn arena(name: &str, sprite: Option<&[&str]>) -> Battle {
    let d = scratch(name);
    let look = match sprite {
        Some(rows) => {
            let list: Vec<String> = rows.iter().map(|r| format!("\"{r}\"")).collect();
            format!(
                r#""look":{{"bg":[0,0,0],"hero_color":[0,0,0],"enemy_color":[1,2,3],
                          "enemy_radius":3,"enemy_sprite":[{}]}},"#,
                list.join(",")
            )
        }
        None => r#""look":{"bg":[0,0,0],"hero_color":[0,0,0],"enemy_color":[1,2,3],"enemy_radius":3},"#.to_string(),
    };
    fs::write(
        d.join("c.json"),
        format!(
            r#"{{"mod":"core","hero":{{"hp":100000,"speed":0}},
                "limits":{{"max_alive":64}},
                "enemies":[{{"id":"slime","hp":100000,"speed":8000,"damage":7}}],
                {look}
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":2}}]}}]}}"#
        ),
    )
    .unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

/// Плюс-крест 7x7: заметно отличается от круга, легко проверить.
const PLUS: &[&str] = &[
    "...***...",
    "...***...",
    "...***...",
    "*********",
    "*********",
    "*********",
    "...***...",
    "...***...",
    "...***...",
];

#[test]
fn a_sprite_changes_the_picture() {
    let circle = arena("circle", None);
    let sprite = arena("sprite", Some(PLUS));

    let (w, h) = (240u32, 240u32);
    let (hx, hy) = circle.hero_pos();
    let cam = Camera::new(hx, hy, 0.0008);

    let a = Frame::render(&circle, w, h, cam);
    let b = Frame::render(&sprite, w, h, cam);

    assert_ne!(a.pixels, b.pixels, "спрайт обязан изменить картинку");

    fn painted(f: &Frame) -> usize {
        let mut n = 0;
        for y in 0..f.height as i32 {
            for x in 0..f.width as i32 {
                if f.pixel(x, y) == [1, 2, 3] {
                    n += 1;
                }
            }
        }
        n
    }
    assert!(painted(&a) > 0, "круг нарисован");
    assert!(painted(&b) > 0, "спрайт нарисован");
    assert_ne!(
        painted(&a),
        painted(&b),
        "площадь круга и креста не совпадают: {} против {}",
        painted(&a),
        painted(&b)
    );
}

#[test]
fn a_sprite_does_not_change_the_battle() {
    // Главное свойство границы: подмена картинки не двигает бой.
    let mut a = arena("battle-circle", None);
    let mut b = arena("battle-sprite", Some(PLUS));

    let mut ta = Vec::new();
    let mut tb = Vec::new();
    for _ in 0..200 {
        a.step_once().unwrap();
        b.step_once().unwrap();
        ta.push((a.tick(), a.hero_pos(), a.hero_hp(), a.living_count(), a.bonus()));
        tb.push((b.tick(), b.hero_pos(), b.hero_hp(), b.living_count(), b.bonus()));
    }
    // Без этого утверждения тест проходит всегда: если враги не дошли,
    // сравнивать нечего и любая мутация пройдёт незамеченной.
    assert!(
        ta.iter().any(|s| s.2 < 100000),
        "герой обязан получить урон — иначе тест ничего не проверяет"
    );
    assert_eq!(ta, tb, "спрайт не должен менять ни одно состояние боя");
}

#[test]
fn a_sprite_is_drawn_only_where_the_mask_covers() {
    // Проверяем форму: у креста центр закрашен, а углы — нет.
    let sprite = Sprite::from_rows(PLUS).unwrap();
    assert_eq!(sprite.size, 9);
    assert!(sprite.cover(4, 4), "центр закрашен");
    assert!(sprite.cover(0, 4), "середина левого края закрашена");
    assert!(!sprite.cover(0, 0), "левый верхний угол пустой");
    assert!(!sprite.cover(8, 0), "правый верхний угол пустой");
}

#[test]
fn a_broken_mask_is_rejected_with_a_reason() {
    // Не квадрат.
    let e = Sprite::from_rows(&["***", "***"]).expect_err("2 строки при ширине 3");
    assert!(e.contains("квадрат"), "{e}");

    // Разная длина строк.
    let e = Sprite::from_rows(&["***", "##", "***"]).expect_err("строка короче");
    assert!(e.contains("длиной"), "{e}");

    // Недопустимый символ.
    let e = Sprite::from_rows(&["*x*", "***", "***"]).expect_err("символ x");
    assert!(e.contains('x'), "{e}");
}

#[test]
fn a_content_sprite_with_bad_shape_fails_to_load() {
    let d = scratch("bad");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "look":{"enemy_sprite":["***","**"]},
            "enemies":[{"id":"slime","hp":10,"speed":0}],
            "waves":[{"id":"w","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    )
    .unwrap();
    let e = survivor::load_dir(&d).expect_err("неквадратный спрайт обязан падать");
    let text = format!("{e:?}");
    assert!(
        text.contains("enemy_sprite"),
        "ошибка обязана называть поле: {text}"
    );
}

#[test]
fn without_a_sprite_the_enemy_is_still_a_circle() {
    let b = arena("no-sprite", None);
    assert!(b.look().enemy_sprite.is_empty(), "спрайта нет");
    let (w, h) = (240u32, 240u32);
    let (hx, hy) = b.hero_pos();
    let f = Frame::render(&b, w, h, Camera::new(hx, hy, 0.0008));
    let mut painted = 0;
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            if f.pixel(x, y) == [1, 2, 3] {
                painted += 1;
            }
        }
    }
    assert!(painted > 0, "круг нарисован без спрайта");
}
