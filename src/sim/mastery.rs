//! Общая геометрия попаданий и следов заклинаний.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Shape {
    Blast,
    Beam,
    Cross,
    Halo,
    Cone,
}

#[derive(Clone, Copy)]
pub(crate) struct Trace {
    pub shape: Shape,
    pub origin: (i32, i32),
    pub dir: (f32, f32),
    pub radius: i32,
    pub end: u32,
}

impl Trace {
    fn hits(&self, x: i32, y: i32, body: i32) -> bool {
        let dx = (x - self.origin.0) as f32;
        let dy = (y - self.origin.1) as f32;
        let (ux, uy) = self.dir;
        let along = dx * ux + dy * uy;
        let side = (dx * uy - dy * ux).abs();
        let r = self.radius as f32;
        let pad = body as f32;
        let d2 = dx * dx + dy * dy;
        match self.shape {
            Shape::Blast => d2 <= (r + pad).powi(2),
            Shape::Halo => d2 <= (r + pad).powi(2) && d2 >= (r * 0.52 - pad).max(0.).powi(2),
            Shape::Beam => along >= -pad && along <= r + pad && side <= pad + 18.,
            Shape::Cross => {
                dx.abs().max(dy.abs()) <= r + pad && dx.abs().min(dy.abs()) <= pad + 28.
            }
            Shape::Cone => d2 <= (r + pad).powi(2) && along + pad >= side,
        }
    }
}

pub(super) fn area(b: &mut Battle, target: Entity, ef: &EffectSpec, _: &str) {
    let Ok(p) = b.world.get::<&Pos>(target) else {
        return;
    };
    let aim = (p.x, p.y);
    drop(p);
    let hero = b.hero_pos();
    let dx = (aim.0 - hero.0) as f32;
    let dy = (aim.1 - hero.1) as f32;
    let len = dx.hypot(dy);
    let shape = match ef.kind.as_str() {
        "blast" => Shape::Blast,
        "beam" => Shape::Beam,
        "cone" => Shape::Cone,
        "cross" => Shape::Cross,
        "halo" => Shape::Halo,
        _ => return,
    };
    let trace = Trace {
        shape,
        origin: if shape == Shape::Blast { aim } else { hero },
        dir: if len == 0. {
            (1., 0.)
        } else {
            (dx / len, dy / len)
        },
        radius: ef.radius,
        end: b.tick + 10,
    };
    let amount = b.damage(ef.amount);
    for (_, (p, tag, hp)) in b.world.query_mut::<(&Pos, &Tag, &mut Hp)>() {
        if hp.cur > 0 && trace.hits(p.x, p.y, tag.radius) {
            hp.cur -= amount;
        }
    }
    b.traces.push(trace);
}

impl Battle {
    pub(super) fn flash(&mut self, origin: (i32, i32), radius: i32) {
        self.traces.push(Trace {
            origin,
            radius,
            shape: Shape::Blast,
            dir: (0., 0.),
            end: self.tick + 10,
        });
    }
    pub(super) fn arc(&mut self, origin: (i32, i32), to: (i32, i32)) {
        let (dx, dy) = ((to.0 - origin.0) as f32, (to.1 - origin.1) as f32);
        let len = dx.hypot(dy).max(1.);
        self.traces.push(Trace {
            origin,
            radius: len as i32,
            shape: Shape::Beam,
            dir: (dx / len, dy / len),
            end: self.tick + 7,
        });
    }
    pub(crate) fn traces(&self) -> &[Trace] {
        &self.traces
    }
    pub(super) fn granted(&self, key: &str) -> Option<&str> {
        let ef = self.upgrades.get(key)?.effects.first()?;
        (ef.kind == "grant_spell").then_some(&ef.spell)
    }
    fn magic(&self, key: &str) -> Option<&Spell> {
        self.spells
            .iter()
            .map(|l| &l.spell)
            .find(|s| s.key == key)
            .or_else(|| self.dormant_spells.get(key))
    }
    pub fn rank(&self, key: &str) -> u8 {
        self.run_state
            .ranks
            .get(key)
            .map(|p| p.0)
            .unwrap_or_else(|| self.spells.iter().any(|s| s.spell.key == key) as u8)
    }
    pub(super) fn raise_rank(&mut self, key: &str) {
        let n = self.rank(key);
        if n >= 7 || !self.magic(key).is_some_and(|s| s.perks.len() == 2) {
            return;
        }
        self.run_state.ranks.insert(key.into(), (n + 1, None));
        if n == 6 {
            self.run_state.perk_for = Some(key.into());
        }
    }
    pub(super) fn equip(&mut self, key: &str, i: usize) -> Result<(), PlayError> {
        let err = || PlayError {
            detail: "нет такого перка".into(),
            key: key.into(),
        };
        let live = self
            .spells
            .iter_mut()
            .find(|l| l.spell.key == key)
            .ok_or_else(err)?;
        let p = live.spell.perks.get(i).ok_or_else(err)?;
        live.spell.trigger = Trigger::Interval { every: p.every };
        live.spell.effects = p.effects.clone();
        live.spell.projectile = None;
        live.next = self.tick + 1;
        self.run_state.ranks.insert(key.into(), (7, Some(i)));
        Ok(())
    }
    pub(super) fn special_label(&self, key: &str) -> Option<String> {
        if self.run_state.chest_menu {
            return Some(
                match key {
                    "chest:heart" => "Багровая чаша|+45 к здоровью и его пределу",
                    "chest:fang" => "Клык зверя|+12 к урону магии",
                    _ => "Звёздное стекло|Невидимость на 10 секунд",
                }
                .into(),
            );
        }
        if let Some(k) = &self.run_state.perk_for {
            let s = self.magic(k)?;
            let p = s.perks.get(if key == "perk:0" { 0 } else { 1 })?;
            return Some(format!("{} · VII|{}", s.name, p.name));
        }
        let k = self.granted(key)?;
        let s = self.magic(k)?;
        if s.perks.is_empty() {
            return None;
        }
        let n = self.rank(k);
        let desc = match n {
            0 => match s.effects.first()?.kind.as_str() {
                "beam" => "Пронзает врагов по прямой",
                "blast" => "Взрыв вокруг ближайшей цели",
                "cross" => "Удар в четырёх направлениях",
                "halo" => "Кольцо с безопасным для врагов центром",
                "cone" => "Сметает врагов в секторе 90°",
                "chain_hit" => "Разряд перескакивает между целями",
                "drop_mine" => "Оставляет мину на пути",
                "radial_freeze" => "Замораживает врагов вокруг тебя",
                _ => "Изучить заклинание",
            },
            6 => "Выбрать один из двух перков",
            _ => "Увеличить базовый урон на 25%",
        };
        Some(format!("{}  ·  {}/7|{}", s.name, n + 1, desc))
    }
    pub(super) fn special_choice(&mut self, key: &str) -> Result<bool, PlayError> {
        if self.run_state.chest_menu {
            match key {
                "chest:heart" => {
                    self.hero_hp_max += 45;
                    self.world.get::<&mut Hp>(self.hero).unwrap().cur += 45;
                }
                "chest:fang" => self.world.get::<&mut Bonus>(self.hero).unwrap().damage += 12,
                _ => self.rune(1)?,
            }
            self.run_state.chest_menu = false;
        } else if let Some(k) = self.run_state.perk_for.clone() {
            self.equip(&k, if key == "perk:0" { 0 } else { 1 })?;
            self.run_state.perk_for = None;
        } else {
            return Ok(false);
        }
        self.events.push(Ev::Chosen {
            key: key.into(),
            bonus: self.bonus(),
        });
        self.pending = false;
        self.offered.clear();
        Ok(true)
    }
}
