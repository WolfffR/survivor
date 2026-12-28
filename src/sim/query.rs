//! Чтение состояния боя: то, что спрашивает рендер и тесты.
//!
//! Вынесено из `sim.rs`. Методы остаются частью `impl Battle`:
//! несколько `impl`-блоков для одного типа в одном крейте законны,
//! а дочерний модуль видит приватные поля родителя — поэтому перенос
//! не потребовал ни одного изменения в вызовах.

use hecs::{Entity, World};

use super::*;

impl Battle {
    /// Прогресс волн: (номер волны, сколько порций каждой вышло, сколько врагов
    /// вышло за бой). Не выводится из тика: волна по зачистке приходит по
    /// состоянию поля, а не по времени, и тик о ней ничего не говорит.
    pub fn wave_progress(&self) -> (usize, Vec<u32>, u32) {
        (self.wave_index, self.fired.clone(), self.spawned_so_far)
    }

    /// Был ли уже выбор улучшения в этом забеге.
    pub fn chose(&self) -> bool {
        self.chose
    }

    /// Когда выстрелит каждое интервальное заклинание, по ключу.
    pub fn spell_schedule(&self) -> Vec<(String, u32)> {
        self.spells
            .iter()
            .filter(|s| matches!(s.spell.trigger, Trigger::Interval { .. }))
            .map(|s| (s.spell.key.clone(), s.next))
            .collect()
    }

    pub fn tick(&self) -> u32 { self.tick }

    pub(crate) fn bodies(&self)->Vec<(i32,i32,i32)>{
        self.world.query::<(&Tag,&Hp,&Pos)>().iter()
            .filter(|(_,(_,hp,_))|hp.cur>0)
            .map(|(_,(tag,_,p))|(p.x,p.y,tag.radius)).collect()
    }
    pub(crate) fn markers(&self)->Vec<(i32,i32,u8)>{
        let mut v=Vec::new();
        for (_, (p,_)) in self.world.query::<(&Pos,&Xp)>().iter() {v.push((p.x,p.y,0));}
        for (_, (p,_)) in self.world.query::<(&Pos,&ItemDrop)>().iter() {v.push((p.x,p.y,1));}
        for (_, (p,_)) in self.world.query::<(&Pos,&Mine)>().iter() {v.push((p.x,p.y,2));}
        v
    }

    pub fn orb_count(&self) -> usize {
        self.world.query::<&Xp>().iter().count()
    }

    pub fn hero_hp(&self) -> i32 {
        self.world.get::<&Hp>(self.hero).map(|h| h.cur).unwrap_or(0)
    }

    pub fn hero_pos(&self) -> (i32, i32) {
        self.world
            .get::<&Pos>(self.hero)
            .map(|p| (p.x, p.y))
            .unwrap_or((0, 0))
    }

    pub fn hero_speed(&self) -> i32 {
        self.hero_speed
    }

    /// Как выглядит игра. Только рендер, на бой не влияет.
    pub fn look(&self) -> &crate::content::Look {
        &self.look
    }

    /// Частота тиков симуляции из контента: сколько тиков в игровой секунде.
    /// Кадров может быть 30, 60 или 144 в секунду, а мир обязан двигаться
    /// одинаково, поэтому перевод «время → тик» живёт в `clock::SimClock`.
    pub fn tick_hz(&self) -> u32 {
        self.limits.tick_hz
    }

    /// Мировых единиц на пиксель экрана — из контента.
    pub fn camera_zoom(&self) -> f32 {
        self.limits.camera_zoom
    }

    /// Числовые правила мира (для сейва и UI).
    pub fn limits(&self) -> crate::content::Limits {
        self.limits
    }

    /// Сколько врагов сейчас живо. Только враги: у героя тоже есть Pos и Hp,
    /// но нет Tag — без него зачистка волны не наступит никогда.
    pub fn living_count(&self) -> usize {
        self.world
            .query::<(&Tag, &Hp)>()
            .iter()
            .filter(|(_, (_, hp))| hp.cur > 0)
            .count()
    }

    /// Открыт ли сейчас выбор улучшения.
    pub fn awaiting_choice(&self) -> bool {
        self.pending
    }

    /// Ключи, из которых можно выбрать прямо сейчас. Пусто — выбора нет.
    /// Это сохранённое предложение, а не новый розыгрыш: повторный вызов
    /// возвращает те же ключи в том же порядке.
    /// Подпись варианта для экрана.
    ///
    /// Ключ — внутреннее имя (`mod:id`), показывать его игроку нельзя.
    /// Подпись берётся из контента; если её нет — сам ключ, чтобы меню не
    /// оказалось пустым (лучше некрасиво, чем нечитаемо).
    pub fn choice_label(&self, key: &str) -> String {
        // Подпись собирается из эффектов улучшения: «урон +5», «скорость +3».
        // Ключ `mod:id` игроку показывать нельзя, а отдельного поля-названия
        // в контенте нет. Нет эффектов — показываем имя без мода.
        if let Some(label)=self.special_label(key) {return label;}
        if let Some(up) = self.upgrades.get(key) {
            let parts: Vec<String> = up
                .effects
                .iter()
                .map(|e| e.describe())
                .filter(|s| !s.is_empty())
                .collect();
            if !parts.is_empty() {
                return parts.join(", ");
            }
        }
        key.rsplit(':').next().unwrap_or(key).to_string()
    }

    pub fn choice_options(&self) -> Vec<String> {
        if !self.pending {
            return Vec::new();
        }
        self.offered.clone()
    }

    /// Убить всех врагов (только для тестов и отладки, не игровая механика).
    /// Единое событие не нужно: зачистку волны считает living_count, а не события.
    pub fn kill_all_for_tests(&mut self) {
        for (_e, hp) in self.world.query::<&mut Hp>().iter() {
            hp.cur = 0;
        }
    }

    pub fn seen(&self) -> Vec<(String, i32, i32)> {
        let mut out = Vec::new();
        for (_e, (tag, hp, pos)) in self.world.query::<(&Tag, &Hp, &Pos)>().iter() {
            if hp.cur > 0 {
                out.push((tag.key.clone(), hp.cur, pos.x));
            }
        }
        out
    }

    /// Путь каждого живого врага за последний тик: (ключ, откуда x, откуда y,
    /// где x, где y). Нужен тесту, чтобы проверить главный инвариант контакта:
    /// отрезок обязан быть ровно шагом ЭТОГО тика, а не хордой от точки спавна.
    pub fn enemy_tracks(&self) -> Vec<(String, i32, i32, i32, i32)> {
        let mut out: Vec<(String, i32, i32, i32, i32)> = self
            .world
            .query::<(&Tag, &Hp, &Pos, &From)>()
            .iter()
            .filter(|(_, (_, hp, _, _))| hp.cur > 0)
            .map(|(_, (tag, _, pos, from))| (tag.key.clone(), from.x, from.y, pos.x, pos.y))
            .collect();
        out.sort();
        out
    }

    pub fn enemies_xy(&self) -> Vec<(String, i32, i32)> {
        let mut out = Vec::new();
        for (_e, (tag, hp, pos)) in self.world.query::<(&Tag, &Hp, &Pos)>().iter() {
            if hp.cur > 0 {
                out.push((tag.key.clone(), pos.x, pos.y));
            }
        }
        out.sort();
        out
    }

    /// Ключ класса забега. None — контент его не объявляет.
    pub fn class_key(&self) -> Option<&str> {
        self.class_key.as_deref()
    }

    pub fn bonus(&self) -> i32 {
        self.world.get::<&Bonus>(self.hero).map(|b| b.damage).unwrap_or(0)
    }

    /// Накопленный опыт забега.
    /// Всё, что нужно экрану: hp, потолок hp, опыт, порог следующей
    /// ступени, номер ступени. Порог — `levels[level].at`, а не «сколько до
    /// следующей»: полоса рисуется от накопленного к абсолютному порогу.
    pub fn hud(&self) -> (i32, i32, i64, i64, u32) {
        let xp_next = self.levels.get(self.level).map(|l| l.at).unwrap_or(self.xp);
        (self.hero_hp(), self.hero_hp_max, self.xp, xp_next, self.level as u32)
    }

    pub fn xp(&self) -> i64 {
        self.xp
    }

    /// Сколько ступеней уровня герой уже прошёл (0 — ни одной).
    pub fn level(&self) -> u32 {
        self.level as u32
    }

    /// Экранные координаты снарядов на поле (для отладочного рендера).
    /// У снаряда нет собственной позиции — он летит сразу в цель, поэтому
    /// рисуется в точке цели: это честно отражает его состояние.
    /// Сколько снарядов сейчас в полёте. Нужен тестам: «умер по ttl» и
    /// «исчез после попадания» — это наблюдаемые факты, а не догадки.
    pub fn projectile_count(&self) -> usize {
        self.world.query::<&Projectile>().iter().count()
    }

    /// Позиции снарядов: по ним видно, что они реально ЛЕТЯТ, а не стоят.
    pub fn projectiles_xy(&self) -> Vec<(i32, i32)> {
        self.world
            .query::<(&Pos, &Projectile)>()
            .iter()
            .map(|(_, (p, _))| (p.x, p.y))
            .collect()
    }

    pub fn shots_xy(&self) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        for (_e, shot) in self.world.query::<&Shot>().iter() {
            if let Ok(pos) = self.world.get::<&Pos>(shot.target) {
                out.push((pos.x, pos.y));
            }
        }
        out
    }

    pub fn living(&self) -> Vec<(String, i32, i32, i32, u32)> {
        let mut out = Vec::new();
        for (_e, (tag, hp, mv)) in self.world.query::<(&Tag, &Hp, &Move)>().iter() {
            if hp.cur > 0 {
                out.push((tag.key.clone(), hp.cur, mv.base, mv.mul_milli, mv.until));
            }
        }
        out
    }

    /// Номер текущего предложения. Растёт с каждым новым розыгрышем.
    /// UI передаёт его обратно в choose: тап по старому меню не применится.
    pub fn choice_serial(&self) -> u64 {
        self.choice_index
    }

    pub(super) fn name_of(&self, e: Entity) -> String {
        self.world
            .get::<&Tag>(e)
            .map(|t| t.key.clone())
            .unwrap_or_else(|_| "герой".into())
    }

    /// Жив ли враг к этому моменту тика. Врага, убитого предыдущим
    /// заклинанием, `reap()` ещё не убрал, и `nearest_living()` его пропускает
    /// по `hp <= 0` — кэшу цели нужен тот же признак.
    pub(super) fn is_alive(&self, e: Entity) -> bool {
        self.world.get::<&Hp>(e).map(|h| h.cur > 0).unwrap_or(false)
    }

    /// Ближайший к ГЕРОЮ живой враг. Расстояние считается от позиции героя,
    /// а не от начала координат: как только герой поехал, `pos.x² + pos.y²`
    /// выбирает врага, ближайшего к центру мира, и болт улетает в пустоту.
    pub(super) fn nearest_living(&self) -> Option<Entity> {
        let (hx, hy) = self.hero_pos();
        let mut best: Option<(Entity, i64)> = None;
        for (e, (hp, pos)) in self.world.query::<(&Tag, &Hp, &Pos)>().iter().map(|(e, (_, hp, pos))| (e, (hp, pos))) {
            if hp.cur <= 0 {
                continue;
            }
            let dx = (pos.x - hx) as i64;
            let dy = (pos.y - hy) as i64;
            let d = dx * dx + dy * dy;
            if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                best = Some((e, d));
            }
        }
        best.map(|(e, _)| e)
    }
}
