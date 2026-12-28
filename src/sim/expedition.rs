//! Долгий забег: календарь испытаний, исследование и руны.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunState {
    pub(super) kills: u64,
    pub(super) offered: Vec<String>,
    pub(super) pending_choices: u32,
    pub(super) stats: Option<(i32, i32, i32, i32, i32)>,
    pub(super) inventory: Vec<(String, u32)>,
    pub(super) fraction: i64,
    pub(super) arena: Option<(i32, i32, u64)>,
    pub(super) power_until: u32,
    pub(super) hidden_until: u32,
    pub(super) runes: Vec<(i32, i32, u8, u32)>,
    pub(super) visited: BTreeSet<(i32, i32)>,
    pub(super) channel: Option<(i32, i32, u32)>,
    pub(super) ranks: BTreeMap<String, (u8, Option<usize>)>,
    pub(super) perk_for: Option<String>,
    pub(super) chests: u32,
    pub(super) chest_menu: bool,
    pub(super) notice: (i32, u32),
}

pub(crate) const CELL: i32 = 840;
impl Battle {
    pub(crate) fn expedition_snapshot(&self) -> RunState {
        let mut s = self.run_state.clone();
        if self.period() > 0 {
            s.pending_choices = self.pending_choices;
            s.offered = self.offered.clone();
            s.stats = Some((
                self.hero_hp_max,
                self.hero_speed,
                self.extra_shots,
                self.interval_bonus,
                self.look.shot_radius,
            ));
            s.inventory = self.inventory();
        }
        s
    }
    pub(super) fn restore_expedition(&mut self) -> Result<(), PlayError> {
        let period = self.period();
        let s = &mut self.run_state;
        let bad = || PlayError {
            detail: "некорректный прогресс забега".into(),
            key: "save.expedition".into(),
        };
        if !(0..100).contains(&s.fraction)
            || s.runes.iter().any(|r| r.2 > 3)
            || s.arena.is_some_and(|(_, _, n)| n > s.kills)
            || s.ranks.iter().any(|(k, (n, i))| {
                *n > 7
                    || !self.spells.iter().any(|l| &l.spell.key == k)
                    || (*n == 7 && i.is_none() && s.perk_for.as_ref() != Some(k))
            })
        {
            return Err(bad());
        }
        if let Some(stats) = s.stats.take() {
            (
                self.hero_hp_max,
                self.hero_speed,
                self.extra_shots,
                self.interval_bonus,
                self.look.shot_radius,
            ) = stats;
        }
        for (key, count) in std::mem::take(&mut s.inventory) {
            if self.items.get(&key).is_none_or(|d| count > d.max_stacks) {
                return Err(bad());
            }
            self.inventory.set_stacks(&key, count);
        }
        if period > 0 {
            let offset = self.tick / period * period;
            for t in &mut self.chest_ticks {
                *t = t.saturating_add(offset);
            }
        }
        self.chest_next = self.chest_ticks.partition_point(|t| *t <= self.tick);
        self.pending_choices = std::mem::take(&mut s.pending_choices);
        self.offered = std::mem::take(&mut s.offered);
        self.pending = !self.offered.is_empty();
        if s.chest_menu {
            if self.offered != ["chest:heart", "chest:fang", "chest:star"] {
                return Err(bad());
            }
        } else if s.perk_for.is_some() {
            if self.offered != ["perk:0", "perk:1"] {
                return Err(bad());
            }
        } else if self.offered.iter().any(|k| !self.upgrades.contains_key(k)) {
            return Err(bad());
        }
        Ok(())
    }
    pub fn arena(&self) -> Option<(i32, i32, u32)> {
        self.run_state
            .arena
            .map(|(x, y, k)| (x, y, self.run_state.kills.saturating_sub(k) as u32))
    }
    pub fn hidden(&self) -> bool {
        self.tick < self.run_state.hidden_until
    }
    pub(super) fn damage(&self, n: i32) -> i32 {
        if self.tick < self.run_state.power_until {
            n.saturating_mul(2)
        } else {
            n
        }
    }
    pub(super) fn period(&self) -> u32 {
        self.limits
            .deadline_seconds
            .saturating_mul(self.limits.tick_hz)
    }
    pub(super) fn begin_trial(&mut self) {
        let period = self.period();
        if period == 0 {
            return;
        }
        if self.tick % period == 0 && self.arena().is_none() {
            let (x, y) = self.hero_pos();
            self.run_state.arena = Some((x, y, self.run_state.kills));
            self.spawn_queue.clear();
        }
        // В длинной игре журнал событий не должен расти бесконечно.
        if self.events.len() > 8192 {
            self.events.drain(..4096);
        }
        if self.tick % self.tick_hz() == 0 {
            let (x, y) = self.hero_pos();
            let far: Vec<_> = self
                .world
                .query::<(&Tag, &Pos)>()
                .iter()
                .filter(|(_, (_, p))| {
                    (p.x - x).abs().max((p.y - y).abs()) > 2600 && !self.visible(p.x, p.y)
                })
                .map(|(e, _)| e)
                .collect();
            for e in far {
                self.world.despawn(e).ok();
            }
        }
    }
    pub(super) fn finish_trial(&mut self) {
        if self
            .arena()
            .is_some_and(|(_, _, n)| n >= self.limits.deadline_kills)
        {
            self.run_state.arena = None;
            self.spawn_queue.clear();
            self.run_state.chests += 1;
            self.notify(8);
        }
    }
    pub fn set_viewport(&mut self, w: u32, h: u32) {
        self.viewport = (w, h);
    }
    pub(super) fn visible(&self, x: i32, y: i32) -> bool {
        let (hx, hy) = self.hero_pos();
        let axis = |v: i32, c: i32, len: u32| {
            let px = ((v as f32 - c as f32) * self.camera_zoom() + len as f32 * 0.5).round();
            px >= 0.0 && px < len as f32
        };
        axis(x, hx, self.viewport.0) && axis(y, hy, self.viewport.1)
    }
    fn notify(&mut self, id: i32) {
        self.run_state.notice = (
            id,
            self.tick
                .saturating_add(self.limits.tick_hz.saturating_mul(2)),
        );
    }
    pub(super) fn rune(&mut self, kind: u8) -> Result<(), PlayError> {
        let until = |s: u32| {
            self.tick
                .saturating_add(self.limits.tick_hz.saturating_mul(s))
        };
        match kind {
            0 => self.run_state.power_until = until(15),
            1 => self.run_state.hidden_until = until(10),
            2 => self.take_orbs(true)?,
            3 => {
                for (_, (_, p, hp)) in self.world.query::<(&Tag, &Pos, &mut Hp)>().iter() {
                    if self.visible(p.x, p.y) {
                        hp.cur = 0;
                    }
                }
            }
            _ => return Ok(()),
        }
        self.notify(1 + kind as i32);
        Ok(())
    }
    pub fn runes(&self) -> &[(i32, i32, u8, u32)] {
        &self.run_state.runes
    }
    // География зависит только от сида и координат ячейки. Возврат на место
    // не восстанавливает награду, уход за экран не создаёт сущностей.
    pub fn sites(&self) -> Vec<(i32, i32, u8, bool)> {
        let (x, y) = self.hero_pos();
        let mut sites = Vec::new();
        let range = |v: i32, len: u32| {
            let extent = ((len as f32 * 0.5 / self.camera_zoom()) as i32 / CELL).min(8) + 1;
            let c = v.div_euclid(CELL);
            c - extent..=c + extent
        };
        for i in range(x, self.viewport.0) {
            for j in range(y, self.viewport.1) {
                let mut r = Rng::new(sub_seed(
                    self.seed,
                    "ruins",
                    ((i as u64) << 32) | j as u32 as u64,
                ));
                let sx = i * CELL + r.range(180, 500);
                let sy = j * CELL + r.range(180, 500);
                let kind = (i + 2 * j).rem_euclid(3) as u8;
                sites.push((sx, sy, kind, self.run_state.visited.contains(&(sx, sy))));
            }
        }
        sites
    }
    pub(super) fn explore(&mut self) -> Result<(), PlayError> {
        if self.period() == 0 {
            return Ok(());
        }
        let hz = self.limits.tick_hz;
        let (hx, hy) = self.hero_pos();
        let now = self.tick;
        // Один знак каждые 12 секунд, цикл из четырёх видов.
        let step = hz.saturating_mul(12);
        if now > 0 && now % step == 0 {
            let i = now / step - 1;
            let mut rng = Rng::new(sub_seed(self.seed, "rune", i as u64));
            let (dx, dy) = cos_sin_32(rng.range(0, 32));
            let d = if self.arena().is_some() { 130 } else { 235 };
            let (x, y) = if let Some((x, y, _)) = self.arena() {
                (x, y)
            } else {
                (hx, hy)
            };
            self.run_state.runes.push((
                x + dx * d / 1000,
                y + dy * d / 1000,
                (i % 4) as u8,
                now.saturating_add(step.saturating_mul(3)),
            ));
        }
        self.run_state.runes.retain(|v| v.3 > now);
        let near = |x: i32, y: i32, r: i64| {
            (x as i64 - hx as i64).pow(2) + (y as i64 - hy as i64).pow(2) <= r * r
        };
        while let Some(i) = self.runes().iter().position(|&(x, y, _, _)| near(x, y, 48)) {
            let (_, _, kind, _) = self.run_state.runes.remove(i);
            self.rune(kind)?;
        }
        if self.arena().is_none() {
            if let Some((x, y, k, _)) = self
                .sites()
                .into_iter()
                .find(|&(x, y, _, used)| !used && near(x, y, 86))
            {
                let ch = self.run_state.channel.get_or_insert((x, y, 0));
                if (ch.0, ch.1) != (x, y) {
                    *ch = (x, y, 0);
                }
                ch.2 += 1;
                if ch.2 < hz {
                    return Ok(());
                }
                self.run_state.visited.insert((x, y));
                match k {
                    0 => {
                        // Источник
                        if let Ok(mut hp) = self.world.get::<&mut Hp>(self.hero) {
                            hp.cur = (hp.cur + self.hero_hp_max / 3).min(self.hero_hp_max);
                        }
                    }
                    1 => self.pending_choices += 1,  // Библиотека
                    _ => self.run_state.chests += 1, // Склеп
                }
                self.notify(5 + k as i32);
            }
        }
        self.run_state.channel = None;
        Ok(())
    }
    pub fn expedition_hud(&self) -> [i32; 9] {
        let hz = self.limits.tick_hz;
        let secs = |n: u32| n.saturating_sub(self.tick).div_ceil(hz) as i32;
        let s = &self.run_state;
        let remaining = self.period() - self.tick.checked_rem(self.period()).unwrap_or(0);
        [
            self.arena().map(|a| a.2 as i32).unwrap_or(-1),
            self.limits.deadline_kills as i32,
            remaining.div_ceil(hz) as i32,
            secs(s.power_until),
            secs(s.hidden_until),
            if s.notice.1 > self.tick {
                s.notice.0
            } else {
                0
            },
            s.channel.map(|v| (100 * v.2 / hz) as i32).unwrap_or(-1),
            self.level
                .checked_sub(1)
                .and_then(|i| self.levels.get(i))
                .map_or(0, |l| l.at as i32),
            s.fraction as i32,
        ]
    }
}
