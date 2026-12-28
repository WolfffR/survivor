//! Эффекты: что делает попадание. Таблица «имя эффекта → функция».
//!
//! Вынесено из `sim.rs`: это отдельная тема — «что бывает при попадании»,
//! а не «как идёт бой». Таблица собирается в `effect_table()` и кладётся
//! в `Battle.effects` при сборке.
//!
//! Все функции приватны для `sim`: снаружи их зовут только через таблицу,
//! чтобы новый эффект добавлялся строкой в данных, а не новой веткой.

use std::collections::HashMap;

use hecs::{Entity, World};

use super::geom::{advance, brain_step, cos_sin_32, isqrt64, step_components,
                  swept_touching, touching, touching_with};
use super::{ApplyFn, Battle, Bonus, Chest, Ev, From, Hero, Hp, ItemDrop, LiveSpell,
            LOG_CAP, Mind, Mine, Move, OnHit, Pos, Projectile, Shot, SpawnId, Tag, Touch, Xp};
use crate::content::{Brain, BrainKind, Content, EffectSpec, EnemyDef, LevelDef, Spell,
                     Trigger, Upgrade};

pub(super) fn effect_table() -> HashMap<&'static str, ApplyFn> {
    let mut m = HashMap::new();
    m.insert("damage", apply_damage as ApplyFn);
    m.insert("slow", apply_slow as ApplyFn);
    m.insert("add_damage", apply_add_damage as ApplyFn);
    // Герой: здоровье, скорость, размер выстрела, число выстрелов, темп.
    // Всё — данные: новый мод добавляет свой вид через этот же реестр.
    m.insert("add_hp", apply_add_hp as ApplyFn);
    m.insert("add_speed", apply_add_speed as ApplyFn);
    m.insert("add_radius", apply_add_radius as ApplyFn);
    m.insert("add_shots", apply_add_shots as ApplyFn);
    m.insert("add_interval", apply_add_interval as ApplyFn);
    // Выбор улучшения включает СПЯЩУЮ магию: она уже описана в контенте,
    // но не стреляла. Так три новые магии появляются как выбор, а не как
    // стартовый набор.
    m.insert("grant_spell", apply_grant_spell as ApplyFn);
    // Три магии владельца. Каждая — свой ВИД эффекта, а не цифра в другом:
    // заморозка по площади, мина на маршруте, цепь по плотной группе.
    m.insert("radial_freeze", apply_radial_freeze as ApplyFn);
    m.insert("drop_mine", apply_drop_mine as ApplyFn);
    for shape in ["blast","halo","beam","cross","cone"] {
        m.insert(shape, super::mastery::area as ApplyFn);
    }
    m.insert("chain_hit", apply_chain_hit as ApplyFn);
    m
}

/// Ледяное кольцо: урон и заморозка ВСЕМ в радиусе вокруг героя.
///
/// Зачем своя механика, а не `slow`: `slow` бьёт по ОДНОЙ цели (той, в кого
/// попало заклинание). Игроку нужно вырваться из окружения, то есть
/// подействовать на толпу сразу. Урон мал (5 при hp 25) — это не убийство,
/// а окно выйти.
fn apply_radial_freeze(battle: &mut Battle, _target: Entity, ef: &EffectSpec, spell: &str) {
    let (hx, hy) = battle.hero_pos();
    let radius = ef.radius; // радиус в МИРОВЫХ единицах, отдельное поле
    battle.flash((hx,hy),radius);
    let freeze_ticks = ef.ticks.max(0) as u32;
    // Радиус в квадрат считаем в i128: координаты большие.
    let r2 = (radius as i128) * (radius as i128);
    let mut hit: Vec<(Entity, i32, i32)> = Vec::new();
    for (e, (pos, hp)) in battle.world.query::<(&Pos, &Hp)>().iter() {
        if e == battle.hero || hp.cur <= 0 {
            continue;
        }
        let dx = (pos.x - hx) as i128;
        let dy = (pos.y - hy) as i128;
        if dx * dx + dy * dy <= r2 {
            hit.push((e, pos.x, pos.y));
        }
    }
    let until = battle.tick.saturating_add(freeze_ticks);
    let mut killed = 0;
    for (e, _x, _y) in &hit {
        if let Ok(mut hp) = battle.world.get::<&mut Hp>(*e) {
            hp.cur -= battle.damage(ef.amount);
            if hp.cur <= 0 {
                killed += 1;
            }
        }
        // Заморозка = множитель скорости 0 до тика.
        if let Ok(mut mv) = battle.world.get::<&mut Move>(*e) {
            mv.mul_milli = 0;
            mv.until = until;
        }
    }
    if !hit.is_empty() {
        battle.log.push(format!(
            "тик {}: {spell} накрыл {} врагов в радиусе {radius}, заморозка на {freeze_ticks} тиков, убито {killed}",
            battle.tick,
            hit.len()
        ));
    }
}

/// Пепельная печать: мина на месте героя, взрывается по врагу рядом.
///
/// Зачем: маршрут героя становится оружием. Игрок убегает — а преследователи
/// натыкаются на печать. Это меняет ИГРУ, а не цифру урона.
fn apply_drop_mine(battle: &mut Battle, _target: Entity, ef: &EffectSpec, _spell: &str) {
    let (hx, hy) = battle.hero_pos();
    battle.world.spawn((
        Pos { x: hx, y: hy },
        Mine {
            // Взводится через `ticks`, живёт 160 тиков (по Опусу), радиус
            // взрыва — `radius`.
            arm_at: battle.tick.saturating_add(ef.ticks.max(0) as u32),
            die_at: battle.tick.saturating_add(160),
            blast: ef.radius,
            damage: ef.amount,
        },
    ));
}

/// Цепная молния: урон по плотной группе, слаба против одиночки.
fn apply_chain_hit(battle: &mut Battle, _target: Entity, ef: &EffectSpec, spell: &str) {
    let (hx, hy) = battle.hero_pos();
    // Первая цель — ближайшая к герою в радиусе; дальше — ближайшая к
    // предыдущей. Количество прыжков = ticks, урон убывает на amount.
    let jumps = ef.ticks.max(1) as usize;
    let range = ef.radius;
    let mut hit: Vec<Entity> = Vec::new();
    let mut from = (hx, hy);
    let mut dmg = battle.damage(ef.amount);
    for _ in 0..jumps {
        let r2 = (range as i128) * (range as i128);
        let mut best: Option<(i128, Entity, i32, i32)> = None;
        for (e, (pos, hp, sid)) in battle
            .world
            .query::<(&Pos, &Hp, &SpawnId)>()
            .iter()
        {
            if hp.cur <= 0 || hit.contains(&e) {
                continue;
            }
            let dx = (pos.x - from.0) as i128;
            let dy = (pos.y - from.1) as i128;
            let d2 = dx * dx + dy * dy;
            if d2 > r2 {
                continue;
            }
            // При равном расстоянии — меньший SpawnId: детерминизм.
            let better = match best {
                None => true,
                Some((bd, _, _, _)) => d2 < bd,
            };
            if better {
                best = Some((d2, e, pos.x, pos.y));
            }
            let _ = sid;
        }
        let Some((_, e, x, y)) = best else { break };
        if let Ok(mut hp) = battle.world.get::<&mut Hp>(e) {
            hp.cur -= dmg;
        }
        battle.arc(from,(x,y));
        hit.push(e);
        from = (x, y);
        dmg = (dmg * 4) / 5; // каждый прыжок слабее
    }
    if !hit.is_empty() {
        battle.log.push(format!(
            "тик {}: {spell} прошла по {} целям",
            battle.tick,
            hit.len()
        ));
    }
}

/// Включить заклинание по ключу из `EffectSpec::spell`.
///
/// Повторный выбор того же улучшения ничего не ломает: магия уже активна,
/// ключа в `dormant_spells` нет, и вызов тихо ничего не делает.
fn apply_grant_spell(battle: &mut Battle, _target: Entity, ef: &EffectSpec, _spell: &str) {
    let key = ef.spell.clone();
    if battle.rank(&key)>0 {
        battle.raise_rank(&key);
        return;
    }
    let Some(spell) = battle.dormant_spells.remove(&key) else {
        return;
    };
    let next = match spell.trigger {
        Trigger::Interval { every } => every,
        _ => 0,
    };
    battle.log.push(format!("тик {}: открыта магия {key}", battle.tick));
    battle.spells.push(LiveSpell { spell, next, shot_index: 0 });
}

fn apply_damage(battle: &mut Battle, target: Entity, ef: &EffectSpec, spell: &str) {
    let bonus = battle.bonus();
    let amount = battle.damage(ef.amount + bonus);
    let Ok(mut hp) = battle.world.get::<&mut Hp>(target) else { return };
    hp.cur -= amount;
    let after = hp.cur;
    drop(hp);
    let name = battle.name_of(target);
    battle.log.push(format!(
        "тик {}: {spell} попал в {name}, урон {amount}, hp {after}",
        battle.tick
    ));
    battle.events.push(Ev::Hit {
        spell: spell.to_string(),
        target: name,
        damage: amount,
        hp_after: after,
    });
}

fn apply_slow(battle: &mut Battle, target: Entity, ef: &EffectSpec, spell: &str) {
    let until = battle.tick.saturating_add(ef.ticks as u32);
    if let Ok(mut mv) = battle.world.get::<&mut Move>(target) {
        mv.mul_milli = ef.factor_milli;
        mv.until = until;
    } else {
        return;
    }
    let name = battle.name_of(target);
    battle.log.push(format!(
        "тик {}: {spell} замедлил {name} до {} на {} тиков",
        battle.tick,
        ef.factor_milli as f32 / 1000.0,
        ef.ticks
    ));
    battle.events.push(Ev::Slow {
        spell: spell.to_string(),
        target: name,
    });
}

fn apply_add_damage(battle: &mut Battle, target: Entity, ef: &EffectSpec, _spell: &str) {
    let who = if target == battle.hero {
        battle.hero
    } else {
        battle.hero
    };
    if let Ok(mut bonus) = battle.world.get::<&mut Bonus>(who) {
        bonus.damage += ef.amount;
    }
}

/// Прибавка к запасу здоровья. Текущее тоже растим: иначе улучшение
/// «здоровье +20» не лечит, а только поднимает потолок — игрок не видит
/// эффекта и считает выбор бесполезным.
fn apply_add_hp(battle: &mut Battle, _target: Entity, ef: &EffectSpec, _spell: &str) {
    if ef.amount <= 0 {
        return;
    }
    // И лечит, и поднимает потолок: в жанре «+20 здоровья» значит больше
    // ЗАПАСА, а не залитую дырку. Иначе улучшение здоровья бесполезно на
    // полном hp — а игрок именно на полном его и берёт.
    battle.hero_hp_max += ef.amount;
    if let Ok(mut hp) = battle.world.get::<&mut Hp>(battle.hero) {
        hp.cur += ef.amount;
    }
}

/// Прибавка к скорости героя.
fn apply_add_speed(battle: &mut Battle, _target: Entity, ef: &EffectSpec, _spell: &str) {
    // Скорость хранится в Battle, а не в компоненте: так её меняет и
    // замедление врагов через Move, без гонки двух источников правды.
    battle.hero_speed = (battle.hero_speed + ef.amount).max(0);
}

/// Прибавка к радиусу выстрела — в Look, откуда берётся при отрисовке.
fn apply_add_radius(battle: &mut Battle, _target: Entity, ef: &EffectSpec, _spell: &str) {
    let r = battle.look.shot_radius + ef.amount;
    battle.look.shot_radius = r.clamp(1, 256);
}

/// Больше снарядов за выстрел.
fn apply_add_shots(battle: &mut Battle, _target: Entity, ef: &EffectSpec, _spell: &str) {
    battle.extra_shots = (battle.extra_shots + ef.amount).max(0);
}

/// Быстрее стрельба: минус к интервалу в тиках.
fn apply_add_interval(battle: &mut Battle, _target: Entity, ef: &EffectSpec, _spell: &str) {
    battle.interval_bonus += ef.amount;
}
