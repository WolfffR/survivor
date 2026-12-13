// Мозг врага — данные мода, а не ветка в движке.
//
// Что доказываем:
// 1) без поля `brain` враг ходит ровно как раньше (байт в байт по позициям);
// 2) `keep` держит объявленную дистанцию и НЕ бьёт героя, а `chase` в том же
//    сценарии доходит и бьёт — иначе обе стороны теста декоративны;
// 3) `keep` не перелетает границу: шаг обрезается бюджетом, а не прыгает
//    туда-обратно (без обрезки враг уходит внутрь и бьёт героя);
// 4) неизвестный вид и `keep` без `range` отвергаются с ИМЕНЕМ.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle};

fn scratch(name: &str) -> PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("surv-brain-{name}-{n}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Один враг на `x = 80000`, герой в нуле (сид 0 даёт фиксированную раскладку).
/// `enemy_body` — json врага БЕЗ `mod`-ключа: так тест показывает ровно то поле,
/// которое проверяет.
fn scene(name: &str, enemy_body: &str) -> PathBuf {
    let dir = scratch(name);
    let body = format!(
        r#"{{"mod":"core","seed":0,"hero":{{"hp":100,"speed":0}},
            "enemies":[{enemy_body}],
            "waves":[{{"id":"w","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
    );
    fs::write(dir.join("c.json"), body).unwrap();
    dir
}

fn battle(dir: &Path) -> Battle {
    Battle::new(load_dir(dir).unwrap()).unwrap()
}

fn enemy_at(b: &Battle) -> Option<(i32, i32)> {
    b.enemies_xy().into_iter().next().map(|(_, x, y)| (x, y))
}

#[test]
fn a_body_without_brain_walks_exactly_like_an_explicit_chase() {
    // Прежнее поведение — это контракт: тридцать сданных фикстур не имеют
    // поля `brain`, и любая правка ходьбы по умолчанию меняет их бой молча.
    let plain = scene("plain", r#"{"id":"slime","hp":10,"speed":700,"damage":5}"#);
    let chase = scene(
        "chase",
        r#"{"id":"slime","hp":10,"speed":700,"damage":5,"brain":{"kind":"chase"}}"#,
    );
    let mut a = battle(&plain);
    let mut b = battle(&chase);
    for tick in 1..=40 {
        a.step_once().unwrap();
        b.step_once().unwrap();
        let (ax, ay) = enemy_at(&a).expect("враг жив");
        let (bx, by) = enemy_at(&b).expect("враг жив");
        assert_eq!((ax, ay), (bx, by), "тик {tick}: ходьба по умолчанию разошлась");
    }
    assert!(enemy_at(&a).unwrap().0 < 80_000, "враг обязан был пойти к герою");
}

#[test]
fn keep_holds_its_range_and_chase_in_the_same_scene_reaches_the_hero() {
    // Обе половины обязательны. Первая версия такого теста была пустой:
    // враг не доходил до героя, HP не менялся, и «keep не бьёт» проходило
    // всегда. Поэтому здесь `chase` обязан ПРОБИТЬ hp, иначе сценарий
    // ничего не проверяет.
    let keeper_dir = scene(
        "keep",
        r#"{"id":"slime","hp":10,"speed":700,"damage":5,"brain":{"kind":"keep","range":2000}}"#,
    );
    // СКОРОСТЬ 16, А НЕ 700. Касание теперь = ПЕРЕКРЫТИЕ ТЕЛ (21 единица при
    // радиусах 16+5), а не радиус 1000. Враг со скоростью 700 за один тик
    // перепрыгивал зону касания целиком и ни разу не бил — тест падал не
    // из-за мозга, а из-за того, что тело пролетало сквозь героя.
    // Шаг 16 гарантированно попадает в окно 21 (80_000 = 5000 x 16 ровно).
    let chaser_dir = scene(
        "chase2",
        r#"{"id":"slime","hp":10,"speed":16,"damage":5,"brain":{"kind":"chase"}}"#,
    );
    let mut keeper = battle(&keeper_dir);
    let mut chaser = battle(&chaser_dir);
    // 5100 тиков при скорости 16 — это 81 600 единиц: доходит от 80 000
    // до перекрытия тел и бьёт.
    for _ in 1..=5100 {
        keeper.step_once().unwrap();
        chaser.step_once().unwrap();
    }
    assert!(
        chaser.hero_hp() < 100,
        "chase обязан дойти и ударить, иначе сравнение пустое: hp {} враг {:?}",
        chaser.hero_hp(),
        enemy_at(&chaser)
    );
    let (kx, _ky) = enemy_at(&keeper).unwrap();
    assert_eq!(keeper.hero_hp(), 100, "keep держит дистанцию и не касается героя");
    assert_eq!(kx.abs(), 2000, "keep стоит ровно на объявленной дистанции: {kx}");
}

#[test]
fn keep_does_not_overshoot_the_boundary_when_its_step_is_longer() {
    // Скорость больше остатка до границы. Наивная реализация шагает на всю
    // скорость, перелетает дистанцию, оказывается ВНУТРИ и на следующем тике
    // идёт обратно — дёргание с амплитудой `speed`, и на внутренней точке
    // враг ещё и бьёт героя. Здесь заявлено: шаг обрезан бюджетом.
    let dir = scene(
        "overshoot",
        r#"{"id":"slime","hp":10,"speed":7000,"damage":5,"brain":{"kind":"keep","range":2000}}"#,
    );
    let mut b = battle(&dir);
    // Скорость 7000 при дистанции 2000: последний шаг перед границей длиннее
    // остатка (3000 - 2000 = 1000 бюджета, шаг просит 7000). Без обрезки враг
    // оказался бы на 2000 - 7000 = -4000, то есть внутри и в касании.
    for tick in 1..=15 {
        b.step_once().unwrap();
        let (x, _y) = enemy_at(&b).expect("враг жив");
        assert!(
            x.abs() >= 2000,
            "тик {tick}: враг перелетел границу внутрь (x={x}), шаг не обрезан"
        );
        assert_eq!(b.hero_hp(), 100, "тик {tick}: враг внутри и бьёт героя");
    }
    assert_eq!(enemy_at(&b).unwrap().0.abs(), 2000, "и остаётся на границе");
}

#[test]
fn an_unknown_brain_is_refused_and_names_itself() {
    let dir = scene(
        "unknown",
        r#"{"id":"slime","hp":10,"speed":1,"brain":{"kind":"orbit"}}"#,
    );
    let err = load_dir(&dir).unwrap_err().to_string();
    assert!(err.contains("orbit"), "ошибка обязана назвать вид: {err}");
    assert!(err.contains("core:slime"), "и ключ врага: {err}");
}

#[test]
fn keep_without_range_is_refused_and_names_the_field() {
    // Дистанция без числа — не гибкость, а опечатка мода: `keep` с range 0
    // встал бы вплотную к герою и бил его, то есть вёл себя как chase.
    let dir = scene(
        "norange",
        r#"{"id":"slime","hp":10,"speed":1,"brain":{"kind":"keep"}}"#,
    );
    let err = load_dir(&dir).unwrap_err().to_string();
    assert!(err.contains("range"), "ошибка обязана назвать range: {err}");
}

#[test]
fn brain_kinds_are_declared_in_one_table() {
    // Новый вид ходьбы регистрируется одной строкой в `BRAIN_RULES`, а не
    // вторым списком рядом. Список допустимых имён выводится из таблицы.
    let kinds = survivor::content::brain_kinds();
    assert_eq!(kinds, vec!["chase", "keep"], "таблица видов: {kinds:?}");
}

#[test]
fn keep_backs_off_when_it_starts_inside_its_range() {
    // Обратная сторона дистанции. Без неё «держит range» выполняется и у врага,
    // который просто стоит: он ведь тоже не подходит. Проверка стоит дешево,
    // а мутация «внутри диапазона не отходить» без неё выживала.
    // Сид 0 ставит врага на x = 80000, а дистанция 90000 — то есть враг
    // рождается ВНУТРИ и обязан отойти наружу.
    let dir = scene(
        "backoff",
        r#"{"id":"slime","hp":10,"speed":700,"damage":5,"brain":{"kind":"keep","range":90000}}"#,
    );
    let mut b = battle(&dir);
    b.step_once().unwrap();
    let (first, _) = enemy_at(&b).unwrap();
    assert!(first > 80_000, "враг обязан отходить, а не стоять: x={first}");
    for _ in 1..=40 {
        b.step_once().unwrap();
    }
    assert_eq!(enemy_at(&b).unwrap().0, 90_000, "встал на дистанции снаружи");
    assert_eq!(b.hero_hp(), 100, "и, конечно, не коснулся героя");
}
