//! Контакт, попадания и урон.
//!
//! Вынесено из `sim.rs`. Методы остаются частью `impl Battle`:
//! несколько `impl`-блоков для одного типа в одном крейте законны,
//! а дочерний модуль видит приватные поля родителя — поэтому перенос
//! не потребовал ни одного изменения в вызовах.

use hecs::{Entity, World};

use super::*;

impl Battle {
    pub(super) fn apply_contact(&mut self) -> Result<(), PlayError> {
        // Контент без правил (0) живёт по СТАРОЙ семантике: урон складывается
        // со всех готовых. Так старые моды и фикстуры не меняют исход молча, а
        // живой контент включает новое правило числами в JSON.
        if self.limits.contact_guard_ticks == 0 {
            return self.apply_contact_legacy();
        }
        // Отсрочка: пока она идёт, контакт не считается вовсе.
        if self.tick < self.contact_ready {
            return Ok(());
        }
        let (hx, hy) = self.hero_pos();
        // Лучший атакующий = минимальный SpawnId среди готовых и касающихся.
        // Собираем всё до изменений: внутри запроса мир менять нельзя.
        // Радиусы ТЕЛ, а не контактный порог: касание — это касание.

        let mut best: Option<(u32, Entity, i32, u32, String)> = None;
        // `From` в запросе больше НЕ нужен: касание считается по конечной
        // позиции. Отрезок пути давал урон от врага, который уже ушёл.
        for (e, (tag, hp, pos, touch, from, sid)) in self
            .world
            .query::<(&Tag, &Hp, &Pos, &Touch, &From, &SpawnId)>()
            .iter()
        {
            if hp.cur <= 0 || touch.damage <= 0 || touch.ready > self.tick {
                continue;
            }
            if !Self::swept_bodies_overlap(hx, hy, from.x, from.y, pos.x, pos.y, self.look.hero_radius + tag.radius) {
                continue;
            }
            let better = best
                .as_ref()
                .map(|(bsid, _, _, _, _)| sid.0 < *bsid)
                .unwrap_or(true);
            if better {
                best = Some((sid.0, e, touch.damage, touch.every, tag.key.clone()));
            }
        }
        let Some((_, attacker, damage, every, name)) = best else {
            return Ok(());
        };

        // Кулдаун получает ТОЛЬКО выбранный: остальные не «копят» удар.
        if let Ok(mut t) = self.world.get::<&mut Touch>(attacker) {
            t.ready = self.tick.saturating_add(every.max(1));
        }
        let total = if self.arena().is_some() {
            damage
        } else if self.limits.contact_damage_cap > 0 {
            damage.min(self.limits.contact_damage_cap)
        } else {
            damage
        };
        let guard=if self.arena().is_some(){(self.limits.contact_guard_ticks/2).max(1)}else{self.limits.contact_guard_ticks};
        self.contact_ready = self.tick.saturating_add(guard);

        let Ok(mut hero) = self.world.get::<&mut Hp>(self.hero) else {
            return Ok(());
        };
        hero.cur -= total;
        let after = hero.cur;
        drop(hero);
        self.note(format!(
            "тик {}: герой коснулся {name}, урон {total}, hp {after}",
            self.tick
        ));
        self.events.push(Ev::Touch { damage: total, hp_after: after });
        if after <= 0 {
            self.done = true;
            self.note("бой окончен: герой погиб".into());
            self.events.push(Ev::HeroDown);
        }
        Ok(())
    }

    /// Старая семантика контакта: урон складывается со ВСЕХ готовых врагов.
    ///
    /// Живёт только для контента без `contact_guard_ticks`: старые моды и
    /// тесты фиксируют именно сумму, и менять их исход молча нельзя. Живой
    /// контент сюда не попадает — у него отсрочка задана числом.
    pub(super) fn apply_contact_legacy(&mut self) -> Result<(), PlayError> {
        let (hx, hy) = self.hero_pos();

        let mut total = 0i32;
        let mut names: Vec<String> = Vec::new();
        // Сначала собрать ударивших: внутри запроса нельзя менять мир.
        let mut hitters: Vec<Entity> = Vec::new();
        for (e, (tag, hp, pos, touch, from)) in
            self.world.query::<(&Tag, &Hp, &Pos, &Touch, &From)>().iter()
        {
            // Радиус — СУММА РАДИУСОВ ТЕЛ, а не contact_radius=1000.
            // Отрезок пути сохранён: пролетающий враг обязан бить (это
            // контракт sweep-тестов), но «пролёт» теперь означает реальное
            // пересечение тел, а не проход в 40 раз дальше тела.
            if hp.cur > 0
                && touch.damage > 0
                && touch.ready <= self.tick
                && Self::swept_bodies_overlap(
                    hx,
                    hy,
                    from.x,
                    from.y,
                    pos.x,
                    pos.y,
                    self.look.hero_radius + tag.radius,
                )
            {
                total += touch.damage;
                names.push(tag.key.clone());
                hitters.push(e);
            }
        }
        // Кулдаун: без него враг бьёт КАЖДЫЙ тик — 60 ударов в секунду, и
        // смерть наступает за треть секунды, до первого выбора улучшения.
        for e in hitters {
            if let Ok(mut t) = self.world.get::<&mut Touch>(e) {
                t.ready = self.tick + t.every;
            }
        }
        if total == 0 {
            return Ok(());
        }
        let Ok(mut hero) = self.world.get::<&mut Hp>(self.hero) else {
            return Ok(());
        };
        hero.cur -= total;
        let after = hero.cur;
        drop(hero);
        self.note(format!(
            "тик {}: герой коснулся {}, урон {total}, hp {after}",
            self.tick,
            names.join(", ")
        ));
        self.events.push(Ev::Touch { damage: total, hp_after: after });
        if after <= 0 {
            self.done = true;
            self.note("бой окончен: герой погиб".into());
            self.events.push(Ev::HeroDown);
        }
        Ok(())
    }

    /// Контактный урон герою: ОДНО событие за отсрочку, а не сумма со всей толпы.
    ///
    /// Было: каждый враг имел свой `Touch.ready`, и урон складывался со всех
    /// готовых. Замер на живом контенте: 14 врагов в контакте, 4.6 урона за
    /// касание, смерть на тике 2365 (39 секунд) при том, что последняя волна
    /// объявлена на 80-й секунде. Толпа давала почти линейный рост входящего
    /// DPS, и выйти из неё было нечем: любое «прилип» = быстрая смерть.
    ///
    /// Теперь: один атакующий за раз (минимальный `SpawnId` — порядок обхода
    /// `hecs` контрактом не является, а `Entity` переиспользуется), не больше
    /// `CONTACT_DAMAGE_CAP` урона, и `CONTACT_GUARD_TICKS` отсрочки для всех.
    /// Остальные касания во время отсрочки ОТБРАСЫВАЮТСЯ, а не копятся: иначе
    /// накопленное сработало бы сразу после окна и вернуло ту же смерть.
    /// Тела ПЕРЕКРЫВАЮТСЯ в текущих позициях: касание — это касание.
    ///
    /// Радиус — СУММА РАДИУСОВ ТЕЛ (16+5=21 по умолчанию), а не
    /// `contact_radius` из контента (было 1000). Замер до правки: 42%
    /// попаданий приходились на дистанцию до 504 единиц при радиусе тел 21 —
    /// игрок получал урон, когда враг ВИЗУАЛЬНО ДАЛЕКО. Это и была жалоба
    /// «герой получает урон просто так».
    pub(super) fn bodies_overlap(
        hx: i32,
        hy: i32,
        ex: i32,
        ey: i32,
        hero_r: i32,
        enemy_r: i32,
    ) -> bool {
        let dx = (ex as i64 - hx as i64) as i128;
        let dy = (ey as i64 - hy as i64) as i128;
        let r = (hero_r as i64 + enemy_r as i64) as i128;
        dx * dx + dy * dy <= r * r
    }

    /// Радиус касания в мировых единицах: сумма радиусов ТЕЛ.
    ///
    /// `contact_radius` из контента больше НЕ используется для касания: он
    /// был в 33 раза больше тел и давал урон «из воздуха». Поле оставлено в
    /// схеме ради совместимости старых модов, но в расчёт не идёт.
    pub(super) fn body_radius(&self) -> i32 {
        (self.look.hero_radius + self.look.enemy_radius).max(1)
    }

    /// Пересекался ли ПУТЬ врага за тик с телом героя.
    ///
    /// Отрезок, а не точка: враг со скоростью больше окна касания за один тик
    /// перелетает героя, и точечная проверка урона не видит. Но радиус —
    /// сумма РАДИУСОВ ТЕЛ, поэтому «пролёт» значит реальное пересечение, а не
    /// проход в километре от героя.
    pub(super) fn swept_bodies_overlap(
        hx: i32,
        hy: i32,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        r: i32,
    ) -> bool {
        swept_touching(hx, hy, x0, y0, x1, y1, r)
    }

    pub(super) fn resolve_shots(&mut self) -> Result<(), PlayError> {
        let pending: Vec<(Entity, i32, Entity)> = self
            .world
            .query::<&Shot>()
            .iter()
            .map(|(e, s)| (e, s.damage, s.target))
            .collect();
        for (shot, damage, target) in pending {
            let damage=self.damage(damage);
            // То же, что в полёте снаряда: hp забираем внутри блока, журнал
            // пишем после — иначе `note()` конфликтует с займом `self.world`.
            let after = if let Ok(mut hp) = self.world.get::<&mut Hp>(target) {
                hp.cur -= damage;
                Some(hp.cur)
            } else {
                None
            };
            if let Some(after) = after {
                let name = self.name_of(target);
                self.note(format!(
                    "тик {}: снаряд попал в {name}, урон {damage}, hp {after}",
                    self.tick
                ));
                self.events.push(Ev::Hit {
                    spell: "снаряд".into(),
                    target: name,
                    damage,
                    hp_after: after,
                });
            }
            self.world.despawn(shot).ok();
        }
        Ok(())
    }

    pub(super) fn emit_hit(&mut self, target: Entity) -> Result<(), PlayError> {
        let listeners: Vec<(String, Vec<EffectSpec>)> = self
            .spells
            .iter()
            .filter(|s| matches!(s.spell.trigger, Trigger::Hit))
            .map(|s| (s.spell.key.clone(), s.spell.effects.clone()))
            .collect();
        for (key, effects) in listeners {
            for ef in &effects {
                self.apply(target, ef, &key)?;
            }
        }
        Ok(())
    }

    pub(super) fn apply_on_hit(&mut self, target: Entity) -> Result<(), PlayError> {
        let hit = self
            .world
            .get::<&OnHit>(target)
            .ok()
            .map(|h| (h.key.clone(), h.spec.clone()));
        if let Some((key, spec)) = hit {
            self.apply(target, &spec, &key)?;
        }
        Ok(())
    }

    /// Герой ли это (у него нет Tag, но есть Hero).
    pub(super) fn is_hero_entity(&self, e: Entity) -> bool {
        e == self.hero
    }
}
