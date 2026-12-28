//! Ввод и пауза: что приходит снаружи.
//!
//! Вынесено из `sim.rs`. Методы остаются частью `impl Battle`:
//! несколько `impl`-блоков для одного типа в одном крейте законны,
//! а дочерний модуль видит приватные поля родителя — поэтому перенос
//! не потребовал ни одного изменения в вызовах.

use hecs::{Entity, World};

use super::*;

impl Battle {
    pub fn set_move(&mut self, dx: i32, dy: i32) -> Result<(), PlayError> {
        if !(-1..=1).contains(&dx) || !(-1..=1).contains(&dy) {
            return Err(PlayError {
                detail: "направление должно быть -1, 0 или 1".into(),
                key: format!("{dx},{dy}"),
            });
        }
        if self.input_blocked {
            return Err(PlayError {
                detail: "ввод заблокирован".into(),
                key: format!("{dx},{dy}"),
            });
        }
        self.hero_dir = (dx, dy);
        Ok(())
    }

    /// Поставить сим на паузу или снять. На паузе тик не идёт и не копится:
    /// после возобновления бой продолжается с того же тика, а не догоняет
    /// пропущенные. Флаг блока ввода пауза не трогает — они независимы.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Заблокировать ввод, не останавливая бой: так экран меню или мини-игра
    /// забирают касания, а волна продолжается.
    pub fn set_input_blocked(&mut self, blocked: bool) {
        self.input_blocked = blocked;
    }

    pub fn input_blocked(&self) -> bool {
        self.input_blocked
    }

    /// Окно ушло в фон. Зажатый стик сбрасывается — иначе герой идёт сам
    /// без пальца, — и ввод блокируется до `focus_gained`.
    pub fn focus_lost(&mut self) {
        self.input_blocked = true;
        self.hero_dir = (0, 0);
    }

    /// Окно вернулось: ввод снова принимается. Направление не восстанавливается —
    /// палец за это время отпустили, и стик должен быть в нуле.
    pub fn focus_gained(&mut self) {
        self.input_blocked = false;
    }

    pub(super) fn move_hero(&mut self) {
        let (dx, dy) = self.hero_dir;
        if dx == 0 && dy == 0 {
            return;
        }
        let (sx, sy) = step_components(dx, dy, self.hero_speed);
        let arena = self.arena();
        let Ok(mut pos) = self.world.get::<&mut Pos>(self.hero) else {
            return;
        };
        pos.x += sx;
        pos.y += sy;
        if let Some((x,y,_))=arena {
            let r=self.limits.arena_radius;
            pos.x=pos.x.clamp(x-r,x+r);
            pos.y=pos.y.clamp(y-r,y+r);
        }
    }

    pub fn place_shot(&mut self, damage: i32) -> Result<(), PlayError> {
        let target = self.nearest_living().ok_or_else(|| PlayError {
            detail: "нет цели для снаряда".into(),
            key: "-".into(),
        })?;
        self.world.spawn((Shot { damage, target },));
        Ok(())
    }

    pub fn place_shot_to(&mut self, index: usize, damage: i32) -> Result<(), PlayError> {
        let mut list: Vec<(String, i32, i32, Entity)> = self
            .world
            .query::<(&Tag, &Hp, &Pos)>()
            .iter()
            .filter(|(_, (_, hp, _))| hp.cur > 0)
            .map(|(e, (tag, _, pos))| (tag.key.clone(), pos.y, pos.x, e))
            .collect();
        list.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let target = list.get(index).map(|t| t.3).ok_or_else(|| PlayError {
            detail: "нет цели с таким номером".into(),
            key: index.to_string(),
        })?;
        self.world.spawn((Shot { damage, target },));
        Ok(())
    }

    pub fn run(&mut self, max_ticks: u32, mut pick: Option<&str>) -> Result<Status, PlayError> {
        while self.tick < max_ticks {
            let before = self.tick;
            if self.pending {
                let key = pick.take().ok_or_else(|| PlayError {
                    detail: "нужен выбор улучшения".into(),
                    key: "-".into(),
                })?;
                self.choose(key)?;
            }
            if self.done {
                return Ok(Status::Done);
            }
            self.step()?;
            if self.done {
                return Ok(Status::Done);
            }
            if self.tick == before && !self.pending {
                // Шаг не сдвинул тик — сим на паузе. Проверка ПО ФАКТУ, а не
                // второй копией `self.paused`: без неё цикл крутится вечно,
                // и прогон на паузе вешает вызывающего вместо ответа.
                return Ok(Status::Paused);
            }
        }
        if self.pending {
            return Ok(Status::NeedChoice);
        }
        Ok(Status::Timeout)
    }

    /// Выбрать улучшение по ключу из ТЕКУЩЕГО предложения.
    ///
    /// `serial` — номер предложения, который UI получил вместе с вариантами.
    /// Если предложение уже сменилось, тап отвергается: иначе запоздалое
    /// нажатие применило бы улучшение к следующему меню, где такой ключ
    /// мог случайно оказаться.
    pub fn choose_at(&mut self, serial: u64, key: &str) -> Result<(), PlayError> {
        if self.pending && serial != self.choice_index {
            return Err(PlayError {
                detail: "это предложение уже закрыто".into(),
                key: key.into(),
            });
        }
        self.choose(key)
    }

    pub fn choose(&mut self, key: &str) -> Result<(), PlayError> {
        if !self.pending {
            return Err(PlayError { detail: "выбор сейчас не открыт".into(), key: key.into() });
        }
        // Только из показанного предложения: ключ, которого игрок не видел,
        // принять нельзя — иначе UI применит улучшение мимо меню.
        if !self.offered.iter().any(|k| k == key) {
            return Err(PlayError {
                detail: "такого улучшения нет в предложении".into(),
                key: key.into(),
            });
        }
        if self.special_choice(key)? {return Ok(());}
        let effects = self
            .upgrades
            .get(key)
            .map(|u| u.effects.clone())
            .ok_or_else(|| PlayError {
                detail: "битая ссылка на улучшение".into(),
                key: key.into(),
            })?;
        for ef in &effects {
            self.apply(self.hero, ef, key)?;
        }
        let bonus = self.bonus();
        self.note(format!("выбрано {key}, бонус урона {bonus}"));
        self.events.push(Ev::Chosen { key: key.to_string(), bonus });
        self.pending = false;
        self.offered.clear();
        self.chose = true;
        if self.run_state.perk_for.is_some() {
            self.offer(vec!["perk:0".into(),"perk:1".into()]);
            return Ok(());
        }
        // По зачистке — сразу следующая волна; по времени волны идут своим чередом.
        if !self.uses_time_waves() {
            self.advance()?;
        }
        Ok(())
    }
}
