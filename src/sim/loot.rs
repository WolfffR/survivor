//! Подбор: предметы, сундуки, мины, орбы, опыт.
//!
//! Вынесено из `sim.rs`. Методы остаются частью `impl Battle`:
//! несколько `impl`-блоков для одного типа в одном крейте законны,
//! а дочерний модуль видит приватные поля родителя — поэтому перенос
//! не потребовал ни одного изменения в вызовах.

use hecs::{Entity, World};

use super::*;

impl Battle {
    /// Поднять предметы, до которых герой дошёл.
    ///
    /// Сначала проверяются ВСЕ эффекты, потом применяются: предмет с одним
    /// неизвестным эффектом не должен оставить применённым предыдущий.
    pub(super) fn collect_items(&mut self) -> Result<(), PlayError> {
        let (hx, hy) = self.hero_pos();
        let near: Vec<(Entity, String)> = self
            .world
            .query::<(&Pos, &ItemDrop)>()
            .iter()
            .filter(|(_, (pos, _))| {
                (pos.x - hx).abs() <= self.limits.pickup_radius
                    && (pos.y - hy).abs() <= self.limits.pickup_radius
            })
            .map(|(e, (_, d))| (e, d.key.clone()))
            .collect();
        for (e, key) in near {
            let Some(def) = self.items.get(&key).cloned() else {
                // Предмета нет в контенте — убрать с земли, иначе он висит
                // вечно и не подбирается ни разу.
                self.world.despawn(e).ok();
                self.note(format!("предмет {key} не найден в контенте"));
                continue;
            };
            let have = self.inventory.stacks(&key);
            if have >= def.max_stacks {
                if self.period()>0 {self.world.despawn(e).ok();}
                // Потолок: предмет остаётся лежать, эффект НЕ применяется.
                continue;
            }
            self.inventory.set_stacks(&key, have + 1);
            for ef in &def.effects {
                self.apply(self.hero, ef, &key)?;
            }
            self.world.despawn(e).ok();
            self.note(format!("тик {}: поднят {key} (x{})", self.tick, have + 1));
            self.events.push(Ev::ItemTaken { item: key.clone(), stacks: have + 1 });
        }
        Ok(())
    }

    /// Что герой носит: для экрана и тестов.
    pub fn inventory(&self) -> Vec<(String, u32)> {
        self.inventory.items()
    }

    /// Сколько предметов лежит на земле.
    pub fn drops_on_ground(&self) -> usize {
        self.world.query::<&ItemDrop>().iter().count()
    }

    /// Где лежат неподобранные СУНДУКИ — для рендера.
    ///
    /// Отдельно от `drops_on_ground`: сундук рисуется другим цветом и крупнее
    /// (это награда, её надо видеть), а предметы инвентаря — мелочью.
    pub fn chests_xy(&self) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        for (_e, (pos, _chest)) in self.world.query::<(&Pos, &Chest)>().iter() {
            out.push((pos.x, pos.y));
        }
        out.sort();
        out
    }

    /// Сколько сундуков ещё появится в этом забеге (для проверок).
    pub fn chests_left(&self) -> usize {
        self.chest_ticks.len().saturating_sub(self.chest_next)
    }

    pub(super) fn collect_orbs(&mut self) -> Result<(), PlayError> {
        self.take_orbs(false)
    }

    pub(super) fn take_orbs(&mut self, screen:bool) -> Result<(), PlayError> {
        let (hx, hy) = self.hero_pos();
        let orbs: Vec<(Entity, i32)> = self
            .world
            .query::<(&Xp, &Pos)>()
            .iter()
            .filter(|(_, (_, pos))| {
                if screen {return self.visible(pos.x,pos.y);}
                (pos.x - hx).abs() <= self.limits.pickup_radius
                    && (pos.y - hy).abs() <= self.limits.pickup_radius
            })
            .map(|(e, (xp, _))| (e, xp.value))
            .collect();
        if orbs.is_empty() {
            return Ok(());
        }
        let raw:i64 = orbs.iter().map(|(_, v)| *v as i64).sum();
        let scaled=raw*self.limits.orb_xp_percent as i64+self.run_state.fraction;
        self.run_state.fraction=scaled%100;
        let total=(scaled/100) as i32;
        for (e, _) in &orbs {
            self.world.despawn(*e).ok();
        }
        self.note(format!("тик {}: подбор опыта {total}", self.tick));
        self.events.push(Ev::Pickup { xp: total });
        self.emit_pickup()?;
        // Опыт — прогресс, а не только событие: раньше сумма нигде не жила,
        // и таблица уровней не могла на неё опираться.
        self.gain_xp(total as i64)?;
        Ok(())
    }

    /// Начислить опыт и поднять все ступени, чей порог перекрыт.
    ///
    /// Пороги проверяются в цикле, а не одним `if`: одна крупная орба законно
    /// перекрывает сразу две ступени, и терять вторую нельзя. Эффекты каждой
    /// ступени применяются по порядку объявления — как пассивки класса.
    pub(super) fn gain_xp(&mut self, amount: i64) -> Result<(), PlayError> {
        if amount <= 0 {
            return Ok(());
        }
        // Опыт копится ВСЕГДА, таблица уровней лишь решает, когда он даёт
        // награду. Иначе контент без `levels` терял бы прогресс, а сейв,
        // записанный без таблицы, не смог бы его вернуть.
        self.xp += amount;
        if self.levels.is_empty() {
            return Ok(());
        }
        while let Some(def) = self.levels.get(self.level) {
            if self.xp < def.at {
                break;
            }
            let effects = def.effects.clone();
            self.level += 1;
            let label = format!("level:{}", self.level);
            for ef in &effects {
                self.apply(self.hero, ef, &label)?;
            }
            self.note(format!(
                "тик {}: уровень {}, опыт {}",
                self.tick, self.level, self.xp
            ));
            self.events.push(Ev::LevelUp { level: self.level as u32, xp: self.xp });
            // Каждая ступень — право на выбор. Раньше эффекты ступени
            // применялись молча, и игрок не решал ничего.
            self.pending_choices += 1;
        }
        Ok(())
    }

    /// Выставить сундуки, чей тик наступил, и подобрать те, что рядом.
    ///
    /// Место — на кольце 90..140 вокруг ГЕРОЯ (по Опусу): близко, чтобы игрок
    /// заметил и дошёл, но не под ногами. Направление берётся из отдельного
    /// потока случайности с ключом (сид, "chestpos", номер сундука), поэтому
    /// добавление врагов или выстрелов не сдвигает позиции сундуков.
    pub(super) fn spawn_due_chests(&mut self) {
        // После первого цикла продолжаем выдачу сундуков в исследовании.
        if self.period()>0 && self.chest_next==self.chest_ticks.len() && self.tick%self.period()==0 {
            let period=self.period();
            for t in &mut self.chest_ticks {*t=t.saturating_add(period);}
            self.chest_next=0;
        }
        // Выставить те, чей тик пришёл.
        while self.chest_next < self.chest_ticks.len()
            && self.tick >= self.chest_ticks[self.chest_next]
        {
            let idx = self.chest_next as u64;
            self.chest_next += 1;
            let (hx, hy) = self.hero_pos();
            let mut rng = Rng::new(sub_seed(self.seed, "chestpos", idx));
            // Одно из 32 направлений — таблица, без f64: детерминизм.
            let dir = (rng.next_u64() % 32) as i32;
            // 260..380: ДАЛЬШЕ радиуса подбора (150), иначе сундук подберётся
            // мгновенно и игрок его не увидит. Но и близко: на кадре 1080 виден.
            let radius = 260 + (rng.next_u64() % 121) as i32;
            // cos/sin через целочисленную таблицу на 32 шага, масштаб 1000.
            let (cx, cy) = cos_sin_32(dir);
            let x = hx + radius * cx / 1000;
            let y = hy + radius * cy / 1000;
            // Награда: пять обычных орбов опыта врага.
            self.world.spawn((Pos { x, y }, Chest { xp: 10, born_tick: self.tick }));
            self.note(format!(
                "тик {}: сундук появился в ({x}, {y})",
                self.tick
            ));
            self.events.push(Ev::ItemDropped { item: "base:chest".into() });
        }
        // Подобрать те, до которых дошли. ТОЛЬКО УЖЕ ЛЕЖАВШИЕ: спавн и
        // подбор в одном тике означали, что сундук не проживает НИ ОДНОГО
        // кадра — он появлялся и исчезал внутри `step`, игрок его не видел
        // никогда. Поэтому сундук этого тика помечается и подбирается со
        // СЛЕДУЮЩЕГО.
        let (hx, hy) = self.hero_pos();
        let r = self.limits.pickup_radius;
        let now = self.tick;
        let mut taken: Vec<(Entity, i32)> = Vec::new();
        for (e, (pos, c)) in self.world.query::<(&Pos, &Chest)>().iter() {
            // Возраст: сундук, выставленный на ЭТОМ тике, не подбирается.
            if c.born_tick >= now {
                continue;
            }
            if (pos.x - hx).abs() <= r && (pos.y - hy).abs() <= r {
                taken.push((e, c.xp));
            }
        }
        for (e, xp) in taken {
            self.world.despawn(e).ok();
            if self.period()>0 {self.run_state.chests+=1; continue;}
            self.note(format!("тик {}: сундук открыт, опыт {xp}", self.tick));
            self.events.push(Ev::Pickup { xp });
            // Опыт через штатный путь: уровни и выбор улучшения.
            let _ = self.gain_xp(xp as i64);
        }
    }

    /// Взорвать печати, на которые наступили, и убрать просроченные.
    ///
    /// Взрыв наносит урон ВСЕМ в радиусе: это и есть смысл печати — наказать
    /// плотную группу, а не одного. Порядок обхода сортируется по SpawnId
    /// взрываемого врага, чтобы тот же сид давал тот же бой.
    pub(super) fn detonate_mines(&mut self) {
        if self.world.query::<&Mine>().iter().count() == 0 {
            return;
        }
        let tick = self.tick;
        // Собираем мины, потом решаем — внутри запроса мир менять нельзя.
        let mut mines: Vec<(Entity, i32, i32, i32, i32)> = Vec::new();
        for (e, (pos, m)) in self.world.query::<(&Pos, &Mine)>().iter() {
            mines.push((e, pos.x, pos.y, m.blast, m.damage));
        }
        mines.sort_by_key(|(e, _, _, _, _)| e.to_bits().get());
        for (me, mx, my, blast, damage) in mines {
            let damage=self.damage(damage);
            // Просрочена — убрать.
            let (arm_at, die_at) = match self.world.get::<&Mine>(me) {
                Ok(m) => (m.arm_at, m.die_at),
                Err(_) => continue,
            };
            if tick >= die_at {
                self.world.despawn(me).ok();
                continue;
            }
            if tick < arm_at {
                continue;
            }
            // Есть ли враг в радиусе взведения? Радиус взведения — малый.
            let r2 = 20i128 * 20i128;
            let mut trigger = false;
            for (_e, (pos, hp)) in self.world.query::<(&Pos, &Hp)>().iter() {
                if self.is_hero_entity(_e) || hp.cur <= 0 {
                    continue;
                }
                let dx = (pos.x - mx) as i128;
                let dy = (pos.y - my) as i128;
                if dx * dx + dy * dy <= r2 {
                    trigger = true;
                    break;
                }
            }
            if !trigger {
                continue;
            }
            // Взрыв: урон всем в радиусе blast.
            self.flash((mx,my),blast);
            let b2 = (blast as i128) * (blast as i128);
            let mut hits = 0;
            let mut victims: Vec<Entity> = Vec::new();
            for (e, (pos, hp)) in self.world.query::<(&Pos, &Hp)>().iter() {
                if self.is_hero_entity(e) || hp.cur <= 0 {
                    continue;
                }
                let dx = (pos.x - mx) as i128;
                let dy = (pos.y - my) as i128;
                if dx * dx + dy * dy <= b2 {
                    victims.push(e);
                }
            }
            victims.sort_by_key(|e| e.to_bits().get());
            for e in victims {
                if let Ok(mut hp) = self.world.get::<&mut Hp>(e) {
                    hp.cur -= damage;
                    hits += 1;
                }
            }
            self.world.despawn(me).ok();
            self.note(format!(
                "тик {tick}: печать взорвалась, урон {damage} по {hits} врагам"
            ));
        }
    }

    pub(super) fn emit_pickup(&mut self) -> Result<(), PlayError> {
        let Some(target) = self.nearest_living() else { return Ok(()) };
        let listeners: Vec<(String, Vec<EffectSpec>)> = self
            .spells
            .iter()
            .filter(|s| matches!(s.spell.trigger, Trigger::Pickup))
            .map(|s| (s.spell.key.clone(), s.spell.effects.clone()))
            .collect();
        for (key, effects) in listeners {
            for ef in &effects {
                self.apply(target, ef, &key)?;
            }
        }
        Ok(())
    }

    pub(super) fn apply(&mut self, target: Entity, ef: &EffectSpec, spell: &str) -> Result<(), PlayError> {
        let kind = ef.kind.clone();
        let f = *self.effects.get(kind.as_str()).ok_or_else(|| PlayError {
            detail: format!("нет обработчика эффекта {kind}"),
            key: spell.into(),
        })?;
        f(self, target, ef, spell);
        Ok(())
    }

    pub(super) fn reap(&mut self) -> Result<(), PlayError> {
        let dead: Vec<(Entity, String, i32, i32)> = self
            .world
            .query::<(&Tag, &Hp, &Pos)>()
            .iter()
            .filter(|(_, (_, hp, _))| hp.cur <= 0)
            .map(|(e, (tag, _, pos))| (e, tag.key.clone(), pos.x, pos.y))
            .collect();
        for (e, key, x, y) in dead {
            // Опыт — данные врага: один слизень и один босс не могут давать
            // поровну. Нет поля в контенте — 1, как было.
            let xp_value = self
                .enemies
                .get(&key)
                .map(|d| d.xp)
                .unwrap_or(1);
            if sub_seed(self.seed,"orb",self.run_state.kills)%100 < self.limits.orb_chance as u64 {
                self.world.spawn((Pos { x, y }, Xp { value: xp_value }));
            }
            // Номер убийства растёт ВСЕГДА, даже если дропа нет: иначе
            // следующий враг с дропом получит чужой номер и сид поедет.
            let kill_no = self.run_state.kills;
            self.run_state.kills += 1;
            let drop_def = self.enemies.get(&key).and_then(|d| d.drop.clone());
            match crate::items::enemy_drop(drop_def.as_ref(), &self.loot_tables, self.seed, kill_no) {
                Ok(Some(item)) => {
                    if self.period()==0 || self.items.get(&item).is_some_and(|d|self.inventory.stacks(&item)<d.max_stacks) {
                    self.world.spawn((Pos { x, y }, ItemDrop { key: item.clone() }));
                    self.note(format!("тик {}: выпал предмет {item}", self.tick));
                    self.events.push(Ev::ItemDropped { item });
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    // Битый контент не должен ронять бой: сообщаем и живём.
                    self.note(format!("тик {}: дроп не считан: {e}", self.tick));
                }
            }
            self.world.despawn(e).ok();
            self.note(format!("тик {}: убит {key}", self.tick));
            self.events.push(Ev::Kill { enemy: key });
        }
        Ok(())
    }

    /// Восстановить опыт и номер ступени из сейва.
    pub(super) fn set_progress(&mut self, xp: i64, level: u32) -> Result<(), PlayError> {
        // Ступень выше таблицы — сейв от контента, где уровней было больше.
        // Молча обрезать нельзя: игрок потеряет уже полученные награды.
        if level as usize > self.levels.len() {
            return Err(PlayError {
                detail: format!(
                    "в сейве уровень {level}, а ступеней в контенте {}",
                    self.levels.len()
                ),
                key: "save.level".into(),
            });
        }
        self.xp = xp;
        self.level = level as usize;
        Ok(())
    }
}
