use super::*;
use crate::{load_dir, Save};

fn content() -> Content {
    load_dir(std::path::Path::new("android/app/src/main/assets/content")).unwrap()
}
fn game() -> Battle {
    Battle::new(content()).unwrap()
}
fn body(b: &mut Battle, x: i32, y: i32, hp: i32) -> Entity {
    b.world.spawn((
        Tag {
            key: "base:slime".into(),
            radius: 19,
        },
        Pos { x, y },
        Hp { cur: hp },
    ))
}
fn pick(b: &mut Battle, k: &str) {
    b.offer(vec![k.into()]);
    b.choose_at(b.choice_serial(), k).unwrap();
}

#[test]
fn every_school_has_two_real_evolutions_and_restores_its_choice() {
    let c = content();
    assert_eq!(c.spells.len(), 9);
    for spell in &c.spells {
        let key = c
            .upgrades
            .values()
            .find(|up| up.effects[0].spell == spell.key)
            .unwrap()
            .key
            .clone();
        let mut b = game();
        while b.rank(&spell.key) < 7 {
            pick(&mut b, &key);
        }
        assert_eq!(b.choice_options(), ["perk:0", "perk:1"]);
        let serial = b.choice_serial();
        let save = Save::from_battle(&b).to_json();
        for i in 0..2 {
            let snap = Save::parse(&save, "test").unwrap().snapshot();
            let mut active = Battle::resume(content(), &snap).unwrap();
            assert!(active.choose_at(serial - 1, "perk:0").is_err());
            let k = format!("perk:{i}");
            active.choose_at(serial, &k).unwrap();
            assert!(!active.awaiting_choice());
            assert!(active.choose_at(serial, &k).is_err());
            let again = Save::from_battle(&active).snapshot();
            let mut restored = Battle::resume(content(), &again).unwrap();
            let live = restored
                .spells
                .iter()
                .find(|s| s.spell.key == spell.key)
                .unwrap();
            assert_eq!(live.spell.effects[0].kind, spell.perks[i].effects[0].kind);
            assert!(
                matches!(live.spell.trigger, Trigger::Interval{every} if every==spell.perks[i].every)
            );
            assert_eq!(restored.rank(&spell.key), 7);
            restored.upgrades.retain(|name, _| name == &key);
            restored.open_choice();
            assert!(!restored.awaiting_choice());
        }
    }
}

#[test]
fn five_percent_orbs_and_fractional_xp_independent_of_batches() {
    let mut b = game();
    assert_eq!(b.limits.orb_chance, 5);
    for _ in 0..10000 {
        body(&mut b, 800, 0, 0);
    }
    b.reap().unwrap();
    let expected = (0..10000)
        .filter(|i| sub_seed(b.seed, "orb", *i) % 100 < 5)
        .count();
    assert_eq!(b.orb_count(), expected);
    assert!((400..600).contains(&expected));
    for _ in 0..5 {
        b.world.spawn((Pos { x: 0, y: 0 }, Xp { value: 2 }));
        b.collect_orbs().unwrap();
    }
    assert_eq!(b.xp(), 3);
    assert_eq!(b.run_state.fraction, 0);
}

#[test]
fn runes_respect_the_actual_viewport_and_expire_on_game_time() {
    let mut b = game();
    b.set_viewport(600, 800);
    let inside = body(&mut b, 299, 399, 100);
    let outside = body(&mut b, 300, 0, 100);
    for y in [-400, 400] {
        b.world.spawn((Pos { x: 0, y }, Xp { value: 10 }));
    }
    b.rune(2).unwrap();
    assert_eq!((b.xp(), b.orb_count()), (3, 1));
    b.rune(0).unwrap();
    b.place_shot(12).unwrap();
    b.resolve_shots().unwrap();
    assert_eq!(b.world.get::<&Hp>(outside).unwrap().cur, 76);
    b.rune(3).unwrap();
    assert!(!b.is_alive(inside));
    assert!(b.is_alive(outside));
    b.rune(1).unwrap();
    b.set_paused(true);
    b.step_once().unwrap();
    assert!(b.hidden());
    b.tick = 600;
    assert!(!b.hidden());
    assert_eq!(b.damage(21), 42);
    b.tick = 900;
    assert_eq!(b.damage(21), 21);
}

#[test]
fn trial_only_counts_new_kills_releases_at_3500_and_repeats() {
    let mut b = game();
    b.tick = 10798;
    b.run_state.kills = 9000;
    b.step_once().unwrap();
    assert!(b.arena().is_none());
    b.step_once().unwrap();
    assert_eq!(b.arena(), Some((0, 0, 0)));
    b.set_move(1, -1).unwrap();
    for _ in 0..200 {
        b.move_hero();
    }
    assert_eq!(b.hero_pos(), (270, -270));
    for _ in 0..3499 {
        body(&mut b, 0, 0, 0);
    }
    b.reap().unwrap();
    b.finish_trial();
    assert_eq!(b.arena(), Some((0, 0, 3499)));
    let mut b = Battle::resume(content(), &Save::from_battle(&b).snapshot()).unwrap();
    body(&mut b, 0, 0, 0);
    b.reap().unwrap();
    b.finish_trial();
    assert!(b.arena().is_none());
    b.check_choice_from_xp();
    assert!(b.choice_options().iter().all(|k| k.starts_with("chest:")));
    b.choose("chest:heart").unwrap();
    b.set_move(1, 0).unwrap();
    b.move_hero();
    assert!(b.hero_pos().0 > 270);
    b.tick = 21600;
    b.begin_trial();
    assert_eq!(b.arena().unwrap().2, 0);
}

#[test]
fn ruins_need_a_full_second_and_can_only_be_used_once() {
    let mut b = game();
    let (x, y, _, _) = b.sites().into_iter().find(|v| v.2 == 1).unwrap();
    *b.world.get::<&mut Pos>(b.hero).unwrap() = Pos { x, y };
    for _ in 0..59 {
        b.tick += 1;
        b.explore().unwrap();
    }
    assert_eq!(b.pending_choices, 0);
    for _ in 0..75 {
        b.tick += 1;
        b.explore().unwrap();
    }
    assert_eq!(b.pending_choices, 1);
    assert!(b.run_state.visited.contains(&(x, y)));
}

#[test]
fn mobile_enemies_get_slower_as_their_radius_grows() {
    let c = content();
    let mut sizes: Vec<_> = c
        .enemies
        .values()
        .filter_map(|e| e.radius.map(|r| (r, e.speed)))
        .collect();
    sizes.sort();
    assert_eq!(sizes.len(), 5);
    for pair in sizes.windows(2) {
        assert!(pair[0].1 > pair[1].1);
    }
}

#[test]
fn new_areas_have_distinct_hit_geometry() {
    for (kind, hit, miss) in [
        ("blast", (115, 0), (-90, 0)),
        ("halo", (0, 90), (0, 0)),
        ("cone", (65, 40), (-70, 35)),
        ("beam", (85, 0), (0, 60)),
        ("cross", (0, -90), (65, 65)),
    ] {
        let mut b = game();
        let aim = body(&mut b, 80, 0, 100);
        let yes = body(&mut b, hit.0, hit.1, 100);
        let no = body(&mut b, miss.0, miss.1, 100);
        let mut ef = content()
            .spells
            .into_iter()
            .find(|s| s.effects[0].kind == kind)
            .unwrap()
            .effects
            .remove(0);
        ef.radius = 100;
        b.apply(aim, &ef, "test").unwrap();
        assert!(b.world.get::<&Hp>(yes).unwrap().cur < 100, "{kind}");
        assert_eq!(b.world.get::<&Hp>(no).unwrap().cur, 100, "{kind}");
    }
}

#[test]
fn actual_mobile_run_clears_two_deadlines_without_test_kills() {
    let mut b = game();
    let mut starts = Vec::new();
    let mut wins = 0;
    for _ in 0..30000 {
        if b.awaiting_choice() {
            let tick = b.tick();
            b.step_once().unwrap();
            assert_eq!(b.tick(), tick);
            let options = b.choice_options();
            b.choose(&options[1]).unwrap();
            continue;
        }
        let was = b.run_state.arena;
        b.step_once().unwrap();
        if was.is_none() && b.arena().is_some() {
            starts.push(b.tick());
        }
        if was.is_some() && b.arena().is_none() {
            assert!(b.run_state.kills - was.unwrap().2 >= 3500);
            wins += 1;
            if wins == 2 {
                break;
            }
        }
        assert!(b.hero_hp() > 0);
    }
    assert_eq!(starts, [10800, 21600]);
    assert_eq!(wins, 2);
}
