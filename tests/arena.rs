// Арена в контенте: где спавнятся враги задаёт мод, а не код.
//
// Раньше кольцо 70_000..95_000 было в sim.rs, и мод не мог выбрать свою арену.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, Battle};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-arena-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn arena(name: &str, limits: &str, seed: u64) -> Battle {
    let d = scratch(name);
    fs::write(
        d.join("c.json"),
        format!(
            r#"{{"mod":"core","seed":{seed},"hero":{{"hp":100,"speed":0}},
                "limits":{limits},
                "enemies":[{{"id":"slime","hp":100,"speed":0}}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":8}}]}}]}}"#
        ),
    )
    .unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

/// Расстояние от героя до каждого врага (герой в нуле).
fn distances(b: &Battle) -> Vec<i64> {
    b.enemies_xy()
        .into_iter()
        .map(|(_, x, y)| (((x as i64) * (x as i64) + (y as i64) * (y as i64)) as f64).sqrt() as i64)
        .collect()
}

#[test]
fn spawn_radius_comes_from_content() {
    // Узкое кольцо 20_000..21_000: все враги обязаны оказаться внутри него.
    let b = arena(
        "narrow",
        r#"{"spawn_inner":20000,"spawn_outer":21000}"#,
        777,
    );
    let ds = distances(&b);
    assert_eq!(ds.len(), 8, "восемь врагов");
    for d in &ds {
        assert!(
            (19_500..=21_500).contains(d),
            "враг за пределами кольца 20000..21000: {d} (все: {ds:?})"
        );
    }
}

#[test]
fn a_wider_ring_puts_enemies_further_away() {
    let narrow = arena("n", r#"{"spawn_inner":20000,"spawn_outer":22000}"#, 42);
    let wide = arena("w", r#"{"spawn_inner":90000,"spawn_outer":92000}"#, 42);

    let max_narrow = distances(&narrow).into_iter().max().unwrap();
    let min_wide = distances(&wide).into_iter().min().unwrap();
    assert!(
        min_wide > max_narrow,
        "широкое кольцо обязано спавнить дальше: {min_wide} против {max_narrow}"
    );
}

#[test]
fn the_same_seed_keeps_the_same_arena() {
    let a = arena("s1", r#"{"spawn_inner":30000,"spawn_outer":60000}"#, 1234);
    let b = arena("s2", r#"{"spawn_inner":30000,"spawn_outer":60000}"#, 1234);
    let pa: Vec<_> = a.enemies_xy().into_iter().map(|(_, x, y)| (x, y)).collect();
    let pb: Vec<_> = b.enemies_xy().into_iter().map(|(_, x, y)| (x, y)).collect();
    assert_eq!(pa, pb, "один сид и одна арена — те же точки");
}

#[test]
fn an_inverted_ring_is_rejected() {
    let d = scratch("inverted");
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "limits":{"spawn_inner":90000,"spawn_outer":1000},
            "enemies":[{"id":"slime","hp":10,"speed":0}],
            "waves":[{"id":"w","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    )
    .unwrap();
    let e = survivor::load_dir(&d).expect_err("внешний радиус меньше внутреннего — ошибка");
    let text = format!("{e:?}");
    assert!(
        text.contains("spawn_outer"),
        "ошибка обязана называть поле: {text}"
    );
}

#[test]
fn a_zero_ring_collapses_to_a_point() {
    // inner == outer: все враги в одной точке кольца, ошибки нет.
    let b = arena("point", r#"{"spawn_inner":50000,"spawn_outer":50000}"#, 5);
    let ds = distances(&b);
    assert_eq!(ds.len(), 8);
    for d in &ds {
        assert!(
            (49_500..=50_500).contains(d),
            "при равных радиусах все на 50000: {d}"
        );
    }
}
