//! Волны: расписание, спавн, выбор улучшения.
//!
//! Вынесено из `sim.rs`. Методы остаются частью `impl Battle`:
//! несколько `impl`-блоков для одного типа в одном крейте законны,
//! а дочерний модуль видит приватные поля родителя — поэтому перенос
//! не потребовал ни одного изменения в вызовах.

use hecs::{Entity, World};

use super::*;

impl Battle {
    /// Поставить в бой очередную порцию каждой волны, чей тик наступил.
    ///
    /// Порция `k` волны выходит на тике `at + k * every`. Номер выведшейся
    /// порции хранится в `fired`: без него условие `tick >= at` истинно на
    /// каждом следующем тике, и один залп превращается в бесконечный поток —
    /// тест ловит это как «4 вместо 2» на повторном шаге.
    ///
    /// Тик растёт строго на 1 за шаг, `every > 0`, поэтому два порции одной
    /// волны на одном тике невозможны и «догон пачкой» не нужен: одна порция
    /// за тик. Пауза тик не двигает — значит и бюджет волны она не съедает.
    pub(super) fn spawn_due_waves(&mut self) -> Result<(), PlayError> {
        let mut due: Vec<usize> = Vec::new();
        for (i, w) in self.waves.iter().enumerate() {
            let Some(at) = w.at else { continue };
            let fired = self.fired.get(i).copied().unwrap_or(0);
            if w.deadline || w.repeat {
                if w.deadline == self.arena().is_some() && self.tick >= at
                    && (self.tick-at)%w.every.unwrap()==0 && self.spawn_queue.is_empty()
                    && self.living_count()<self.limits.max_alive as usize {
                    due.push(i);
                }
                continue;
            }
            if self.arena().is_some() || fired >= w.bursts {
                continue;
            }
            let every = w.every.unwrap_or(0) as u64;
            if self.tick as u64 >= at as u64 + (fired as u64) * every {
                due.push(i);
            }
        }
        for index in due {
            let k = self.fired[index];
            self.fired[index] = k + 1;
            // Не влезла — остаток (или вся порция) уже в `spawn_queue`;
            // `fired` всё равно растёт: волна идёт по расписанию, отстаёт
            // только ФИЗИЧЕСКИЙ выход врагов на арену.
            self.spawn_wave_burst(index, k)?;
        }
        Ok(())
    }

    /// Одна порция спавна волны. Свой поток случайности на (волна, порция):
    /// иначе порции одного потока вставали бы в одинаковые точки, а число
    /// выстрелов сдвигало бы раскладку следующих волн.
    ///
    /// Возвращает `true`, если порция вышла целиком. Не влезла в пул — остаток
    /// уходит в `spawn_queue` и будет доспан позже, когда освободятся слоты.
    /// Раньше здесь был `Err`, и волна, которая просит больше `max_alive`,
    /// навсегда останавливала забег (на живом контенте — тик 3135).
    pub(super) fn spawn_wave_burst(&mut self, index: usize, burst: u32) -> Result<bool, PlayError> {
        self.spawn_wave_burst_from(index, burst, 0)
    }

    /// Доспавн порции с уже вышедшего номера врага.
    ///
    /// `start_n` — сколько врагов этой порции уже вышло. Поток случайности
    /// проматывается заново от нуля до `start_n`, поэтому точка каждого
    /// следующего врага та же, что была бы при непрерывном спавне: отложенный
    /// спавн не сдвигает раскладку.
    pub(super) fn spawn_wave_burst_from(
        &mut self,
        index: usize,
        burst: u32,
        start_n: u32,
    ) -> Result<bool, PlayError> {
        let wave = self.waves.get(index).cloned().ok_or_else(|| PlayError {
            detail: "нет волны".into(),
            key: index.to_string(),
        })?;
        let mut n = 0u32;
        let stream = (index as u64) * 1_000_000 + burst as u64;
        let mut spawn_rng = Rng::new(sub_seed(self.seed, "spawn", stream));
        // Сколько слотов осталось до предела пула. Считается ОДИН раз на порцию:
        // живые до неё не меняются, пока она спавнит.
        let mut room = (self.limits.max_alive as usize)
            .saturating_sub(self.living_count());
        let (hx, hy) = self.hero_pos();
        for spawn in &wave.spawns {
            let def = self.enemies.get(&spawn.enemy).cloned().ok_or_else(|| PlayError {
                detail: "битая ссылка на врага".into(),
                key: spawn.enemy.clone(),
            })?;
            let on_hit = def.on_hit.as_ref().and_then(|k| {
                self.named.get(k).cloned().map(|spec| OnHit { key: k.clone(), spec })
            });
            for _ in 0..spawn.count {
                // Сид не задан — фиксированная раскладка (удобно для тестов и отладки).
                // Сид задан — позиция из потока спавна: одинаковый сид даёт одинаковые
                // точки, разные сиды — разные.
                let pos = if self.seed == 0 && self.look.debug_spawn_x != 0 {
                    // Детерминированная точка из ДАННЫХ: так тесты контакта
                    // ставят врага ровно там, где им нужно. Игра это не задаёт.
                    Pos { x: self.look.debug_spawn_x, y: (n as i32) * 5_000 }
                } else if self.seed == 0 {
                    // Без сида, но и без отладочной точки — кольцо вокруг
                    // героя, угол детерминированный. Раньше здесь стояла
                    // зашитая x=80_000: враги существовали, шли к герою и
                    // были за кадром всё время («враг только 1»).
                    let radius = if self.limits.spawn_outer > self.limits.spawn_inner {
                        self.limits.spawn_inner
                            + (n as i32 % 32) * (self.limits.spawn_outer - self.limits.spawn_inner) / 32
                    } else {
                        self.limits.spawn_inner
                    };
                    let a = (n as f32) * 0.618_f32;
                    Pos {
                        x: hx + (radius as f32 * a.cos()) as i32,
                        y: hy + (radius as f32 * a.sin()) as i32,
                    }
                } else {
                    let angle =
                        spawn_rng.range(0, 3600) as f32 * 0.1 * std::f32::consts::PI / 180.0;
                    let radius = if self.limits.spawn_outer > self.limits.spawn_inner {
                        spawn_rng.range(self.limits.spawn_inner, self.limits.spawn_outer)
                    } else {
                        self.limits.spawn_inner
                    };
                    // Номер врага не должен влиять на радиус — иначе последние
                    // враги уезжают внутрь кольца. Разносим их углом, а радиус
                    // оставляем в пределах кольца как выбрал сид.
                    let drift = (n as f32) * 0.618_f32;
                    let a = angle + drift;
                    // КОЛЬЦО ВОКРУГ ГЕРОЯ, а не вокруг мирового нуля. Пока
                    // центр был в нуле, убегающий герой оставлял позади всю
                    // арену: замер — стоя на месте 77 убийств, убегая 4, а
                    // ближайший враг в 18151 единице за кадром.
                    Pos {
                        x: hx + (radius as f32 * a.cos()) as i32,
                        y: hy + (radius as f32 * a.sin()) as i32,
                    }
                };
                n += 1;
                // Проматываем уже вышедших: их точка не нужна, но поток
                // случайности обязан идти тем же путём, иначе отложенный
                // спавн сдвинул бы раскладку.
                if n <= start_n {
                    continue;
                }
                if room == 0 {
                    if wave.repeat || wave.deadline {return Ok(false);}
                    // Пул полон. Остаток порции — в очередь, а не в ошибку.
                    self.spawn_queue.push_back((index, burst, n - 1));
                    return Ok(false);
                }
                room -= 1;
                let hp = Hp { cur: if wave.deadline {
                    let cycle=self.tick/self.period().max(1);
                    def.hp.saturating_mul(3+cycle.min(8) as i32)/3
                } else {def.hp} };
                let mv = Move { base: def.speed, mul_milli: 1000, until: 0 };
                let tag = Tag { key: def.key.clone(), radius: def.radius.unwrap_or(self.look.enemy_radius) };
                let touch = Touch {
                    damage: def.damage,
                    every: def.contact_every.max(1),
                    ready: 0,
                };
                let from = From { x: pos.x, y: pos.y };
                let mind = Mind { brain: def.brain };
                // SpawnId — детерминированный номер: контакт выбирает
                // атакующего по нему, а не по порядку обхода hecs.
                let sid = SpawnId(self.spawned_so_far);
                if let Some(hit) = on_hit.clone() {
                    self.world.spawn((pos, hp, mv, tag, touch, from, mind, sid, hit));
                } else {
                    self.world.spawn((pos, hp, mv, tag, touch, from, mind, sid));
                }
                self.spawned_so_far += 1;
                self.note(format!("волна {}: спавн {}", wave.key, def.key));
                self.events.push(Ev::Spawn {
                    wave: wave.key.clone(),
                    enemy: def.key.clone(),
                });
            }
        }
        Ok(true)
    }

    /// Доспавнить отложенные порции, пока есть место.
    ///
    /// Зовётся в начале тика: слоты освободил `reap` прошлого тика. Очередь
    /// обходится с головы, поэтому волны выходят в том порядке, в каком
    /// объявлены, и голодная первая волна не обгоняется поздними.
    pub(super) fn drain_spawn_queue(&mut self) -> Result<(), PlayError> {
        while let Some(&(index, burst, start_n)) = self.spawn_queue.front() {
            if self.living_count() >= self.limits.max_alive as usize {
                break;
            }
            self.spawn_queue.pop_front();
            // Не вышла целиком — снова в голову, чтобы не потерять остаток.
            if !self.spawn_wave_burst_from(index, burst, start_n)? {
                break;
            }
        }
        Ok(())
    }

    /// Предложение улучшения по ТАЙМЕРУ.
    ///
    /// Отдельно от `check_clear`: там выбор привязан к пустому полю, а при
    /// непрерывных волнах поле не пустеет никогда — меню не открывалось
    /// вовсе (проверено примером choice_check: «не открылось за 200 тиков»).
    /// Выбор по опыту. Таймер здесь НЕ второй источник: при непустой таблице
    /// ступеней выбор приходит только за опыт, иначе игрок получал бы две
    /// независимые прокачки (одну за убийства, другую за время).
    pub(super) fn check_choice_from_xp(&mut self) {
        if self.pending || self.done || self.upgrades.is_empty() {
            return;
        }
        if self.run_state.chests>0 {
            self.run_state.chests-=1;
            self.run_state.chest_menu=true;
            self.offer(vec!["chest:heart".into(),"chest:fang".into(),"chest:star".into()]);
            return;
        }
        if self.pending_choices == 0 {
            return;
        }
        self.pending_choices -= 1;
        self.open_choice();
    }

    /// Отладочный режим: выбор по таймеру. В обычном забеге не работает,
    /// когда есть таблица ступеней — иначе он спорил бы с прокачкой за опыт.
    pub(super) fn check_choice_timer(&mut self) {
        let every = self.limits.choice_every;
        if every == 0 || self.pending || self.done || self.upgrades.is_empty() {
            return;
        }
        if !self.levels.is_empty() {
            return;
        }
        if self.tick % every != 0 {
            return;
        }
        self.open_choice();
    }

    pub(super) fn check_clear(&mut self) -> Result<(), PlayError> {
        if self.pending || self.done {
            return Ok(());
        }
        if self.period()>0 { return Ok(()); }
        if self.uses_time_waves() {
            return self.check_time_done();
        }
        // Поле «чисто» — это отсутствие ВРАГОВ. Орбы опыта не держат бой:
        // орба лежит там, где умер враг, а радиус подбора может быть меньше
        // кольца спавна (так и есть в content/v1) — тогда одна недосягаемая
        // орба навсегда запрещала и победу, и следующую волну, и бой висел
        // без событий. Опыт — награда, а не условие продвижения.
        if self.living_count() > 0 {
            return Ok(());
        }
        if self.wave_index + 1 >= self.waves.len() {
            self.done = true;
            self.note("бой окончен".into());
            self.events.push(Ev::Done);
            return Ok(());
        }
        // Выбор открывается один раз за бой (`chose`) — прежнее поведение,
        // либо после каждой зачищенной волны при `limits.choice_per_wave`.
        // Если выбирать нечего — пул улучшений пуст, — предложение не
        // открывается вовсе, и бой обязан ехать дальше: иначе он молча стоит
        // на первой волне вечно.
        // Выбор при пустом поле — третий, независимый источник. При
        // прокачке за опыт он лишний: игрок получал бы меню после каждой
        // волны, сколько бы ни убил. Оставляем только для контента без
        // ступеней (отладочные фикстуры, старые моды).
        if (self.levels.is_empty() || self.limits.choice_per_wave)
            && self.can_choose()
            && !self.upgrades.is_empty()
        {
            self.open_choice();
            return Ok(());
        }
        self.advance()
    }

    /// Открывать ли выбор сейчас. Режим задаёт контент: один раз за бой
    /// (жанр так не играет, но так жили все прежние фикстуры) или после
    /// каждой зачищенной волны.
    ///
    /// От повторного открытия на ТОЙ ЖЕ волне защищает `pending`: пока
    /// предложение не выбрано, `check_clear` выходит сразу. Отдельная отметка
    /// «волна, на которой выбирали» была написана и удалена — она оказалась
    /// недостижимой: между выбором и следующей зачисткой волна всегда
    /// сменяется (advance спавнит, поле перестаёт быть пустым). Мёртвой копии
    /// защиты в проекте не оставляем.
    pub(super) fn can_choose(&self) -> bool {
        if !self.limits.choice_per_wave {
            return !self.chose;
        }
        // На расписании «волна» не одна ступень, а кривая: паузы между
        // порциями. Пауза опознаётся числом уже вышедших врагов — после
        // выбора на этой паузе повторно не предлагаем, а новая пауза
        // (враг вышел, убит) получит своё число и своё меню.
        self.offered_at_spawned != Some(self.spawned_so_far)
    }

    pub(super) fn advance(&mut self) -> Result<(), PlayError> {
        self.wave_index += 1;
        if let Some(n) = self.fired.get_mut(self.wave_index) {
            *n = 1;
        }
        self.spawn_wave_burst(self.wave_index, 0).map(|_| ())
    }

    /// Все ли порции всех волн уже вышли. Победа на расписании — это не «волна
    /// начала приходить», а «поток волны закончился»: иначе бой объявляется
    /// выигранным на первой порции из пяти.
    pub(super) fn all_bursts_done(&self) -> bool {
        self.waves
            .iter()
            .enumerate()
            .all(|(i, w)| self.fired.get(i).copied().unwrap_or(0) >= w.bursts)
    }

    /// Хотя бы одна волна задана временем — значит бой идёт по расписанию, не по зачистке.
    pub(super) fn uses_time_waves(&self) -> bool {
        self.waves.iter().any(|w| w.at.is_some())
    }

    pub(super) fn check_time_done(&mut self) -> Result<(), PlayError> {
        let all_spawned = self.all_bursts_done();
        // Тот же критерий, что и в бою по зачистке: враги держат бой, орбы нет.
        if self.living_count() > 0 {
            return Ok(());
        }
        // Поле чисто. Если все волны уже вышли — победа. Если ещё есть впереди —
        // это пауза между волнами, и по правилам жанра здесь открывается выбор улучшения.
        if all_spawned {
            self.done = true;
            self.note("бой окончен".into());
            self.events.push(Ev::Done);
            return Ok(());
        }
        // Пауза между порциями — тоже «между волнами»: при включённом правиле
        // здесь открывается выбор. При прокачке за опыт этот источник
        // выключаем: иначе игрок получает меню за время, а не за убийства.
        if (self.levels.is_empty() || self.limits.choice_per_wave)
            && !self.upgrades.is_empty()
            && self.can_choose()
        {
            self.open_choice();
        }
        Ok(())
    }

    /// Открыть предложение улучшений: N из пула, выбор по сиду забега.
    ///
    /// Пул сортируется по ключу — порядок обхода HashMap не должен влиять
    /// на результат. Поток случайности свой, с меткой "choice" и номером
    /// предложения: лишний бросок на спавн не сдвинет улучшения.
    /// Выбранные ключи сохраняются в `offered`: повторный запрос из UI
    /// читает то же предложение, а не разыгрывает новое.
    pub(super) fn open_choice(&mut self) {
        let mut pool: Vec<String> = self.upgrades.keys().cloned().collect();
        pool.sort();
        pool.retain(|key|self.granted(key).is_none_or(|s| self.rank(s)<7));
        if self.period()>0 {
            let projectile=self.spells.iter().any(|l|l.spell.projectile.is_some());
            pool.retain(|key|self.upgrades[key].effects.iter().all(|e|match e.kind.as_str(){
                "add_shots"=>projectile && self.extra_shots<8,
                "add_radius"=>projectile && self.look.shot_radius<80,
                "add_interval"=>self.interval_bonus> -30,
                _=>true,
            }));
        }
        if pool.is_empty() {
            return;
        }
        let want = (self.limits.choice_count as usize).min(pool.len());
        let mut rng = Rng::new(sub_seed(self.seed, "choice", self.choice_index as u64));
        // Частичное перемешивание Фишера—Йетса: нужны только первые `want`.
        for i in 0..want {
            let j = i + (rng.next_u64() % (pool.len() - i) as u64) as usize;
            pool.swap(i, j);
        }
        // Одна позиция для уже изученной школы, чтобы было реально дойти до VII.
        if self.period()>0 {
            let known:Vec<_>=pool.iter().enumerate().filter(|(_,key)|self.granted(key).is_some_and(|s|self.rank(s)>0)).map(|(i,_)|i).collect();
            if !known.is_empty() {
                pool.swap(0,known[rng.next_u64() as usize%known.len()]);
            }
            if want>=2 {
                if let Some(i)=pool.iter().enumerate().skip(1).find(|(_,key)|self.granted(key).is_some_and(|s|self.rank(s)==0)).map(|v|v.0) {
                    pool.swap(1,i);
                }
            }
        }
        self.offer(pool.into_iter().take(want).collect());
    }

    pub(super) fn offer(&mut self, options:Vec<String>) {

        self.pending = true;
        self.offered = options.clone();
        self.choice_index += 1;
        self.note(format!("выбор: {}", options.join(", ")));
        self.offered_at_spawned = Some(self.spawned_so_far);
        self.events.push(Ev::Choice { options });
    }

    /// Записать строку в журнал боя с соблюдением потолка `LOG_CAP`.
    ///
    /// Единая точка записи: 16 мест в файле писали в `self.log` напрямую, и
    /// любой пропущенный `push` вернул бы неограниченный рост памяти.
    pub(super) fn note(&mut self, line: String) {
        self.log.push(line);
        // Чистим пачкой: сдвиг вектора на каждый push стоил бы дороже
        // самой записи, а лишние 256 строк памяти не значат ничего.
        if self.log.len() > LOG_CAP * 2 {
            let drop = self.log.len() - LOG_CAP;
            self.log.drain(0..drop);
        }
    }
}
