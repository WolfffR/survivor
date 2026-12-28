//! Разбор json-таблиц контента: заклинания, враги, волны, предметы.
//!
//! Вынесено из `content.rs`. Здесь только перевод данных в типы; сами типы
//! живут в родителе. Модуль не знает ни о бое, ни о сейвах — он превращает
//! текст мода в таблицы, и больше ничего.

use serde_json::Value;

use super::*;

pub(super) fn key_of(item: &Value, file: &str, mod_id: &str, index: usize) -> Result<String, LoadError> {
    let id = item
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| err(file, &format!("#{index}"), "нет id"))?;
    if id.is_empty() || id.contains(':') {
        return Err(err(file, id, "id пустой или содержит двоеточие"));
    }
    Ok(format!("{mod_id}:{id}"))
}

pub(super) fn parse_one_effect(ef: &Value, file: &str, key: &str, i: usize) -> Result<EffectSpec, LoadError> {
    let kind = ef
        .get("kind")
        .and_then(|v| v.as_str())
        .ok_or_else(|| err(file, key, format!("эффект #{i} без kind")))?
        .to_string();
    let rule = effect_rule(&kind)
        .ok_or_else(|| err(file, key, format!("битая ссылка на эффект {kind}")))?;
    let amount = ef.get("amount").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    let ticks = ef.get("ticks").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    let factor_milli = if let Some(v) = ef.get("factor") {
        let n = v.as_f64().ok_or_else(|| err(file, key, "factor не число"))?;
        if !(0.0..=1.0).contains(&n) {
            return Err(err(file, key, "factor вне 0..1"));
        }
        (n * 1000.0).round() as i32
    } else {
        1000
    };
    // Радиус площадных магий — в мировых единицах, не доля.
    let radius = if let Some(v) = ef.get("radius") {
        let n = v.as_i64().ok_or_else(|| err(file, key, "radius не число"))?;
        if !(1..=200_000).contains(&n) {
            return Err(err(file, key, "radius вне 1..200000"));
        }
        n as i32
    } else {
        0
    };
    if matches!(kind.as_str(), "blast" | "beam" | "cross" | "halo" | "cone") && radius == 0 {
        return Err(err(file, key, "магии нужен radius"));
    }
    if rule.needs_factor && (ticks <= 0 || factor_milli <= 0) {
        return Err(err(
            file,
            key,
            format!("{kind} требует factor и ticks"),
        ));
    }
    if rule.needs_amount && amount == 0 {
        return Err(err(file, key, format!("{kind} требует amount")));
    }
    // Ключ включаемой магии — у `grant_spell`; у остальных видов пусто.
    let spell = ef
        .get("spell")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if kind == "grant_spell" && spell.is_empty() {
        return Err(err(file, key, "grant_spell требует поле spell"));
    }
    Ok(EffectSpec {
        kind,
        amount,
        factor_milli,
        ticks,
        radius,
        spell,
    })
}

/// Пассивки класса: поле `passives`, а не `effects`, и оно опционально.
///
/// Отдельное имя нужно потому, что у класса `effects` нет вовсе — класс не
/// «применяет» эффекты по триггеру, он их имеет на старте. Пустой список —
/// законный класс без пассивок; у заклинания и улучшения `effects` остаются
/// обязательными: без эффектов строка не делает ничего.
pub(super) fn parse_passives(item: &Value, file: &str, key: &str) -> Result<Vec<EffectSpec>, LoadError> {
    let Some(list) = item.get("passives") else {
        return Ok(Vec::new());
    };
    let list = list
        .as_array()
        .ok_or_else(|| err(file, key, "passives должен быть массивом"))?;
    let mut out = Vec::new();
    for (i, ef) in list.iter().enumerate() {
        out.push(parse_one_effect(ef, file, key, i)?);
    }
    Ok(out)
}

/// Дроп у врага: `"drop": {"table": "common", "chance": 250}`.
///
/// `chance` в тысячных: 250 = 25%. Тысячные, а не проценты, потому что 1%
/// и 0.1% — разные вещи, а целыми процентами 0.1% не выразить.
pub(super) fn parse_drop(item: &Value, file: &str, key: &str) -> Result<Option<DropDef>, LoadError> {
    let Some(raw) = item.get("drop") else {
        return Ok(None);
    };
    let table = raw
        .get("table")
        .and_then(|v| v.as_str())
        .ok_or_else(|| err(file, key, "drop без table"))?;
    let chance = raw
        .get("chance")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| err(file, key, "drop без chance"))?;
    if chance > 1000 {
        return Err(err(file, key, "drop.chance вне 0..=1000"));
    }
    Ok(Some(DropDef {
        table: table.to_string(),
        chance_milli: chance as u16,
    }))
}

/// Предмет: `{"id": "ring", "effects": [...], "max_stacks": 3}`.
///
/// Эффекты — те же, что у улучшений: второй реестр эффектов был бы второй
/// правдой, и «предмет лечит» пришлось бы писать заново.
pub(super) fn parse_item(item: &Value, file: &str, mod_id: &str, index: usize) -> Result<ItemDef, LoadError> {
    let key = key_of(item, file, mod_id, index)?;
    let max_stacks = item.get("max_stacks").and_then(|v| v.as_u64()).unwrap_or(1);
    if max_stacks == 0 {
        return Err(err(file, &key, "max_stacks обязан быть > 0, иначе предмет бесполезен"));
    }
    Ok(ItemDef {
        effects: parse_effects(item, file, &key)?,
        max_stacks: max_stacks.min(u32::MAX as u64) as u32,
        key,
    })
}

/// Таблица дропа: `{"id": "common", "entries": [{"item": "m:ring", "weight": 3}]}`.
pub(super) fn parse_loot(item: &Value, file: &str, mod_id: &str, index: usize) -> Result<(String, LootTable), LoadError> {
    let key = key_of(item, file, mod_id, index)?;
    let list = item
        .get("entries")
        .and_then(|v| v.as_array())
        .ok_or_else(|| err(file, &key, "нет entries"))?;
    let mut entries = Vec::new();
    for entry in list {
        let item_key = entry
            .get("item")
            .and_then(|v| v.as_str())
            .ok_or_else(|| err(file, &key, "entry без item"))?;
        let weight = entry
            .get("weight")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| err(file, &key, "entry без weight"))?;
        if weight > u32::MAX as u64 {
            return Err(err(file, &key, "weight слишком велик"));
        }
        entries.push((item_key.to_string(), weight as u32));
    }
    let table = LootTable::new(entries).map_err(|e| err(file, &key, e))?;
    Ok((key, table))
}

pub(super) fn parse_effects(item: &Value, file: &str, key: &str) -> Result<Vec<EffectSpec>, LoadError> {
    let list = item
        .get("effects")
        .and_then(|v| v.as_array())
        .ok_or_else(|| err(file, key, "нет effects"))?;
    let mut out = Vec::new();
    for (i, ef) in list.iter().enumerate() {
        out.push(parse_one_effect(ef, file, key, i)?);
    }
    Ok(out)
}

pub(super) fn parse_trigger(item: &Value, file: &str, key: &str) -> Result<Trigger, LoadError> {
    let t = item
        .get("trigger")
        .ok_or_else(|| err(file, key, "нет trigger"))?;
    let kind = t
        .get("kind")
        .and_then(|v| v.as_str())
        .ok_or_else(|| err(file, key, "trigger без kind"))?;
    // Имя и правило разбора — из одной таблицы: добавить триггер значит
    // добавить одну строку в TRIGGER_RULES, а не править два списка.
    let rule = trigger_rule(kind)
        .ok_or_else(|| err(file, key, format!("неизвестный trigger {kind}")))?;
    match rule.needs_every {
        true => {
            let every = t.get("every").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            if every == 0 {
                return Err(err(file, key, "interval требует every > 0"));
            }
            Ok(Trigger::Interval { every })
        }
        false => match rule.kind {
            "hit" => Ok(Trigger::Hit),
            "pickup" => Ok(Trigger::Pickup),
            _ => unreachable!("правило без every обязано быть hit или pickup"),
        },
    }
}

pub(super) fn parse_spell(item: &Value, file: &str, mod_id: &str, index: usize) -> Result<Spell, LoadError> {
    let key = key_of(item, file, mod_id, index)?;
    let mut perks = Vec::new();
    if let Some(list) = item.get("perks") {
        for p in list.as_array().ok_or_else(|| err(file, &key, "perks должен быть массивом"))? {
            let name = p["name"].as_str().filter(|s| !s.is_empty())
                .ok_or_else(|| err(file, &key, "нет названия перка"))?;
            let every = p["every"].as_u64().filter(|n| (1..=u32::MAX as u64).contains(n))
                .ok_or_else(|| err(file, &key, "неверный интервал перка"))?;
            let effects = parse_effects(p, file, &key)?;
            if effects.is_empty() || effects.iter().any(|e| e.kind.starts_with("add_") || e.kind == "grant_spell") {
                return Err(err(file, &key, "перку нужны боевые эффекты"));
            }
            perks.push(Perk { name: name.into(), every: every as u32, effects });
        }
        if perks.len() != 2 { return Err(err(file, &key, "нужны два перка")); }
    }
    Ok(Spell {
        name: item["name"].as_str().unwrap_or(&key).into(),
        perks,
        trigger: parse_trigger(item, file, &key)?,
        effects: parse_effects(item, file, &key)?,
        projectile: parse_projectile(item, file, &key)?,
        // Нет поля — магия активна сразу (прежнее поведение всех модов).
        dormant: item.get("dormant").and_then(|v| v.as_bool()).unwrap_or(false),
        file: file.to_string(),
        key,
    })
}

/// Поле `projectile`: {speed > 0, ttl > 0}. Нет поля — снаряд мгновенный.
///
/// Скорость ноль или отрицательная — ошибка, которая НАЗЫВАЕТ поле: стоящий
/// снаряд никогда не долетит, и это выглядело бы как «выстрел не работает».
pub(super) fn parse_projectile(
    item: &Value,
    file: &str,
    key: &str,
) -> Result<Option<ProjectileDef>, LoadError> {
    let Some(raw) = item.get("projectile") else {
        return Ok(None);
    };
    let speed = raw
        .get("speed")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| err(file, key, "projectile без speed"))?;
    if speed <= 0 {
        return Err(err(file, key, "projectile.speed должен быть > 0"));
    }
    let ttl = raw
        .get("ttl")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| err(file, key, "projectile без ttl"))?;
    if ttl == 0 {
        return Err(err(file, key, "projectile.ttl должен быть > 0"));
    }
    Ok(Some(ProjectileDef {
        speed: speed as i32,
        ttl: ttl as u32,
    }))
}

/// Мозг врага из поля `brain`. Нет поля — прежняя ходьба.
///
/// Вид берётся из `BRAIN_RULES`: неизвестное имя — ошибка, которая его
/// НАЗЫВАЕТ (иначе опечатка в моде молча превращается в обычного преследователя).
/// Дистанция требуется только тому виду, которому она нужна по таблице.
pub(super) fn parse_brain(item: &Value, file: &str, key: &str) -> Result<Brain, LoadError> {
    let Some(raw) = item.get("brain") else {
        return Ok(Brain::default_chase());
    };
    if !raw.is_object() {
        return Err(err(file, key, "brain должен быть объектом {kind, range}"));
    }
    let kind = raw
        .get("kind")
        .and_then(|v| v.as_str())
        .ok_or_else(|| err(file, key, "у brain нет kind"))?;
    let rule = brain_rule(kind).ok_or_else(|| {
        err(
            file,
            key,
            format!("неизвестный brain {kind}, есть: {}", brain_kinds().join(", ")),
        )
    })?;
    let range = raw.get("range").and_then(|v| v.as_i64()).unwrap_or(0);
    let range = i32::try_from(range).map_err(|_| err(file, key, "brain.range вне i32"))?;
    if rule.needs_range && range <= 0 {
        return Err(err(file, key, format!("brain {kind} требует range > 0")));
    }
    Ok(Brain { kind: rule.brain, range })
}

pub(super) fn parse_enemy(item: &Value, file: &str, mod_id: &str, index: usize) -> Result<EnemyDef, LoadError> {
    let key = key_of(item, file, mod_id, index)?;
    let hp = item.get("hp").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    let speed = item.get("speed").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    if hp <= 0 || speed < 0 {
        return Err(err(file, &key, "у врага hp > 0, speed >= 0"));
    }
    let on_hit = item
        .get("on_hit")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let damage = item.get("damage").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    if damage < 0 {
        return Err(err(file, &key, "damage не может быть отрицательным"));
    }
    let brain = parse_brain(item, file, &key)?;
    let drop = parse_drop(item, file, &key)?;
    let radius = item.get("radius").map(|v| v.as_i64().filter(|r| (1..=256).contains(r))
        .map(|r| r as i32).ok_or_else(|| err(file, &key, "radius вне 1..256"))).transpose()?;
    Ok(EnemyDef {
        radius,
        key,
        file: file.to_string(),
        hp,
        speed,
        damage,
        on_hit,
        // Нет поля — прежнее поведение: удар каждый тик. Игра задаёт своё
        // значение в контенте, тесты контакта остаются как были.
        contact_every: item
            .get("contact_every")
            .and_then(|v| v.as_u64())
            .map(|v| v as u32)
            .unwrap_or(1)
            .max(1),
        xp: item.get("xp").and_then(|v| v.as_i64()).unwrap_or(1) as i32,
        drop,
        brain,
    })
}

pub(super) fn parse_wave(
    item: &Value,
    file: &str,
    mod_id: &str,
    index: usize,
    limits_max_spawn: u32,
) -> Result<Wave, LoadError> {
    let key = key_of(item, file, mod_id, index)?;
    let list = item
        .get("spawns")
        .and_then(|v| v.as_array())
        .ok_or_else(|| err(file, &key, "нет spawns"))?;
    let mut spawns = Vec::new();
    for spawn in list {
        let enemy = spawn
            .get("enemy")
            .and_then(|v| v.as_str())
            .ok_or_else(|| err(file, &key, "spawn без enemy"))?
            .to_string();
        let count = spawn.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        if !(1..=limits_max_spawn as u64).contains(&(count as u64)) {
            return Err(err(
                file,
                &key,
                format!("count вне 1..{limits_max_spawn}"),
            ));
        }
        spawns.push(Spawn { enemy, count });
    }
    if spawns.is_empty() {
        return Err(err(file, &key, "волна без спавнов"));
    }
    let at = match item.get("at") {
        None => None,
        Some(v) => {
            let n = v.as_u64().ok_or_else(|| err(file, &key, "at должен быть числом"))? as u32;
            if n == 0 {
                return Err(err(file, &key, "at должен быть > 0"));
            }
            Some(n)
        }
    };
    let every = match item.get("every") {
        None => None,
        Some(v) => {
            let n = v.as_u64().ok_or_else(|| err(file, &key, "every должен быть числом"))? as u32;
            if n == 0 {
                return Err(err(file, &key, "every должен быть > 0"));
            }
            Some(n)
        }
    };
    let bursts = match item.get("bursts") {
        None => 1,
        Some(v) => {
            let n = v.as_u64().ok_or_else(|| err(file, &key, "bursts должен быть числом"))? as u32;
            if n == 0 {
                return Err(err(file, &key, "bursts должен быть > 0"));
            }
            n
        }
    };
    // Поток без момента старта неоднозначен: «каждый every тиков» от чего?
    // Требуем `at`, чтобы кривая была задана целиком, а не наполовину.
    if every.is_some() && at.is_none() {
        return Err(err(file, &key, "every требует at"));
    }
    if every.is_none() && bursts != 1 {
        return Err(err(file, &key, "bursts требует every"));
    }
    // Потолок пула — на ВЕСЬ поток, а не на одну порцию: иначе поток
    // проскочит предел живых на третьей порции и бой упадёт в середине.
    let per_burst: u32 = spawns.iter().map(|s| s.count).sum();
    let total = per_burst.saturating_mul(bursts);
    if total > limits_max_spawn.saturating_mul(limits_max_spawn) {
        return Err(err(file, &key, format!("поток просит {total} врагов, это больше пула")));
    }
    let deadline = item["deadline"].as_bool().unwrap_or(false);
    let repeat = item["repeat"].as_bool().unwrap_or(false);
    if (deadline || repeat) && (every.is_none() || deadline && repeat) {
        return Err(err(file, &key, "поток требует every и ровно один режим"));
    }
    Ok(Wave {
        deadline, repeat,
        key,
        file: file.to_string(),
        spawns,
        at,
        every,
        bursts,
    })
}

pub(super) fn parse_upgrade(item: &Value, file: &str, mod_id: &str, index: usize) -> Result<Upgrade, LoadError> {
    let key = key_of(item, file, mod_id, index)?;
    Ok(Upgrade {
        effects: parse_effects(item, file, &key)?,
        file: file.to_string(),
        key,
    })
}
