// Тесты детерминизма сида. Требование жанра из скилла `roguelike`:
// «тот же сид дважды даёт тот же бой», причём число атак на первой волне
// не должно сдвигать содержимое следующих.

use std::ffi::CString;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, sub_seed, Battle, Rng};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("surv-seed-{name}-{n}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn battle_with_seed(seed: u64) -> Battle {
    let dir = scratch(&format!("s{seed}"));
    fs::write(
        dir.join("c.json"),
        format!(
            r#"{{"mod":"core","seed":{seed},"hero":{{"hp":100,"speed":0}},
                "enemies":[{{"id":"slime","hp":1000,"speed":0}}],
                "waves":[{{"id":"w1","at":1,"spawns":[{{"enemy":"core:slime","count":3}}]}},
                         {{"id":"w2","at":10,"spawns":[{{"enemy":"core:slime","count":2}}]}}]}}"#
        ),
    )
    .unwrap();
    Battle::new(load_dir(&dir).unwrap()).unwrap()
}

/// Позиции врагов обеих волн — то, что должно зависеть только от сида.
fn all_positions(seed: u64, fight_ticks: u32) -> Vec<(String, i32, i32)> {
    let mut b = battle_with_seed(seed);
    b.run(fight_ticks, None).unwrap();
    b.enemies_xy()
}

#[test]
fn same_seed_gives_the_same_battle() {
    let a = all_positions(42, 12);
    let b = all_positions(42, 12);
    assert_eq!(a, b, "один сид — одинаковые позиции");
    assert!(!a.is_empty(), "враги вообще есть");
}

#[test]
fn different_seeds_give_different_battles() {
    let a = all_positions(42, 12);
    let c = all_positions(43, 12);
    assert_ne!(a, c, "разные сиды — разные позиции");
}

#[test]
fn combat_does_not_shift_later_waves() {
    // Один сид, но разное число попаданий: в первом бою герой стреляет каждые
    // 2 тика, во втором не стреляет вовсе. Позиции врагов должны совпасть.
    let with_shots = scratch("shift-with");
    fs::write(
        with_shots.join("c.json"),
        r#"{"mod":"core","seed":777,"hero":{"hp":100,"speed":0},
            "enemies":[{"id":"slime","hp":100000,"speed":0}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":2},
                       "effects":[{"kind":"damage","amount":10}]}],
            "waves":[{"id":"w1","at":1,"spawns":[{"enemy":"core:slime","count":2}]},
                     {"id":"w2","at":10,"spawns":[{"enemy":"core:slime","count":2}]}]}"#,
    )
    .unwrap();

    let no_shots = scratch("shift-without");
    fs::write(
        no_shots.join("c.json"),
        r#"{"mod":"core","seed":777,"hero":{"hp":100,"speed":0},
            "enemies":[{"id":"slime","hp":100000,"speed":0}],
            "waves":[{"id":"w1","at":1,"spawns":[{"enemy":"core:slime","count":2}]},
                     {"id":"w2","at":10,"spawns":[{"enemy":"core:slime","count":2}]}]}"#,
    )
    .unwrap();

    let mut hi = Battle::new(load_dir(&with_shots).unwrap()).unwrap();
    hi.run(11, None).unwrap();
    let hits_hi = hi.events.iter().filter(|e| matches!(e, survivor::Ev::Hit { .. })).count();

    let mut lo = Battle::new(load_dir(&no_shots).unwrap()).unwrap();
    lo.run(11, None).unwrap();
    let hits_lo = lo.events.iter().filter(|e| matches!(e, survivor::Ev::Hit { .. })).count();

    assert!(hits_hi > 0, "в первом бою были попадания: {hits_hi}");
    assert_eq!(hits_lo, 0, "во втором бою попаданий нет");
    assert_eq!(
        hi.enemies_xy(),
        lo.enemies_xy(),
        "попадания в бою не сдвигают позиции врагов следующих волн"
    );
}

#[test]
fn sub_seeds_are_stable_and_distinct() {
    let a = sub_seed(1, "spawn", 0);
    let b = sub_seed(1, "spawn", 0);
    assert_eq!(a, b, "подсев стабилен");

    assert_ne!(a, sub_seed(2, "spawn", 0), "разный сид — разный подсев");
    assert_ne!(a, sub_seed(1, "loot", 0), "разное назначение — разный подсев");
    assert_ne!(a, sub_seed(1, "spawn", 1), "разный номер — разный подсев");
}

#[test]
fn rng_is_reproducible() {
    let mut a = Rng::new(12345);
    let mut b = Rng::new(12345);
    let seq_a: Vec<u64> = (0..20).map(|_| a.next_u64()).collect();
    let seq_b: Vec<u64> = (0..20).map(|_| b.next_u64()).collect();
    assert_eq!(seq_a, seq_b);

    let mut c = Rng::new(12346);
    let seq_c: Vec<u64> = (0..20).map(|_| c.next_u64()).collect();
    assert_ne!(seq_a, seq_c);
}

#[test]
fn rng_range_stays_inside_bounds() {
    let mut r = Rng::new(7);
    for _ in 0..10_000 {
        let v = r.range(70_000, 95_000);
        assert!((70_000..95_000).contains(&v), "вне диапазона: {v}");
    }
}

#[test]
fn ffi_render_is_reproducible_for_a_seed() {
    // Дважды рендерим один и тот же сид — PNG должен совпасть побайтно.
    let dir = scratch("ffi-seed");
    fs::write(
        dir.join("c.json"),
        r#"{"mod":"core","seed":999,"hero":{"hp":100,"speed":1},
            "enemies":[{"id":"slime","hp":1000,"speed":0}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":2}]}]}"#,
    )
    .unwrap();

    let mut hashes = Vec::new();
    for i in 0..2 {
        let out = dir.join(format!("f{i}.png"));
        let code = survivor::ffi_render_frame(
            &CString::new(dir.to_str().unwrap()).unwrap(),
            &CString::new(out.to_str().unwrap()).unwrap(),
            1, 80, 60,
        );
        assert_eq!(code, 0, "рендер через C-ABI");
        let bytes = fs::read(&out).unwrap();
        let mut h: u64 = 0xCBF2_9CE4_8422_2325;
        for byte in &bytes {
            h ^= *byte as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
        hashes.push(h);
    }
    assert_eq!(hashes[0], hashes[1], "один сид — одинаковый кадр");
}

#[test]
fn no_seed_keeps_the_fixed_debug_layout() {
    // Сид 0 (не задан) сохраняет прежнюю раскладку шеренгой: на неё опираются
    // старые тесты боя, и она нужна для отладки.
    let dir = scratch("noseed");
    fs::write(
        dir.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "enemies":[{"id":"slime","hp":1000,"speed":0}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":2}]}]}"#,
    )
    .unwrap();
    let b = Battle::new(load_dir(Path::new(&dir)).unwrap()).unwrap();
    let pos = b.enemies_xy();
    assert_eq!(pos, vec![
        ("core:slime".to_string(), 80_000, 0),
        ("core:slime".to_string(), 80_000, 5_000),
    ]);
}
