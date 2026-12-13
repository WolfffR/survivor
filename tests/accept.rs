use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{load_dir, load_dirs, touching, Battle, Ev, Status};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("surv-{name}-{n}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, name: &str, body: &str) {
    fs::write(dir.join(name), body).unwrap();
}

fn battle(dir: &Path) -> Battle {
    Battle::new(load_dir(dir).unwrap()).unwrap()
}

#[test]
fn duplicate_key_names_file_and_key() {
    let dir = scratch("dup");
    let body = r#"{"mod":"core","enemies":[{"id":"slime","hp":10,"speed":1}]}"#;
    write(&dir, "a.json", body);
    write(&dir, "b.json", body);
    let err = load_dir(&dir).unwrap_err().to_string();
    assert!(err.contains("дубль ключа"), "{err}");
    assert!(err.contains("core:slime"), "{err}");
    assert!(err.contains("a.json"), "{err}");
    assert!(err.contains("b.json"), "{err}");
}

#[test]
fn broken_ref_names_file_and_key() {
    let dir = scratch("ref");
    write(
        &dir,
        "w.json",
        r#"{"mod":"core","enemies":[{"id":"slime","hp":10,"speed":1}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:nope","count":1}]}]}"#,
    );
    let err = load_dir(&dir).unwrap_err().to_string();
    assert!(err.contains("битая ссылка core:nope"), "{err}");
    assert!(err.contains("w.json"), "{err}");
    assert!(err.contains("core:w1"), "{err}");
}

#[test]
fn json_damage_changes_the_hit_without_rebuild() {
    let low = scratch("dmg-low");
    let high = scratch("dmg-high");
    for (dir, amount) in [(&low, 10), (&high, 25)] {
        write(
            dir,
            "c.json",
            &format!(
                r#"{{"mod":"core",
                "spells":[{{"id":"bolt","trigger":{{"kind":"interval","every":1}},"effects":[{{"kind":"damage","amount":{amount}}}]}}],
                "enemies":[{{"id":"slime","hp":100,"speed":1000}}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
            ),
        );
    }
    let mut a = battle(&low);
    let mut b = battle(&high);
    a.run(1, None).unwrap();
    b.run(1, None).unwrap();
    let da = hit_damage(&a, "core:bolt");
    let db = hit_damage(&b, "core:bolt");
    assert_eq!(da, 10);
    assert_eq!(db, 25);
}

#[test]
fn added_enemy_spawns_from_json() {
    let dir = scratch("enemy");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core",
            "enemies":[{"id":"brute","hp":77,"speed":1000}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:brute","count":1}]}]}"#,
    );
    let b = battle(&dir);
    assert!(b.events.iter().any(|e| matches!(e, Ev::Spawn { enemy, .. } if enemy == "core:brute")));
    let living = b.living();
    assert_eq!(living[0].0, "core:brute");
    assert_eq!(living[0].1, 77);
}

#[test]
fn added_spell_fires_without_a_content_match() {
    let dir = scratch("spell");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core",
            "spells":[
              {"id":"bolt","trigger":{"kind":"interval","every":1},"effects":[{"kind":"damage","amount":10}]},
              {"id":"spark","trigger":{"kind":"hit"},"effects":[{"kind":"damage","amount":3}]}
            ],
            "enemies":[{"id":"slime","hp":100,"speed":1000}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    let mut b = battle(&dir);
    b.run(1, None).unwrap();
    assert!(b.events.iter().any(|e| matches!(e, Ev::Hit { spell, damage, .. } if spell == "core:spark" && *damage == 3)));
}

#[test]
fn slow_moves_from_hit_to_pickup_by_json_only() {
    let hit = scratch("slow-hit");
    let pick = scratch("slow-pick");
    for (dir, trigger) in [(&hit, "hit"), (&pick, "pickup")] {
        write(
            dir,
            "c.json",
            &format!(
                r#"{{"mod":"core",
                "spells":[
                  {{"id":"bolt","trigger":{{"kind":"interval","every":1}},"effects":[{{"kind":"damage","amount":30}}]}},
                  {{"id":"chill","trigger":{{"kind":"{trigger}"}},"effects":[{{"kind":"slow","factor":0.5,"ticks":60}}]}}
                ],
                "enemies":[{{"id":"slime","hp":30,"speed":1000}}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":2}}]}}]}}"#
            ),
        );
    }
    let mut on_hit = battle(&hit);
    let mut on_pick = battle(&pick);
    on_hit.run(1, None).unwrap();
    on_pick.run(1, None).unwrap();

    let hit_slow = event_pos(&on_hit, |e| matches!(e, Ev::Slow { .. }));
    let hit_pick = event_pos(&on_hit, |e| matches!(e, Ev::Pickup { .. }));
    assert!(hit_slow < hit_pick, "замедление на попадании должно случиться до подбора");
    assert!(on_hit.living().iter().all(|(_, _, _, mul, _)| *mul == 1000));

    let pick_slow = event_pos(&on_pick, |e| matches!(e, Ev::Slow { .. }));
    let pick_pick = event_pos(&on_pick, |e| matches!(e, Ev::Pickup { .. }));
    assert!(pick_slow > pick_pick, "замедление на подборе должно случиться после подбора");
    assert!(on_pick.living().iter().any(|(_, _, _, mul, until)| *mul == 500 && *until > on_pick.tick()));
}

#[test]
fn slice_upgrade_then_next_wave() {
    let mut b = battle(Path::new("content"));
    let status = b.run(500, Some("core:sharp")).unwrap();
    assert_eq!(status, Status::Done);
    assert!(b.events.iter().any(|e| matches!(e, Ev::Chosen { key, bonus } if key == "core:sharp" && *bonus == 5)));
    let chosen_at = event_pos(&b, |e| matches!(e, Ev::Chosen { .. }));
    let later = b.events[chosen_at + 1..]
        .iter()
        .any(|e| matches!(e, Ev::Hit { damage, .. } if *damage == 15));
    assert!(later, "после улучшения урон должен стать 15");
    assert!(b.events.iter().any(|e| matches!(e, Ev::Spawn { wave, .. } if wave == "core:w2")));
}

fn hit_damage(b: &Battle, spell: &str) -> i32 {
    b.events.iter().find_map(|e| match e {
        Ev::Hit { spell: s, damage, .. } if s == spell => Some(*damage),
        _ => None,
    }).unwrap()
}

fn event_pos(b: &Battle, pred: impl Fn(&Ev) -> bool) -> usize {
    b.events.iter().position(pred).unwrap()
}

#[test]
fn two_mods_one_battle_and_cross_ref() {
    let base = Path::new("content/base");
    let addon = Path::new("content/addon");
    let mut alone = Battle::new(load_dir(base).unwrap()).unwrap();
    assert_eq!(alone.run(400, Some("base:sharp")).unwrap(), Status::Done);
    assert!(!alone.events.iter().any(|e| matches!(e, Ev::Spawn { enemy, .. } if enemy == "addon:slime")));

    let mut both = Battle::new(load_dirs(&[base, addon]).unwrap()).unwrap();
    assert_eq!(both.run(400, Some("base:sharp")).unwrap(), Status::Done);
    assert!(both.events.iter().any(|e| matches!(e, Ev::Spawn { enemy, .. } if enemy == "addon:slime")));
    assert!(both.events.iter().any(|e| matches!(e, Ev::Slow { spell, target } if spell == "base:slow" && target == "addon:slime")));
}

#[test]
fn key_collision_across_dirs_names_both_files() {
    let root = scratch("collide");
    let base = root.join("base");
    let addon = root.join("addon");
    fs::create_dir_all(&base).unwrap();
    fs::create_dir_all(&addon).unwrap();
    let body = r#"{"mod":"base","enemies":[{"id":"slime","hp":10,"speed":1}]}"#;
    write(&base, "a.json", body);
    write(&addon, "b.json", body);
    let err = load_dirs(&[base.as_path(), addon.as_path()]).unwrap_err().to_string();
    assert!(err.contains("дубль ключа"), "{err}");
    assert!(err.contains("base:slime"), "{err}");
    assert!(err.contains("base/a.json"), "{err}");
    assert!(err.contains("addon/b.json"), "{err}");
}

#[test]
fn cross_ref_works_in_either_directory_order() {
    let base = Path::new("content/base");
    let addon = Path::new("content/addon");
    for dirs in [[addon, base], [base, addon]] {
        let mut battle = Battle::new(load_dirs(&dirs).unwrap()).unwrap();
        battle.run(400, Some("base:sharp")).unwrap();
        assert!(battle.events.iter().any(|e| {
            matches!(e, Ev::Slow { spell, target } if spell == "base:slow" && target == "addon:slime")
        }));
    }
}

#[test]
fn missing_effect_ref_stops_before_battle() {
    let root = scratch("missing");
    let addon = root.join("addon");
    fs::create_dir_all(&addon).unwrap();
    write(
        &addon,
        "mod.json",
        r#"{"mod":"addon","enemies":[{"id":"slime","hp":40,"speed":1000,"on_hit":"base:missing"}],
            "waves":[{"id":"w1","spawns":[{"enemy":"addon:slime","count":1}]}]}"#,
    );
    let err = load_dirs(&[Path::new("content/base"), addon.as_path()])
        .unwrap_err()
        .to_string();
    assert!(err.contains("addon/mod.json"), "{err}");
    assert!(err.contains("addon:slime"), "{err}");
    assert!(err.contains("base:missing"), "{err}");
}

#[test]
fn duplicate_addon_slime_exits_before_battle_either_order() {
    let bin = std::env::var("CARGO_BIN_EXE_survivor").expect("нет бинарника теста");
    let root = scratch("dup-addon");
    let left = root.join("left");
    let right = root.join("right");
    fs::create_dir_all(&left).unwrap();
    fs::create_dir_all(&right).unwrap();
    let body = r#"{"mod":"addon","enemies":[{"id":"slime","hp":10,"speed":1}]}"#;
    write(&left, "a.json", body);
    write(&right, "b.json", body);
    for (first, second) in [(&left, &right), (&right, &left)] {
        let out = Command::new(&bin)
            .args([
                "--content",
                first.to_str().unwrap(),
                "--content",
                second.to_str().unwrap(),
                "--ticks",
                "20",
            ])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty(), "{:?}", String::from_utf8_lossy(&out.stdout));
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("addon:slime"), "{err}");
        assert!(err.contains("left/a.json"), "{err}");
        assert!(err.contains("right/b.json"), "{err}");
    }
}

#[test]
fn two_different_keys_load_in_either_order() {
    let bin = std::env::var("CARGO_BIN_EXE_survivor").expect("нет бинарника теста");
    let root = scratch("two-keys");
    let left = root.join("left");
    let right = root.join("right");
    fs::create_dir_all(&left).unwrap();
    fs::create_dir_all(&right).unwrap();
    write(
        &left,
        "a.json",
        r#"{"mod":"addon","enemies":[{"id":"slime","hp":10,"speed":1}],
            "waves":[{"id":"w","spawns":[{"enemy":"addon:slime","count":1},{"enemy":"addon:bat","count":1}]}]}"#,
    );
    write(
        &right,
        "b.json",
        r#"{"mod":"addon","enemies":[{"id":"bat","hp":12,"speed":1}]}"#,
    );
    for (first, second) in [(&left, &right), (&right, &left)] {
        let out = Command::new(&bin)
            .args([
                "--content",
                first.to_str().unwrap(),
                "--content",
                second.to_str().unwrap(),
                "--ticks",
                "1",
            ])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        let log = String::from_utf8_lossy(&out.stdout);
        assert!(log.contains("addon:slime"), "{log}");
        assert!(log.contains("addon:bat"), "{log}");
    }
}

#[test]
fn slime_and_bat_files_load_in_either_order() {
    let bin = std::env::var("CARGO_BIN_EXE_survivor").expect("нет бинарника теста");
    let root = scratch("slime-bat");
    let slime = root.join("slime");
    let bat = root.join("bat");
    fs::create_dir_all(&slime).unwrap();
    fs::create_dir_all(&bat).unwrap();
    write(
        &slime,
        "slime.json",
        r#"{"mod":"addon","enemies":[{"id":"slime","hp":10,"speed":1}],
            "waves":[{"id":"from-slime","spawns":[{"enemy":"addon:slime","count":1},{"enemy":"addon:bat","count":1}]}]}"#,
    );
    write(
        &bat,
        "bat.json",
        r#"{"mod":"addon","enemies":[{"id":"bat","hp":12,"speed":1}],
            "waves":[{"id":"from-bat","spawns":[{"enemy":"addon:bat","count":1},{"enemy":"addon:slime","count":1}]}]}"#,
    );
    for (first, second) in [(&slime, &bat), (&bat, &slime)] {
        let out = Command::new(&bin)
            .args([
                "--content",
                first.to_str().unwrap(),
                "--content",
                second.to_str().unwrap(),
                "--ticks",
                "1",
            ])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        let log = String::from_utf8_lossy(&out.stdout);
        assert!(log.contains("addon:slime"), "{log}");
        assert!(log.contains("addon:bat"), "{log}");
    }
}

#[test]
fn one_loaded_enemy_moves_on_exactly_one_step() {
    let dir = scratch("one-step");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","enemies":[{"id":"slime","hp":30,"speed":1000}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":100},"effects":[{"kind":"damage","amount":1}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    let mut battle = battle(&dir);
    let before = battle.seen();
    assert_eq!(before, vec![("core:slime".into(), 30, 80_000)]);
    battle.step_once().unwrap();
    assert_eq!(battle.tick(), 1);
    assert_eq!(battle.seen(), vec![("core:slime".into(), 30, 79_000)]);
    assert!(battle.events.iter().all(|e| !matches!(e, Ev::Hit { .. } | Ev::Kill { .. })));
}

#[test]
fn preplaced_shot_hits_once_in_one_step() {
    let dir = scratch("pre-shot");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","enemies":[{"id":"slime","hp":30,"speed":1000}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":100},"effects":[{"kind":"damage","amount":1}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    let mut battle = battle(&dir);
    battle.place_shot(5).unwrap();
    battle.step_once().unwrap();
    assert_eq!(battle.tick(), 1);
    let hits: Vec<_> = battle
        .events
        .iter()
        .filter(|e| matches!(e, Ev::Hit { .. }))
        .collect();
    assert_eq!(hits.len(), 1);
    assert!(matches!(hits[0], Ev::Hit { damage, hp_after, target, .. } if *damage == 5 && *hp_after == 25 && target == "core:slime"));
    assert_eq!(battle.seen()[0].1, 25);
}

#[test]
fn spent_shot_does_not_hit_again_on_the_next_step() {
    let dir = scratch("spent-shot");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","enemies":[{"id":"slime","hp":30,"speed":1000}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":100},"effects":[{"kind":"damage","amount":1}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    let mut battle = battle(&dir);
    battle.place_shot(5).unwrap();
    battle.step_once().unwrap();
    assert_eq!(battle.seen()[0].1, 25);
    battle.step_once().unwrap();
    assert_eq!(battle.tick(), 2);
    let hits = battle.events.iter().filter(|e| matches!(e, Ev::Hit { .. })).count();
    assert_eq!(hits, 1);
    assert_eq!(battle.seen()[0].1, 25);
}

#[test]
fn lethal_shot_leaves_no_living_target() {
    let dir = scratch("lethal");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","enemies":[{"id":"slime","hp":25,"speed":1000}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":100},"effects":[{"kind":"damage","amount":1}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    let mut battle = battle(&dir);
    assert_eq!(battle.living().len(), 1);
    battle.place_shot(25).unwrap();
    battle.step_once().unwrap();
    assert!(battle.living().is_empty());
    assert!(battle.seen().is_empty());
    assert_eq!(battle.events.iter().filter(|e| matches!(e, Ev::Kill { .. })).count(), 1);
    assert_eq!(battle.events.iter().filter(|e| matches!(e, Ev::Pickup { .. })).count(), 1);

    battle.step_once().unwrap();
    assert_eq!(battle.tick(), 2);
    assert_eq!(battle.events.iter().filter(|e| matches!(e, Ev::Kill { .. })).count(), 1);
    assert_eq!(battle.events.iter().filter(|e| matches!(e, Ev::Pickup { .. })).count(), 1);
}

#[test]
fn two_shots_on_one_target_yield_single_kill_and_orb() {
    let dir = scratch("two-shots");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","enemies":[{"id":"slime","hp":25,"speed":1000}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":100},"effects":[{"kind":"damage","amount":1}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    let mut battle = battle(&dir);
    battle.place_shot(15).unwrap();
    battle.place_shot(15).unwrap();
    battle.step_once().unwrap();
    assert!(battle.living().is_empty());
    assert!(battle.seen().is_empty());
    assert_eq!(battle.events.iter().filter(|e| matches!(e, Ev::Kill { .. })).count(), 1);
    assert_eq!(battle.events.iter().filter(|e| matches!(e, Ev::Pickup { .. })).count(), 1);

    battle.step_once().unwrap();
    assert_eq!(battle.tick(), 2);
    assert_eq!(battle.events.iter().filter(|e| matches!(e, Ev::Kill { .. })).count(), 1);
    assert_eq!(battle.events.iter().filter(|e| matches!(e, Ev::Pickup { .. })).count(), 1);
}

#[test]
fn two_targets_two_shots_each_die_independently() {
    let dir = scratch("two-targets");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core",
            "enemies":[{"id":"slime","hp":25,"speed":1000},{"id":"bat","hp":25,"speed":1000}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":100},"effects":[{"kind":"damage","amount":1}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1},{"enemy":"core:bat","count":1}]}]}"#,
    );
    let mut battle = battle(&dir);
    assert_eq!(battle.living().len(), 2);
    battle.place_shot_to(0, 15).unwrap();
    battle.place_shot_to(1, 15).unwrap();
    battle.place_shot_to(0, 15).unwrap();
    battle.place_shot_to(1, 15).unwrap();
    battle.step_once().unwrap();
    assert!(battle.living().is_empty());
    let kills = battle.events.iter().filter(|e| matches!(e, Ev::Kill { .. })).count();
    assert_eq!(kills, 2);
    let collected: i32 = battle
        .events
        .iter()
        .filter_map(|e| match e {
            Ev::Pickup { xp } => Some(*xp),
            _ => None,
        })
        .sum();
    assert_eq!(collected, 2);

    battle.step_once().unwrap();
    assert_eq!(battle.tick(), 2);
    assert_eq!(battle.events.iter().filter(|e| matches!(e, Ev::Kill { .. })).count(), 2);
    let collected: i32 = battle
        .events
        .iter()
        .filter_map(|e| match e {
            Ev::Pickup { xp } => Some(*xp),
            _ => None,
        })
        .sum();
    assert_eq!(collected, 2);
    assert_eq!(battle.orb_count(), 0);
}

#[test]
fn two_orbs_exist_before_collection() {
    let dir = scratch("orbs-before");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","enemies":[{"id":"slime","hp":25,"speed":1000}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":100},"effects":[{"kind":"damage","amount":1}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":23}]}]}"#,
    );
    let mut battle = battle(&dir);
    assert_eq!(battle.living().len(), 23);
    // цели 21 и 22 стоят на y = 105000 и 110000 — за радиусом подбора 100000
    for idx in [21, 22] {
        battle.place_shot_to(idx, 15).unwrap();
        battle.place_shot_to(idx, 15).unwrap();
    }
    battle.step_once().unwrap();
    assert_eq!(battle.events.iter().filter(|e| matches!(e, Ev::Kill { .. })).count(), 2);
    assert_eq!(battle.orb_count(), 2);
    let collected: i32 = battle
        .events
        .iter()
        .filter_map(|e| match e {
            Ev::Pickup { xp } => Some(*xp),
            _ => None,
        })
        .sum();
    assert_eq!(collected, 0);
}

#[test]
fn upgrade_raises_next_wave_damage_by_declared_amount() {
    let base = Path::new("content/base");

    let mut without = Battle::new(load_dir(base).unwrap()).unwrap();
    without.run(30, None).unwrap();
    let without_hits = bolt_damage(&without);
    assert_eq!(without_hits, vec![30]);

    let mut with = Battle::new(load_dir(base).unwrap()).unwrap();
    with.run(60, Some("base:sharp")).unwrap();
    let with_hits = bolt_damage(&with);
    assert_eq!(with_hits, vec![30, 35]);
    assert_eq!(with_hits[1] - without_hits[0], 5);
}

fn bolt_damage(b: &Battle) -> Vec<i32> {
    b.events
        .iter()
        .filter_map(|e| match e {
            Ev::Hit { spell, damage, .. } if spell == "base:bolt" => Some(*damage),
            _ => None,
        })
        .collect()
}

#[test]
fn contact_damage_is_exact_per_tick_and_enemy_damage_dealt_is_unchanged() {
    let dir = scratch("contact");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","hero":{"hp":100},
            "enemies":[{"id":"slime","hp":100000,"speed":80000,"damage":7}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1},"effects":[{"kind":"damage","amount":10}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    let mut battle = battle(&dir);
    assert_eq!(battle.hero_hp(), 100);
    battle.run(5, None).unwrap();
    assert_eq!(battle.tick(), 5);
    assert_eq!(battle.hero_hp(), 65);
    let touches: Vec<i32> = battle
        .events
        .iter()
        .filter_map(|e| match e {
            Ev::Touch { damage, .. } => Some(*damage),
            _ => None,
        })
        .collect();
    assert_eq!(touches, vec![7, 7, 7, 7, 7]);
    let dealt: Vec<i32> = battle
        .events
        .iter()
        .filter_map(|e| match e {
            Ev::Hit { spell, damage, .. } if spell == "core:bolt" => Some(*damage),
            _ => None,
        })
        .collect();
    assert_eq!(dealt, vec![10, 10, 10, 10, 10]);
}

#[test]
fn hero_dies_exactly_when_hp_reaches_zero() {
    let dir = scratch("hero-down");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","hero":{"hp":20},
            "enemies":[{"id":"slime","hp":100000,"speed":80000,"damage":7}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1000},"effects":[{"kind":"damage","amount":10}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    let mut battle = battle(&dir);
    assert_eq!(battle.run(10, None).unwrap(), Status::Done);
    assert_eq!(battle.tick(), 3);
    assert_eq!(battle.hero_hp(), -1);
    assert!(battle.events.iter().any(|e| matches!(e, Ev::HeroDown)));
    let touches = battle.events.iter().filter(|e| matches!(e, Ev::Touch { .. })).count();
    assert_eq!(touches, 3);
}

#[test]
fn contact_happens_when_bodies_overlap_not_at_a_thousand_units() {
    // СТАРЫЙ контракт: касание на расстоянии 1000 мировых единиц при радиусах
    // тел 16+14=30. Это давало 42% попаданий, когда враг ВИЗУАЛЬНО ДАЛЕКО —
    // владелец жаловался «герой получает урон просто так».
    //
    // НОВЫЙ: касание = перекрытие тел. Граница 30 включительно, 31 — уже нет.
    // Враг стоит в нуле (debug_spawn_x), ГЕРОЙ идёт вправо и останавливается
    // на нужной дистанции. Скорость героя = дистанции, которую надо пройти.
    let inside = scratch("contact-touch-21");
    let outside = scratch("contact-touch-22");
    for (dir, speed) in [(&inside, 21), (&outside, 22)] {
        write(
            dir,
            "c.json",
            &format!(
                r#"--{{"mod":"core","hero":{{"hp":100,"speed":{speed}}},
                "look":{{"debug_spawn_x":0}},
                "limits":{{"spawn_inner":0,"spawn_outer":0}},
                "enemies":[{{"id":"slime","hp":100000,"speed":0,"damage":7}}],
                "spells":[{{"id":"bolt","trigger":{{"kind":"interval","every":1000}},"effects":[{{"kind":"damage","amount":10}}]}}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
            )
            .replace("--", ""),
        );
    }

    let mut near = battle(&inside);
    near.set_move(1, 0).unwrap();
    near.run(1, None).unwrap();
    assert_eq!(near.hero_pos().0, 21);
    // Радиусы по умолчанию: герой 16 + враг 5 = 21. На 21 перекрытие есть.
    assert_eq!(near.hero_hp(), 93);
    let near_touches: Vec<i32> = near
        .events
        .iter()
        .filter_map(|e| match e {
            Ev::Touch { damage, .. } => Some(*damage),
            _ => None,
        })
        .collect();
    assert_eq!(near_touches, vec![7]);

    let mut far = battle(&outside);
    far.set_move(1, 0).unwrap();
    far.run(1, None).unwrap();
    assert_eq!(far.hero_pos().0, 22);
    // 22 больше суммы радиусов 21 — касания нет, урона нет.
    assert_eq!(far.hero_hp(), 100);
    assert!(!far.events.iter().any(|e| matches!(e, Ev::Touch { .. })));
}

#[test]
fn axial_command_moves_exactly_speed_times_ticks() {
    let slow = scratch("hero-axial-1000");
    let fast = scratch("hero-axial-2000");
    for (dir, speed) in [(&slow, 1000), (&fast, 2000)] {
        write(
            dir,
            "c.json",
            &format!(
                r#"{{"mod":"core","hero":{{"hp":100,"speed":{speed}}},
                "enemies":[{{"id":"slime","hp":100000,"speed":1}}],
                "spells":[{{"id":"bolt","trigger":{{"kind":"interval","every":1000}},"effects":[{{"kind":"damage","amount":10}}]}}],
                "waves":[{{"id":"w1","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
            ),
        );
    }

    let mut a = battle(&slow);
    assert_eq!(a.hero_speed(), 1000);
    assert_eq!(a.hero_pos(), (0, 0));
    a.set_move(1, 0).unwrap();
    a.run(5, None).unwrap();
    assert_eq!(a.tick(), 5);
    assert_eq!(a.hero_pos(), (5000, 0));

    // то же самое, но скорость в JSON вдвое больше — смещение вдвое больше
    let mut b = battle(&fast);
    assert_eq!(b.hero_speed(), 2000);
    b.set_move(1, 0).unwrap();
    b.run(5, None).unwrap();
    assert_eq!(b.hero_pos(), (10000, 0));
}

#[test]
fn diagonal_step_has_the_same_length_as_the_axial_step() {
    let dir = scratch("hero-diag");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","hero":{"hp":100,"speed":1000},
            "enemies":[{"id":"slime","hp":100000,"speed":1}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1000},"effects":[{"kind":"damage","amount":10}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    let mut axial = battle(&dir);
    axial.set_move(1, 0).unwrap();
    axial.run(1, None).unwrap();
    let (ax, _) = axial.hero_pos();
    let axial_len2 = ax * ax;

    let mut diag = battle(&dir);
    diag.set_move(1, 1).unwrap();
    diag.run(1, None).unwrap();
    let (dx, dy) = diag.hero_pos();
    assert_eq!(dx, dy);
    let diag_len2 = dx * dx + dy * dy;

    // 1/√2 целым не выражается, поэтому допуск 0.1% от длины оси
    let diff = (axial_len2 - diag_len2).abs();
    assert!(
        diff <= axial_len2 / 1000,
        "ось {axial_len2}, диагональ {diag_len2}, разница {diff}"
    );
}

#[test]
fn contact_is_checked_after_movement_and_only_while_touching() {
    // Касание = ПЕРЕКРЫТИЕ ТЕЛ, а не радиус 1000. Герой (speed 1000) идёт
    // вправо к стоящему врагу на x=80000 (debug_spawn_x — данные, не зашито):
    //   тик 79: герой на 79000, тела не перекрываются (дистанция 1000) — тихо
    //   тик 80: герой на 80000, тела совпали (дистанция 0) — урон 7
    //   тик 81: герой на 81000, разошлись — тихо
    let dir = scratch("hero-contact");
    write(
        &dir,
        "c.json",
        &r#"{"mod":"core","hero":{"hp":100,"speed":1000},
            "look":{"debug_spawn_x":80000},
            "enemies":[{"id":"slime","hp":100000,"speed":0,"damage":7}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1000},"effects":[{"kind":"damage","amount":10}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    let mut battle = battle(&dir);
    battle.set_move(1, 0).unwrap();

    battle.run(79, None).unwrap();
    assert_eq!(battle.hero_hp(), 100, "до перекрытия тел урона нет");

    battle.run(80, None).unwrap();
    assert_eq!(battle.hero_hp(), 93, "перекрытие тел нанесло ровно 7");

    battle.run(81, None).unwrap();
    assert_eq!(battle.hero_hp(), 93, "после расхождения урона нет");

    let touches = battle.events.iter().filter(|e| matches!(e, Ev::Touch { .. })).count();
    assert_eq!(touches, 1, "ровно одно касание, а не серия");
}

#[test]
fn enemy_retargets_the_hero_after_the_hero_moves() {
    let dir = scratch("enemy-retarget");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","hero":{"hp":100,"speed":100000},
            "enemies":[{"id":"slime","hp":100000,"speed":1000,"damage":7}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1000},"effects":[{"kind":"damage","amount":10}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    let mut battle = battle(&dir);
    assert_eq!(battle.seen()[0].2, 80_000);

    // герой ушёл вправо за врага: враг шагает вправо ровно на свою скорость
    battle.set_move(1, 0).unwrap();
    battle.run(1, None).unwrap();
    assert_eq!(battle.hero_pos(), (100_000, 0));
    assert_eq!(battle.seen()[0].2, 81_000);

    // на следующем тике герой прошёл влево за врага: враг уже в этом тике шагает влево
    battle.set_move(-1, 0).unwrap();
    battle.run(2, None).unwrap();
    assert_eq!(battle.hero_pos(), (0, 0));
    assert_eq!(battle.seen()[0].2, 80_000);

    assert!(!battle.events.iter().any(|e| matches!(e, Ev::Touch { .. })));
}

#[test]
fn enemy_diagonal_pursuit_is_not_faster_than_axial() {
    let dir = scratch("enemy-diag");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","hero":{"hp":100,"speed":80000},
            "enemies":[{"id":"slime","hp":100000,"speed":1000,"damage":7}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":100000},"effects":[{"kind":"damage","amount":10}]}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    let mut battle = battle(&dir);
    assert_eq!(battle.enemies_xy(), vec![("core:slime".to_string(), 80_000, 0)]);

    // герой уходит вверх: цель строго справа (x) и сверху (y) от врага, вне радиуса касания
    battle.set_move(0, 1).unwrap();
    battle.run(1, None).unwrap();
    assert_eq!(battle.hero_pos(), (0, 80_000));

    // враг идёт по диагонали: 707 по каждой оси при осевом шаге 1000, не больше
    assert_eq!(battle.enemies_xy(), vec![("core:slime".to_string(), 80_000 - 707, 707)]);
    assert!(!battle.events.iter().any(|e| matches!(e, Ev::Touch { .. })));

    // второй тик: цель всё ещё справа и сверху — снова по 707 на ось, длина не растёт
    battle.run(2, None).unwrap();
    assert_eq!(battle.hero_pos(), (0, 160_000));
    assert_eq!(
        battle.enemies_xy(),
        vec![("core:slime".to_string(), 80_000 - 2 * 707, 2 * 707)]
    );
}

#[test]
fn touch_gap_of_one_unit_is_not_touching() {
    assert!(!touching(0, 0, 1_001, 0), "зазор 1001 по x — не касание");
    assert!(!touching(0, 0, 0, 1_001), "зазор 1001 по y — не касание");
    assert!(!touching(0, 0, 1_001, 1_001), "зазор по обеим осям — не касание");
}

#[test]
fn touch_exact_boundary_is_touching() {
    assert!(touching(0, 0, 1_000, 0), "ровно 1000 по x — касание");
    assert!(touching(0, 0, 0, 1_000), "ровно 1000 по y — касание");
    assert!(touching(0, 0, 1_000, 1_000), "ровно 1000 по обеим осям — касание");
    assert!(touching(0, 0, -1_000, -1_000), "то же со знаком минус");
}

#[test]
fn touch_overlap_is_touching() {
    assert!(touching(0, 0, 0, 0), "одна точка — касание");
    assert!(touching(0, 0, 500, 500), "внутри радиуса — касание");
    assert!(touching(5_000, 7_000, 5_999, 7_001), "почти вплотную — касание");
}

#[test]
fn timed_waves_spawn_exactly_once_at_their_tick() {
    let dir = scratch("timed-waves");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "enemies":[{"id":"slime","hp":1000,"speed":0},{"id":"bat","hp":1000,"speed":0}],
            "waves":[
              {"id":"late","at":5,"spawns":[{"enemy":"core:slime","count":2}]},
              {"id":"later","at":9,"spawns":[{"enemy":"core:bat","count":3}]}
            ]}"#,
    );
    let mut battle = battle(&dir);

    // до срока врагов нет
    battle.run(4, None).unwrap();
    assert_eq!(battle.tick(), 4);
    assert_eq!(battle.living().len(), 0, "до тика 5 живых быть не должно");

    // ровно на сроке появляется заданное число нужного типа
    battle.run(5, None).unwrap();
    let at5 = battle.living();
    assert_eq!(at5.len(), 2, "на тике 5 — два слизня");
    assert!(at5.iter().all(|(k, ..)| k == "core:slime"));

    // второй шаг ту же волну не дублирует
    battle.run(6, None).unwrap();
    assert_eq!(battle.living().len(), 2, "повторный шаг не дублирует волну");

    // вторая волна на своём тике добавляет своих
    battle.run(9, None).unwrap();
    let at9 = battle.living();
    assert_eq!(at9.len(), 5, "на тике 9 добавилось три летучие мыши");
    let bats = at9.iter().filter(|(k, ..)| k == "core:bat").count();
    assert_eq!(bats, 3);

    battle.run(12, None).unwrap();
    assert_eq!(battle.living().len(), 5, "после всех волн новых спавнов нет");
}

#[test]
fn timed_waves_do_not_wait_for_clearing() {
    let dir = scratch("timed-independent");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "enemies":[{"id":"slime","hp":100000,"speed":0}],
            "waves":[
              {"id":"w1","at":2,"spawns":[{"enemy":"core:slime","count":1}]},
              {"id":"w2","at":4,"spawns":[{"enemy":"core:slime","count":1}]}
            ]}"#,
    );
    let mut battle = battle(&dir);
    battle.run(4, None).unwrap();
    assert_eq!(
        battle.living().len(),
        2,
        "вторая волна пришла, хотя первая не зачищена"
    );
}

#[test]
fn victory_only_after_last_timed_wave_is_cleared() {
    let dir = scratch("timed-victory");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "enemies":[{"id":"slime","hp":10,"speed":0}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1},"effects":[{"kind":"damage","amount":10}]}],
            "waves":[
              {"id":"first","at":1,"spawns":[{"enemy":"core:slime","count":1}]},
              {"id":"last","at":20,"spawns":[{"enemy":"core:slime","count":1}]}
            ]}"#,
    );
    let mut battle = battle(&dir);

    // первая волна пришла и зачищена, поле пусто — но победы нет, вторая ещё не наступила
    battle.run(5, None).unwrap();
    assert_eq!(battle.living().len(), 0, "первая волна зачищена");
    assert_eq!(battle.orb_count(), 0, "орбы тоже собраны");
    assert!(
        !battle.events.iter().any(|e| matches!(e, Ev::Done)),
        "победы быть не должно, последняя волна ещё не пришла"
    );

    // на тике последней волны враг появился — победы всё ещё нет
    battle.run(21, None).unwrap();
    assert_eq!(battle.living().len(), 0, "враг последней волны уже убит болтом");

    // бой должен закончиться победой: все волны заспавнены и поле чисто
    assert!(
        battle.events.iter().any(|e| matches!(e, Ev::Done)),
        "после зачистки последней волны должна быть победа"
    );
}

#[test]
fn no_victory_while_last_timed_wave_enemy_is_alive() {
    let dir = scratch("timed-no-victory");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "enemies":[{"id":"slime","hp":100000,"speed":0}],
            "waves":[
              {"id":"only","at":3,"spawns":[{"enemy":"core:slime","count":1}]}
            ]}"#,
    );
    let mut battle = battle(&dir);
    battle.run(50, None).unwrap();
    assert_eq!(battle.living().len(), 1, "враг жив");
    assert!(
        !battle.events.iter().any(|e| matches!(e, Ev::Done)),
        "пока жив враг последней волны, победы нет"
    );
}

#[test]
fn clearing_a_wave_opens_the_choice_and_the_pick_lands_on_the_next_wave() {
    let dir = scratch("choice-chain");
    // первая волна: один слабый враг (болт 10 убивает с одного удара),
    // вторая: толстый, чтобы удар не убил и hp можно было сверить точно.
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "enemies":[{"id":"weak","hp":10,"speed":0},{"id":"tough","hp":1000,"speed":0}],
            "spells":[{"id":"bolt","trigger":{"kind":"interval","every":1},"effects":[{"kind":"damage","amount":10}]}],
            "waves":[
              {"id":"w1","at":1,"spawns":[{"enemy":"core:weak","count":1}]},
              {"id":"w2","at":30,"spawns":[{"enemy":"core:tough","count":1}]}
            ],
            "upgrades":[
              {"id":"sharp","effects":[{"kind":"add_damage","amount":5}]}
            ]}"#,
    );
    let mut battle = battle(&dir);

    // зачищаем первую волну обычным ходом: болт убивает слабого на тике 2.
    // Как только поле очистилось, выбор открывается сам — поэтому прогон
    // доводим до открытия выбора и сразу его применяем.
    assert_eq!(battle.run(5, Some("core:sharp")).unwrap(), Status::Timeout);
    assert_eq!(battle.living().len(), 0, "первая волна зачищена");
    assert_eq!(battle.orb_count(), 0, "опыт подобран");

    // выбор открылся сам, без ручного pending
    let choice = battle
        .events
        .iter()
        .find_map(|e| match e {
            Ev::Choice { options } => Some(options.clone()),
            _ => None,
        })
        .expect("после зачистки волны должен открыться выбор");
    assert!(choice.contains(&"core:sharp".to_string()), "в выборе есть sharp: {choice:?}");

    // выбираем через обычный выбор (он уже открыт после зачистки)
    assert_eq!(battle.run(29, Some("core:sharp")).unwrap(), Status::Timeout);
    assert!(battle.events.iter().any(|e| matches!(e, Ev::Chosen { key, bonus } if key == "core:sharp" && *bonus == 5)));

    // вторая волна: первый удар героя по её врагу должен снять 10 + 5 = 15
    battle.run(30, None).unwrap();
    let hit = battle
        .events
        .iter()
        .filter(|e| matches!(e, Ev::Hit { spell, target, .. } if spell == "core:bolt" && target == "core:tough"))
        .next()
        .expect("первый удар по врагу второй волны");
    match hit {
        Ev::Hit { damage, hp_after, .. } => {
            assert_eq!(*damage, 15, "удар = базовый 10 + бонус 5");
            assert_eq!(*hp_after, 985, "у толстого 1000 hp минус 15");
        }
        _ => unreachable!(),
    }
    assert_eq!(battle.living().len(), 1, "враг второй волны жив");
}

#[test]
fn rendered_frame_follows_world_state() {
    use survivor::{Camera, Frame, BG, ENEMY_COLOR, HERO_COLOR};

    let dir = scratch("render-frame");
    write(
        &dir,
        "c.json",
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "enemies":[{"id":"slime","hp":100000,"speed":0}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    );
    let mut battle = battle(&dir);
    battle.run(1, None).unwrap();

    let (w, h) = (200u32, 120u32);
    let scale = 0.001;
    // камера на герое (0,0), враг на 80000 по x
    let cam = Camera::new(0, 0, scale);
    let frame = Frame::render(&battle, w, h, cam);

    let (hero_x, hero_y) = frame.project(0, 0, cam);
    let (enemy_x, enemy_y) = frame.project(80_000, 0, cam);
    assert_eq!((hero_x, hero_y), (100, 60), "герой в центре кадра");
    assert_eq!((enemy_x, enemy_y), (180, 60), "враг правее");

    // цвета в центрах фигур
    assert_eq!(frame.pixel(hero_x, hero_y), HERO_COLOR, "центр героя окрашен");
    assert_eq!(frame.pixel(enemy_x, enemy_y), ENEMY_COLOR, "центр врага окрашен");
    // свободная точка — фон
    assert_eq!(frame.pixel(10, 10), BG, "угол кадра пустой");

    // кадр сохранён и читается обратно как настоящий PNG
    let out = scratch("render-out");
    let p1 = out.join("frame1.png");
    frame.save_png(&p1).unwrap();
    let decoder = png::Decoder::new(std::fs::File::open(&p1).unwrap());
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (w, h));
    assert_eq!(info.color_type, png::ColorType::Rgb);

    // сдвигаем только врага: старая точка должна стать фоном, новая — цветом врага,
    // герой остаётся на месте. Мир не меняется, меняется только x врага.
    // Сдвиг 15000 в мире = 15 пикселей: круги радиусом 5 не перекрываются.
    let moved = Frame::render_shifted_enemy(&battle, w, h, cam, 95_000);
    let (old_sx, old_sy) = frame.project(80_000, 0, cam);
    let (new_sx, new_sy) = frame.project(95_000, 0, cam);
    assert_eq!(old_sx, 180);
    assert_eq!(new_sx, 195);
    assert!((new_sx - old_sx).abs() > 2 * 5, "круги не должны перекрываться");
    assert_eq!(moved.pixel(old_sx, old_sy), BG, "старая точка врага опустела");
    assert_eq!(moved.pixel(new_sx, new_sy), ENEMY_COLOR, "новая точка врага окрашена");
    assert_eq!(moved.pixel(hero_x, hero_y), HERO_COLOR, "герой не сдвинулся");
    let p2 = out.join("frame2.png");
    moved.save_png(&p2).unwrap();
    assert!(p2.metadata().unwrap().len() > 0, "второй кадр записан");
}
