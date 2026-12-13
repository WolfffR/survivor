use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::items::{DropDef, ItemDef, LootTable};

/// Список видов эффектов для валидации контента. Обязан совпадать с
/// EFFECT_RULES: расхождение значит, что вид есть в правилах, но его
/// отвергнут при загрузке (или наоборот).
pub const EFFECT_KINDS: &[&str] = &[
    "damage",
    "slow",
    "add_damage",
    "add_hp",
    "add_speed",
    "add_radius",
    "add_shots",
    "add_interval",
    "grant_spell",
    "radial_freeze",
    "drop_mine",
    "chain_hit",
];
pub const DEFAULT_HERO_HP: i32 = 100;

/// Правило триггера: имя из контента и что от него требуется при разборе.
/// Единственное место, где перечислены допустимые триггеры.
#[derive(Debug, PartialEq, Eq)]
pub struct TriggerRule {
    pub kind: &'static str,
    /// Требуется ли поле `every` (интервальный триггер).
    pub needs_every: bool,
}

pub const TRIGGER_RULES: &[TriggerRule] = &[
    TriggerRule { kind: "interval", needs_every: true },
    TriggerRule { kind: "hit", needs_every: false },
    TriggerRule { kind: "pickup", needs_every: false },
];

/// Допустимые имена триггеров — выводятся из таблицы, не пишутся отдельно.
pub fn trigger_kinds() -> Vec<&'static str> {
    TRIGGER_RULES.iter().map(|r| r.kind).collect()
}

pub fn trigger_rule(kind: &str) -> Option<&'static TriggerRule> {
    TRIGGER_RULES.iter().find(|r| r.kind == kind)
}

/// Как враг ходит. Это данные мода: `brain` в JSON врага.
///
/// Одна таблица — единственное объявление видов: имя (для JSON), требования
/// и вариант перечисления, в который оно разбирается. Отдельного `match` по
/// строке нет, поэтому новый вид ходьбы регистрируется одной строкой здесь,
/// а неизвестное имя по-прежнему даёт ошибку с этим именем.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrainKind {
    /// Идёт прямо на героя. Прежнее поведение: враг без `brain` ходит так.
    Chase,
    /// Держит дистанцию `range` по квадрату: подходит издалека, отходит ближе.
    Keep,
}

pub struct BrainRule {
    pub kind: &'static str,
    pub needs_range: bool,
    pub brain: BrainKind,
}

pub const BRAIN_RULES: &[BrainRule] = &[
    BrainRule { kind: "chase", needs_range: false, brain: BrainKind::Chase },
    BrainRule { kind: "keep", needs_range: true, brain: BrainKind::Keep },
];

/// Допустимые имена мозгов — выводятся из таблицы, не пишутся отдельно.
pub fn brain_kinds() -> Vec<&'static str> {
    BRAIN_RULES.iter().map(|r| r.kind).collect()
}

pub fn brain_rule(kind: &str) -> Option<&'static BrainRule> {
    BRAIN_RULES.iter().find(|r| r.kind == kind)
}

/// Мозг врага: вид ходьбы и его параметр. `range` осмыслен только у `keep`,
/// но лежит в одной структуре — так `Brain` копируется как одно значение.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Brain {
    pub kind: BrainKind,
    pub range: i32,
}

impl Brain {
    /// Враг без поля `brain`: ходит как раньше, байт в байт.
    pub fn default_chase() -> Self {
        Self { kind: BrainKind::Chase, range: 0 }
    }
}

/// Что требуется от эффекта данного вида. Единственное место, где это записано:
/// разбор, проверка и сообщение об ошибке берут правила отсюда.
///
/// Новый вид эффекта добавляется так: строка в `EFFECT_RULES` + функция-обработчик
/// в реестре `sim::effect_table`. Тест `effect_rules_match_registry` не даст этим
/// двум спискам разойтись.
pub struct EffectRule {
    pub kind: &'static str,
    /// Требуется ли ненулевой amount.
    pub needs_amount: bool,
    /// Требуется ли factor (0..1) и ticks > 0.
    pub needs_factor: bool,
}

pub const EFFECT_RULES: &[EffectRule] = &[
    EffectRule { kind: "damage", needs_amount: true, needs_factor: false },
    EffectRule { kind: "slow", needs_amount: false, needs_factor: true },
    EffectRule { kind: "add_damage", needs_amount: true, needs_factor: false },
    // Улучшения героя. Раньше их не было ВООБЩЕ: единственным улучшением был
    // add_damage, поэтому меню выбора предлагало один вариант — выбирать
    // было не из чего, и игра казалась пустой.
    EffectRule { kind: "add_hp", needs_amount: true, needs_factor: false },
    EffectRule { kind: "add_speed", needs_amount: true, needs_factor: false },
    EffectRule { kind: "add_radius", needs_amount: true, needs_factor: false },
    EffectRule { kind: "add_shots", needs_amount: true, needs_factor: false },
    EffectRule { kind: "add_interval", needs_amount: true, needs_factor: false },
    // Выбор, включающий спящую магию: нужен только ключ (`spell`).
    EffectRule { kind: "grant_spell", needs_amount: false, needs_factor: false },
    // Три магии владельца. Радиус приходит в `factor`, число тиков — в
    // `ticks`, урон — в `amount`; правило требует и урон, и радиус.
    // Площадным магиям нужен УРОН и РАДИУС; factor (доля 0..1) им не нужен.
    EffectRule { kind: "radial_freeze", needs_amount: true, needs_factor: false },
    EffectRule { kind: "drop_mine", needs_amount: true, needs_factor: false },
    EffectRule { kind: "chain_hit", needs_amount: true, needs_factor: false },
];

/// Правило по имени вида, либо None, если вид неизвестен.
pub fn effect_rule(kind: &str) -> Option<&'static EffectRule> {
    EFFECT_RULES.iter().find(|r| r.kind == kind)
}

#[derive(Debug)]
pub struct LoadError {
    pub file: String,
    pub key: String,
    pub detail: String,
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: файл {}, ключ {}",
            self.detail, self.file, self.key
        )
    }
}

impl std::error::Error for LoadError {}

fn err(file: &str, key: &str, detail: impl Into<String>) -> LoadError {
    LoadError {
        file: file.to_string(),
        key: key.to_string(),
        detail: detail.into(),
    }
}

#[derive(Clone, Debug)]
pub struct EffectSpec {
    pub kind: String,
    pub amount: i32,
    pub factor_milli: i32,
    pub ticks: i32,
    /// Радиус в МИРОВЫХ единицах для площадных магий (`radial_freeze`,
    /// `drop_mine`, `chain_hit`). Отдельное поле от `factor`: `factor` — это
    /// доля 0..1 (множитель скорости), а радиус измеряется в единицах мира,
    /// и складывать их в одно поле значило бы путать два разных смысла.
    pub radius: i32,
    /// Ключ заклинания для `kind: "grant_spell"`. Пусто у остальных видов.
    ///
    /// Нужно, чтобы выбор улучшения мог ВКЛЮЧИТЬ новую магию: заклинания
    /// описаны в контенте, но до выбора не стреляют. Без строкового поля
    /// пришлось бы кодировать ключ в имени вида эффекта — это ломало бы
    /// реестр `effect_table`, где имена фиксированы.
    pub spell: String,
}

impl EffectSpec {
    /// Подпись эффекта для экрана выбора: «урон +5», «скорость x1.2».
    ///
    /// Нужна потому, что ключ `mod:id` показывать игроку нельзя, а отдельного
    /// поля-названия в контенте нет. Собираем из того, что реально меняется.
    pub fn describe(&self) -> String {
        let mut out = String::new();
        // Вид эффекта приходит данными, поэтому переводим известные имена,
        // а незнакомые показываем как есть — новый мод не останется без строки.
        let human = match self.kind.as_str() {
            // Улучшения героя (add_*) и боевые эффекты (damage/slow).
            "add_damage" | "damage" | "bolt_damage" => "урон",
            "add_speed" | "speed" | "move_speed" => "скорость",
            "add_hp" | "hp" | "max_hp" => "здоровье",
            "add_radius" | "radius" | "shot_radius" => "размер выстрела",
            "add_interval" | "interval" | "fire_interval" => "скорострельность",
            "add_shots" | "count" | "shots" => "снаряды",
            other => other,
        };
        out.push_str(human);
        if self.amount != 0 {
            out.push_str(if self.amount > 0 { " +" } else { " " });
            out.push_str(&self.amount.to_string());
        }
        if self.factor_milli != 0 && self.factor_milli != 1000 {
            out.push_str(&format!(" x{:.2}", self.factor_milli as f64 / 1000.0));
        }
        if self.ticks > 0 {
            out.push_str(&format!(" на {} тик.", self.ticks));
        }
        out
    }
}

#[derive(Clone, Debug)]
pub enum Trigger {
    Interval { every: u32 },
    Hit,
    Pickup,
}

#[derive(Clone, Debug)]
pub struct Spell {
    pub key: String,
    pub file: String,
    pub trigger: Trigger,
    pub effects: Vec<EffectSpec>,
    /// Летящий снаряд вместо мгновенного попадания. Нет поля — прежнее
    /// поведение (урон в тот же тик), чтобы старые фикстуры не трогать.
    pub projectile: Option<ProjectileDef>,
    /// Магия СПИТ до выбора: не стреляет, пока её не включит улучшение
    /// `grant_spell`. Так новые магии живут в данных, но не даются на старте —
    /// иначе выбор улучшения обесценился бы.
    pub dormant: bool,
}

/// Параметры полёта. Скорость — в единицах ЗА ТИК (1 единица = 1 пиксель
/// при camera_zoom 1.0), ttl — в тиках.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectileDef {
    pub speed: i32,
    pub ttl: u32,
}

#[derive(Clone, Debug)]
pub struct EnemyDef {
    pub key: String,
    pub file: String,
    pub hp: i32,
    pub speed: i32,
    pub damage: i32,
    pub on_hit: Option<String>,
    /// Как часто враг бьёт, коснувшись героя, в тиках. 1 — каждый тик
    /// (прежнее поведение). 60 — раз в секунду.
    ///
    /// Без этого поля враг бьёт 60 раз в секунду: при уроне 3 и трёх врагах
    /// рядом это 540 урона в секунду и смерть за треть секунды.
    pub contact_every: u32,
    /// С какого шанса и из какой таблицы с этого врага падает предмет.
    /// Нет поля — не падает ничего, прежнее поведение.
    pub drop: Option<DropDef>,
    /// Сколько опыта даёт убийство этого врага. Нет поля — 1 (как было).
    pub xp: i32,
    /// Как этот враг ходит. Нет поля `brain` — `Chase`, прежнее поведение.
    pub brain: Brain,
}

#[derive(Clone, Debug)]
pub struct Spawn {
    pub enemy: String,
    pub count: u32,
}

#[derive(Clone, Debug)]
pub struct Wave {
    pub key: String,
    pub file: String,
    pub spawns: Vec<Spawn>,
    /// Тик симуляции, на котором волна стартует. None — старое поведение: по зачистке.
    pub at: Option<u32>,
    /// Интервал между порциями спавна. None — волна приходит одним залпом,
    /// как раньше. Some — поток: `bursts` порций с шагом `every` тиков начиная с `at`.
    pub every: Option<u32>,
    /// Сколько порций спавнит поток. Для волны без `every` — 1.
    pub bursts: u32,
}

#[derive(Clone, Debug)]
pub struct Upgrade {
    pub key: String,
    pub file: String,
    pub effects: Vec<EffectSpec>,
}

/// Класс: стартовые статы, набор заклинаний и пассивки. Всё — данные.
///
/// Поля `hp`/`speed` — ПЕРЕОПРЕДЕЛЕНИЯ, а не обязательные значения: нет поля —
/// берётся из блока `hero`, нет и его — дефолт движка. Так один новый класс не
/// требует правки двадцати фикстур и не ломает старые `content/*.json`.
#[derive(Clone, Debug)]
pub struct ClassDef {
    pub key: String,
    pub file: String,
    pub hp: Option<i32>,
    pub speed: Option<i32>,
    /// Стартовый набор заклинаний: полные ключи `mod:id`. Пусто — активны все
    /// заклинания контента (прежнее поведение).
    pub spells: Vec<String>,
    /// Пассивки, которые применяются к герою до первого спавна.
    pub passives: Vec<EffectSpec>,
}

/// Ступень уровня героя: порог накопленного опыта и эффекты, которые он
/// получает при её достижении.
///
/// Это данные, а не ветка в движке: что даёт уровень, решает автор мода, а
/// эффекты берутся из того же реестра (`EFFECT_RULES`), что улучшения и
/// пассивки класса. Пустая таблица — уровень не работает вовсе, и опыт
/// копится впустую, как раньше: старые `content/*.json` играют как играли.
#[derive(Clone, Debug)]
pub struct LevelDef {
    /// Порог НАКОПЛЕННОГО опыта. Пороги обязаны строго расти.
    pub at: i64,
    pub effects: Vec<EffectSpec>,
}

impl Content {
    /// Годится ли контент в игру, а не только для проверок.
    ///
    /// Загрузка как данных проходит и без героя (так работают тесты
    /// симуляции), но запускать игру с нулевой скоростью нельзя: стик
    /// ничего не делает, мир стоит, и по экрану это неотличимо от зависания.
    /// Проверка стоит на старте игры, а не в парсере.
    pub fn playability(&self) -> Result<(), String> {
        if self.hero_speed <= 0 {
            return Err(format!(
                "hero.speed = {}: с нулевой скоростью герой не двигается. \
                 Добавь в базовый мод \"hero\":{{\"hp\":100,\"speed\":4000}}",
                self.hero_speed
            ));
        }
        if self.hero_hp <= 0 {
            return Err(format!("hero.hp = {}: герой мёртв на старте", self.hero_hp));
        }
        if self.waves.is_empty() {
            return Err("нет ни одной волны: играть нечего".to_string());
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Content {
    pub spells: Vec<Spell>,
    pub enemies: HashMap<String, EnemyDef>,
    pub waves: Vec<Wave>,
    pub upgrades: HashMap<String, Upgrade>,
    /// Предметы: пассивные наборы эффектов со стаками. Ключи `mod:id`.
    pub items: HashMap<String, ItemDef>,
    /// Таблицы дропа по имени: «предмет + целый вес».
    pub loot: HashMap<String, LootTable>,
    pub effects: HashMap<String, EffectSpec>,
    /// Статы героя БЕЗ класса: из блока `hero` или дефолт движка.
    /// Класс их переопределяет при сборке боя (`stats_for`), а не при
    /// загрузке: игрок выбирает класс ПОСЛЕ загрузки контента, и статы
    /// обязаны пересчитываться от базы, а не наслаиваться друг на друга.
    pub hero_hp: i32,
    pub hero_speed: i32,
    /// Сид боя. Один и тот же сид даёт один и тот же бой.
    pub seed: u64,
    /// Числовые правила мира. Меняются из JSON, без пересборки кода.
    pub limits: Limits,
    /// Как выглядит игра. Только картинка: на исход боя не влияет.
    pub look: Look,
    /// Какие моды собрались в этот контент: ключ и версия, по алфавиту.
    /// Нужен сейву: он хранит ключи и версии модов, а не индексы, иначе
    /// порядок загрузки меняет смысл сейва.
    pub mods: Vec<ModRef>,
    /// Все объявленные классы, по алфавиту ключей. Это меню выбора: список
    /// выводится из контента, а не пишется вторым литералом.
    ///
    /// Заклинания здесь НЕ сужены набором класса: игрок выбирает класс после
    /// загрузки, и сужение по одному классу отрезало бы заклинания другого.
    /// Набор применяется при сборке боя (`Battle::build`).
    pub classes: Vec<ClassDef>,
    /// Выбранный класс забега. None — старое поведение: статы из `hero`,
    /// активны все заклинания контента. Игрок может заменить его до старта
    /// (`with_class`).
    pub class: Option<ClassDef>,
    /// Таблица уровней: порог опыта -> эффекты. Пусто — уровней нет.
    /// Порядок — по возрастанию порога, проверяется загрузчиком.
    pub levels: Vec<LevelDef>,
}

/// Один загруженный мод: ключ и версия из поля `version` его json.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModRef {
    pub id: String,
    pub version: String,
}

/// Внешний вид. Всё здесь — только для рендера.
///
/// Критерий, по которому числа попали сюда, а не в `Limits`: автор мода
/// должен менять это без пересборки, и это НЕ влияет на столкновения.
/// Радиус попадания живёт в `Limits.contact_radius` и измеряется в мировых
/// единицах; радиус рисунка — в пикселях экрана. Смена скина не двинет бой.
#[derive(Clone, Debug)]
pub struct Look {
    pub bg: [u8; 3],
    pub hero_color: [u8; 3],
    pub enemy_color: [u8; 3],
    pub shot_color: [u8; 3],
    pub hero_radius: i32,
    pub enemy_radius: i32,
    pub shot_radius: i32,
    /// Спрайт врага: маска 1 бит на пиксель, построчно, ширина = высота.
    /// Пусто — враг рисуется кругом радиуса `enemy_radius`.
    /// Маска нарисована как данные и не влияет на столкновения: попадание
    /// по-прежнему считается в мировых единицах через contact_radius.
    pub enemy_sprite: Sprite,
    /// Шаг фоновой сетки в мировых единицах. 0 — сетки нет.
    ///
    /// Нужна, чтобы движение было видно: на сплошном фоне герой стоит в центре
    /// экрана и непонятно, едет он или нет. Сетка привязана к миру и ползёт.
    pub grid_step: i32,
    /// Цвет сетки — чуть светлее фона, иначе она выглядит как помеха.
    pub grid_color: [u8; 3],
    /// Куда ставить врагов при seed == 0 (детерминированная раскладка).
    ///
    /// Раньше это была зашитая точка x=80_000 — удобная для тестов контакта,
    /// но в игре означавшая «врагов не видно»: экран 1100 px. Теперь это ДАННЫЕ:
    /// тест ставит свою точку, игра — кольцо вокруг героя.
    pub debug_spawn_x: i32,
}

/// Спрайт как данные: маска покрытия, а не картинка.
///
/// Почему маска, а не PNG: для проверки «меняется только вид» достаточно
/// формы. Цвет берётся из `enemy_color`, поэтому скин = форма + цвет,
/// и ни то, ни другое не трогает симуляцию. Картинку с альфой можно
/// добавить позже — интерфейс `cover()` не изменится.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sprite {
    pub size: u32,
    /// size*size бит, 0 = не рисовать, 1 = рисовать. Построчно слева направо.
    pub mask: Vec<u8>,
}

impl Sprite {
    pub fn empty() -> Self {
        Self { size: 0, mask: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.size == 0 || self.mask.is_empty()
    }

    /// Закрашен ли пиксель (x, y) в координатах спрайта.
    pub fn cover(&self, x: u32, y: u32) -> bool {
        if self.size == 0 || x >= self.size || y >= self.size {
            return false;
        }
        let i = (y * self.size + x) as usize;
        let byte = i / 8;
        if byte >= self.mask.len() {
            return false;
        }
        self.mask[byte] & (1 << (i % 8)) != 0
    }

    /// Разобрать спрайт из строк вида "..**..", ".*..*.".
    /// `*` и `#` равнозначны — `*` удобнее, когда маска лежит в JSON.
    /// Одна строка — верхний ряд. Все строки одной длины.
    pub fn from_rows(rows: &[&str]) -> Result<Self, String> {
        if rows.is_empty() {
            return Ok(Self::empty());
        }
        let size = rows[0].len() as u32;
        if size == 0 {
            return Err("спрайт: пустая строка".into());
        }
        if rows.len() as u32 != size {
            return Err(format!(
                "спрайт: {} строк при ширине {size} — нужен квадрат",
                rows.len()
            ));
        }
        for (i, r) in rows.iter().enumerate() {
            if r.len() as u32 != size {
                return Err(format!(
                    "спрайт: строка {i} длиной {} при ширине {size}",
                    r.len()
                ));
            }
        }
        let mut mask = vec![0u8; (size as usize * size as usize).div_ceil(8)];
        for (y, row) in rows.iter().enumerate() {
            for (x, ch) in row.chars().enumerate() {
                let on = match ch {
                    '#' | '*' => true,
                    '.' | ' ' => false,
                    other => {
                        return Err(format!("спрайт: недопустимый символ {other:?}"));
                    }
                };
                if on {
                    let i = y as u32 * size + x as u32;
                    mask[(i / 8) as usize] |= 1 << (i % 8);
                }
            }
        }
        Ok(Self { size, mask })
    }
}

impl Default for Look {
    fn default() -> Self {
        Self {
            bg: [12, 12, 16],
            hero_color: [80, 200, 255],
            enemy_color: [230, 80, 70],
            shot_color: [255, 210, 80],
            hero_radius: 16,
            enemy_radius: 5,
            shot_radius: 2,
            enemy_sprite: Sprite::empty(),
            // По умолчанию сетки НЕТ: контент без явного grid_step получает
            // чистый фон. Игра включает сетку у себя в base.json, тесты на
            // отрисовку остаются про свои цвета, а не про чужой фон.
            grid_step: 0,
            grid_color: [26, 30, 40],
            // Прежнее поведение по умолчанию — точка x=80_000: на неё
            // опираются тесты контакта и детерминизма. Игра переопределяет
            // это в своём контенте (base.json), а не наоборот: тестовое
            // поведение остаётся стабильным, игровое задаётся данными.
            debug_spawn_x: 80_000,
        }
    }
}

/// То, что раньше было константами в коде. Теперь это данные:
/// мод может переопределить любое из этих чисел.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Радиус подбора орбов.
    pub pickup_radius: i32,
    /// Порог касания врага.
    pub contact_radius: i32,
    /// Сколько врагов может жить одновременно.
    pub max_alive: u32,
    /// Максимум врагов в одном спавне волны.
    pub max_spawn: u32,
    /// Сколько подсевов-потоков допустимо (защита от вырождения).
    pub max_effects_per_spell: u32,
    /// Сколько улучшений показывать в одном предложении. Это правило игры,
    /// а не размер меню: пул может быть любого размера.
    pub choice_count: u32,
    /// Мировых единиц на пиксель экрана. Меняется из JSON: на большом экране
    /// нужно видеть больше мира, на маленьком — меньше.
    pub camera_zoom: f32,
    /// Где спавнятся враги: внутренний и внешний радиус кольца вокруг героя.
    /// Раньше было 70_000..95_000 в коде и мод не мог выбрать свою арену.
    pub spawn_inner: i32,
    pub spawn_outer: i32,
    /// Открывать выбор улучшения после КАЖДОЙ зачищенной волны, а не один раз
    /// за бой. Жанровое правило «выбор между волнами»; по умолчанию false —
    /// прежнее поведение, чтобы старые фикстуры не меняли исход боя.
    pub choice_per_wave: bool,
    /// Интервал предложения улучшения в тиках. 0 — по зачистке поля.
    ///
    /// В жанре выбор идёт по таймеру: враги непрерывны, поле не пустеет,
    /// и привязка к «поле чисто» даёт «выбора нет никогда».
    pub choice_every: u32,
    /// Частота тиков симуляции: сколько тиков в игровой секунде. Отдельно от
    /// FPS: кадров может прийти 30, 60 или 144 в секунду, а мир обязан
    /// двигаться одинаково, поэтому тик считается по СУММЕ времени
    /// (`clock::SimClock`), а не по числу кадров.
    pub tick_hz: u32,
    /// Потолок урона с ОДНОГО контактного попадания.
    ///
    /// Нужен вместе с `contact_guard_ticks`: одна отсрочка без потолка
    /// пропускает урон босса в 50, а один потолок без отсрочки даёт
    /// `cap` урона каждый тик (2 × 60 = 120 hp/с). Это параметр КОНТЕНТА, а не
    /// константа кода: мод с боссами ставит своё значение, не патча рендер.
    pub contact_damage_cap: i32,
    /// Отсрочка контактного урона герою после попадания, в тиках.
    /// Пока идёт — остальные касания ОТБРАСЫВАЮТСЯ, а не копятся.
    pub contact_guard_ticks: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            pickup_radius: 100_000,
            contact_radius: 1_000,
            max_alive: 128,
            max_spawn: 64,
            max_effects_per_spell: 32,
            choice_count: 3,
            camera_zoom: 1.0,
            // Радиус кольца спавна В ПИКСЕЛЯХ экрана. Было 70_000-95_000 при
            // масштабе 1.0: врагов не видно вообще (экран 1100 px), игра
            // выглядела пустой, хотя они существовали и шли.
            // Кольцо чуть за краем кадра по короткой стороне.
            spawn_inner: 700,
            spawn_outer: 900,
            choice_per_wave: false,
            choice_every: 900,
            tick_hz: 60,
            // 0 = потолка нет, отсрочки нет: старое поведение «сумма со всех».
            // Это дефолт для тестов и старых модов, чтобы их семантика не
            // менялась молча. Живой контент ставит свои значения в JSON.
            contact_damage_cap: 0,
            contact_guard_ticks: 0,
        }
    }
}

pub fn load_dir(dir: &Path) -> Result<Content, LoadError> {
    load_dirs(&[dir])
}

pub fn load_dirs(dirs: &[&Path]) -> Result<Content, LoadError> {
    if dirs.is_empty() {
        return Err(err("-", "-", "не переданы каталоги модов"));
    }
    let mut paths: Vec<(PathBuf, String)> = Vec::new();
    for dir in dirs {
        let mut found = Vec::new();
        let entries = fs::read_dir(dir).map_err(|e| {
            err(&dir.display().to_string(), "-", format!("не прочитать каталог: {e}"))
        })?;
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("json") {
                found.push(path);
            }
        }
        found.sort();
        if found.is_empty() {
            return Err(err(&dir.display().to_string(), "-", "в каталоге нет json"));
        }
        let dir_name = dir.file_name().and_then(|s| s.to_str()).unwrap_or(".");
        for path in found {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("?").to_string();
            paths.push((path, format!("{dir_name}/{name}")));
        }
    }

    let mut spells = Vec::new();
    let mut enemies: HashMap<String, (EnemyDef, String)> = HashMap::new();
    let mut waves = Vec::new();
    let mut wave_files: HashMap<String, String> = HashMap::new();
    let mut upgrades: HashMap<String, (Upgrade, String)> = HashMap::new();
    let mut items: HashMap<String, (ItemDef, String)> = HashMap::new();
    let mut loot: HashMap<String, (LootTable, String)> = HashMap::new();
    let mut effects: HashMap<String, (EffectSpec, String)> = HashMap::new();
    let mut spell_keys: HashMap<String, String> = HashMap::new();
    let mut classes: HashMap<String, (ClassDef, String)> = HashMap::new();
    let mut class_pick: Option<(String, String)> = None;
    let mut hero: Option<(i32, i32, String)> = None;
    let mut seed: Option<(u64, String)> = None;
    let mut limits = Limits::default();
    // id -> (версия, файл). Дубль версии одного мода — ошибка: непонятно, что
    // именно уехало в сейв.
    let mut mods: HashMap<String, (String, String)> = HashMap::new();
    let mut look = Look::default();
    let mut levels: Vec<LevelDef> = Vec::new();

    for (path, file) in &paths {
        let text = fs::read_to_string(path)
            .map_err(|e| err(file, "-", format!("не прочитать: {e}")))?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|e| err(file, "-", format!("битый json: {e}")))?;
        let root = value
            .as_object()
            .ok_or_else(|| err(file, "-", "корень должен быть объектом"))?;
        let mod_id = root
            .get("mod")
            .and_then(|v| v.as_str())
            .unwrap_or("core")
            .to_string();

        let version = match root.get("version") {
            Some(v) => match v.as_str() {
                Some(s) => s.to_string(),
                None => match v.as_u64() {
                    Some(n) => n.to_string(),
                    None => {
                        return Err(err(file, "version", "версия — строка или целое"));
                    }
                },
            },
            None => String::new(),
        };
        if let Some((prev_version, prev_file)) = mods.get(&mod_id) {
            if prev_version != &version {
                return Err(err(
                    file,
                    &mod_id,
                    format!(
                        "мод загружен с двумя версиями: {prev_version:?} в {prev_file} и {version:?} здесь"
                    ),
                ));
            }
        }
        mods.insert(mod_id.clone(), (version, file.clone()));

        if let Some(v) = root.get("seed") {
            let n = v.as_u64().ok_or_else(|| err(file, "seed", "seed должен быть числом >= 0"))?;
            if let Some((_, prev)) = &seed {
                return Err(err(&format!("{prev} и {file}"), "seed", "дубль ключа"));
            }
            seed = Some((n, file.clone()));
        }
        if let Some(l) = root.get("limits") {
            macro_rules! lim {
                ($name:literal, $field:ident, $ty:ty, $min:expr) => {
                    if let Some(v) = l.get($name) {
                        let n = v.as_i64().ok_or_else(|| {
                            err(file, concat!("limits.", $name), "должно быть целым")
                        })?;
                        if n < $min {
                            return Err(err(
                                file,
                                concat!("limits.", $name),
                                concat!("должно быть >= ", $min),
                            ));
                        }
                        limits.$field = n as $ty;
                    }
                };
            }
            lim!("pickup_radius", pickup_radius, i32, 0);
            lim!("contact_radius", contact_radius, i32, 0);
            lim!("max_alive", max_alive, u32, 1);
            lim!("max_spawn", max_spawn, u32, 1);
            lim!("max_effects_per_spell", max_effects_per_spell, u32, 1);
            lim!("choice_count", choice_count, u32, 1);
            lim!("contact_damage_cap", contact_damage_cap, i32, 0);
            lim!("contact_guard_ticks", contact_guard_ticks, u32, 0);
            lim!("spawn_inner", spawn_inner, i32, 0);
            lim!("spawn_outer", spawn_outer, i32, 0);
            lim!("tick_hz", tick_hz, u32, 1);
            if limits.spawn_outer < limits.spawn_inner {
                return Err(err(
                    file,
                    "limits.spawn_outer",
                    "внешний радиус не может быть меньше внутреннего",
                ));
            }
            lim!("choice_every", choice_every, u32, 0);
            if let Some(v) = l.get("choice_per_wave") {
                limits.choice_per_wave = v
                    .as_bool()
                    .ok_or_else(|| err(file, "limits.choice_per_wave", "должно быть true/false"))?;
            }
            if let Some(v) = l.get("camera_zoom") {
                let n = v.as_f64().ok_or_else(|| err(file, "limits.camera_zoom", "должно быть числом"))?;
                if !(n > 0.0) {
                    return Err(err(file, "limits.camera_zoom", "должно быть > 0"));
                }
                limits.camera_zoom = n as f32;
            }
        }
        if let Some(v) = root.get("look") {
            fn color(v: &Value, file: &str, name: &str) -> Result<[u8; 3], LoadError> {
                let a = v.as_array().ok_or_else(|| err(file, name, "цвет — массив из 3 чисел 0..255"))?;
                if a.len() != 3 {
                    return Err(err(file, name, "цвет — ровно 3 числа"));
                }
                let mut out = [0u8; 3];
                for (i, item) in a.iter().enumerate() {
                    let n = item.as_u64().ok_or_else(|| err(file, name, "компонент цвета — число"))?;
                    if n > 255 {
                        return Err(err(file, name, "компонент цвета вне 0..255"));
                    }
                    out[i] = n as u8;
                }
                Ok(out)
            }
            if let Some(sp) = v.get("enemy_sprite") {
                let rows: Vec<&str> = sp
                    .as_array()
                    .ok_or_else(|| err(file, "look.enemy_sprite", "массив строк"))?
                    .iter()
                    .map(|r| r.as_str().ok_or_else(|| err(file, "look.enemy_sprite", "строка")))
                    .collect::<Result<_, _>>()?;
                look.enemy_sprite = Sprite::from_rows(&rows)
                    .map_err(|m| err(file, "look.enemy_sprite", m))?;
            }
            if let Some(c) = v.get("bg") { look.bg = color(c, file, "look.bg")?; }
            if let Some(c) = v.get("hero_color") { look.hero_color = color(c, file, "look.hero_color")?; }
            if let Some(c) = v.get("enemy_color") { look.enemy_color = color(c, file, "look.enemy_color")?; }
            if let Some(c) = v.get("shot_color") { look.shot_color = color(c, file, "look.shot_color")?; }
            for (name, field) in [("hero_radius", 0usize), ("enemy_radius", 1), ("shot_radius", 2)] {
                if let Some(n) = v.get(name) {
                    let k = n.as_i64().ok_or_else(|| err(file, name, "радиус — целое"))?;
                    if !(0..=256).contains(&k) {
                        return Err(err(file, name, "радиус вне 0..256"));
                    }
                    match field {
                        0 => look.hero_radius = k as i32,
                        1 => look.enemy_radius = k as i32,
                        _ => look.shot_radius = k as i32,
                    }
                }
            }
            // Сетка: шаг 0 — выключена (тесты и минимальный вид), иначе
            // ненулевое значение. Цвет — обычный цвет из контента.
            if let Some(n) = v.get("grid_step") {
                let k = n.as_i64().ok_or_else(|| err(file, "look.grid_step", "шаг — целое"))?;
                if !(0..=1_000_000).contains(&k) {
                    return Err(err(file, "look.grid_step", "шаг вне 0..1000000"));
                }
                look.grid_step = k as i32;
            }
            if let Some(n) = v.get("debug_spawn_x") {
                let k = n.as_i64().ok_or_else(|| err(file, "look.debug_spawn_x", "целое"))?;
                look.debug_spawn_x = k as i32;
            }
            if let Some(c) = v.get("grid_color") {
                look.grid_color = color(c, file, "look.grid_color")?;
            }
        }
        if let Some(h) = root.get("hero") {
            let hp = h.get("hp").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            if hp <= 0 {
                return Err(err(file, "hero", "hp героя должен быть > 0"));
            }
            let speed = h.get("speed").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            if speed < 0 {
                return Err(err(file, "hero", "speed героя не может быть отрицательным"));
            }
            if let Some((_, _, prev)) = &hero {
                return Err(err(&format!("{prev} и {file}"), "hero", "дубль ключа"));
            }
            hero = Some((hp, speed, file.clone()));
        }
        if let Some(v) = root.get("class") {
            let key = v
                .as_str()
                .ok_or_else(|| err(file, "class", "выбор класса — строка mod:id"))?
                .to_string();
            if let Some((_, prev)) = &class_pick {
                return Err(err(&format!("{prev} и {file}"), "class", "дубль ключа"));
            }
            class_pick = Some((key, file.clone()));
        }
        if let Some(list) = root.get("classes") {
            for (i, item) in as_array(list, file, "classes")?.iter().enumerate() {
                let key = key_of(item, file, &mod_id, i)?;
                let hp = match item.get("hp") {
                    None => None,
                    Some(v) => {
                        let n = v.as_i64().ok_or_else(|| err(file, &key, "hp класса — целое"))?;
                        if n <= 0 {
                            return Err(err(file, &key, "hp класса должен быть > 0"));
                        }
                        Some(n as i32)
                    }
                };
                let speed = match item.get("speed") {
                    None => None,
                    Some(v) => {
                        let n = v.as_i64().ok_or_else(|| err(file, &key, "speed класса — целое"))?;
                        if n < 0 {
                            return Err(err(file, &key, "speed класса не может быть отрицательным"));
                        }
                        Some(n as i32)
                    }
                };
                let spells: Vec<String> = match item.get("spells") {
                    None => Vec::new(),
                    Some(v) => v
                        .as_array()
                        .ok_or_else(|| err(file, &key, "spells класса — массив ключей"))?
                        .iter()
                        .map(|k| {
                            k.as_str()
                                .map(|s| s.to_string())
                                .ok_or_else(|| err(file, &key, "ключ заклинания — строка"
                                ))
                        })
                        .collect::<Result<_, _>>()?,
                };
                let passives = parse_passives(item, file, &key)?;
                if let Some((_, prev)) = classes.get(&key) {
                    return Err(err(&format!("{prev} и {file}"), &key, "дубль ключа"));
                }
                classes.insert(
                    key.clone(),
                    (ClassDef {
                        key,
                        file: file.clone(),
                        hp,
                        speed,
                        spells,
                        passives,
                    },
                    file.clone()),
                );
            }
        }
        if let Some(list) = root.get("effects") {
            for (i, item) in as_array(list, file, "effects")?.iter().enumerate() {
                let key = key_of(item, file, &mod_id, i)?;
                let spec = parse_one_effect(item, file, &key, i)?;
                if let Some((_, prev)) = effects.get(&key) {
                    return Err(err(&format!("{prev} и {file}"), &key, "дубль ключа"));
                }
                effects.insert(key, (spec, file.clone()));
            }
        }
        if let Some(list) = root.get("spells") {
            for (i, item) in as_array(list, file, "spells")?.iter().enumerate() {
                let spell = parse_spell(item, file, &mod_id, i)?;
                if let Some(prev) = spell_keys.insert(spell.key.clone(), file.clone()) {
                    return Err(err(&format!("{prev} и {file}"), &spell.key, "дубль ключа"));
                }
                spells.push(spell);
            }
        }
        if let Some(list) = root.get("enemies") {
            for (i, item) in as_array(list, file, "enemies")?.iter().enumerate() {
                let enemy = parse_enemy(item, file, &mod_id, i)?;
                if let Some((_, prev)) = enemies.get(&enemy.key) {
                    return Err(err(&format!("{prev} и {file}"), &enemy.key, "дубль ключа"));
                }
                enemies.insert(enemy.key.clone(), (enemy, file.clone()));
            }
        }
        if let Some(list) = root.get("waves") {
            for (i, item) in as_array(list, file, "waves")?.iter().enumerate() {
                let wave = parse_wave(item, file, &mod_id, i, limits.max_spawn)?;
                if let Some(prev) = wave_files.insert(wave.key.clone(), file.clone()) {
                    return Err(err(&format!("{prev} и {file}"), &wave.key, "дубль ключа"));
                }
                waves.push(wave);
            }
        }
        if let Some(list) = root.get("upgrades") {
            for (i, item) in as_array(list, file, "upgrades")?.iter().enumerate() {
                let up = parse_upgrade(item, file, &mod_id, i)?;
                if let Some((_, prev)) = upgrades.get(&up.key) {
                    return Err(err(&format!("{prev} и {file}"), &up.key, "дубль ключа"));
                }
                upgrades.insert(up.key.clone(), (up, file.clone()));
            }
        }
        if let Some(list) = root.get("items") {
            for (i, item) in as_array(list, file, "items")?.iter().enumerate() {
                let def = parse_item(item, file, &mod_id, i)?;
                if let Some((_, prev)) = items.get(&def.key) {
                    return Err(err(&format!("{prev} и {file}"), &def.key, "дубль ключа"));
                }
                items.insert(def.key.clone(), (def, file.clone()));
            }
        }
        if let Some(list) = root.get("loot") {
            for (i, item) in as_array(list, file, "loot")?.iter().enumerate() {
                let (key, table) = parse_loot(item, file, &mod_id, i)?;
                if let Some((_, prev)) = loot.get(&key) {
                    return Err(err(&format!("{prev} и {file}"), &key, "дубль ключа"));
                }
                loot.insert(key, (table, file.clone()));
            }
        }
        if let Some(list) = root.get("levels") {
            for (i, item) in as_array(list, file, "levels")?.iter().enumerate() {
                let key = format!("levels #{i}");
                let at = item
                    .get("at")
                    .and_then(|v| v.as_i64())
                    .ok_or_else(|| err(file, &key, "нет порога at"))?;
                if at <= 0 {
                    return Err(err(file, &key, "порог at должен быть > 0"));
                }
                // Ступень, которая не выше предыдущей, никогда не наступит:
                // это опечатка в моде, а не «две награды на одном опыте».
                if let Some(prev) = levels.last() {
                    if at <= prev.at {
                        return Err(err(
                            file,
                            &key,
                            format!("пороги обязаны строго расти: {at} после {}", prev.at),
                        ));
                    }
                }
                let effects = parse_effects(item, file, &key)?;
                levels.push(LevelDef { at, effects });
            }
        }
    }

    let enemy_keys: HashMap<String, String> = enemies
        .iter()
        .map(|(k, (_d, f))| (k.clone(), f.clone()))
        .collect();
    for wave in &waves {
        for spawn in &wave.spawns {
            if !enemy_keys.contains_key(&spawn.enemy) {
                return Err(err(
                    &wave.file,
                    &wave.key,
                    format!("битая ссылка {}", spawn.enemy),
                ));
            }
        }
    }
    for (key, (enemy, file)) in &enemies {
        if let Some(hit) = &enemy.on_hit {
            if !effects.contains_key(hit) {
                return Err(err(file, key, format!("битая ссылка {hit}")));
            }
        }
    }

    // Класс выбран по ключу — обязан существовать, а его заклинания обязаны
    // ссылаться на уже собранный реестр. Класс, заданный кривым ключом, —
    // опечатка в моде, а не повод молча играть без стартового набора.
    let class = match class_pick {
        None => None,
        Some((key, file)) => {
            let (def, _) = classes.get(&key).cloned().ok_or_else(|| {
                err(&file, &key, "класс не найден среди classes")
            })?;
            for spell in &def.spells {
                if !spell_keys.contains_key(spell) {
                    return Err(err(&def.file, &def.key, format!("битая ссылка {spell}")));
                }
            }
            Some(def)
        }
    };
    // `hero` — дефолт мира, класс — забег. Здесь только база: класс
    // накладывается в `stats_for`, потому что игрок выбирает его уже после
    // загрузки, и второй выбор обязан считаться от базы, а не от первого.
    let hero_hp = hero.as_ref().map(|(hp, _, _)| *hp).unwrap_or(DEFAULT_HERO_HP);
    let hero_speed = hero.as_ref().map(|(_, speed, _)| *speed).unwrap_or(0);


    Ok(Content {
        spells,
        enemies: enemies.into_iter().map(|(k, (d, _))| (k, d)).collect(),
        waves,
        upgrades: upgrades.into_iter().map(|(k, (d, _))| (k, d)).collect(),
        items: items.into_iter().map(|(k, (d, _))| (k, d)).collect(),
        loot: loot.into_iter().map(|(k, (d, _))| (k, d)).collect(),
        effects: effects.into_iter().map(|(k, (d, _))| (k, d)).collect(),
        hero_hp,
        hero_speed,
        seed: seed.map(|(n, _)| n).unwrap_or(0),
        limits,
        look,
        mods: {
            let mut list: Vec<ModRef> = mods
                .into_iter()
                .map(|(id, (version, _))| ModRef { id, version })
                .collect();
            list.sort_by(|a, b| a.id.cmp(&b.id));
            list
        },
        classes: {
            let mut list: Vec<ClassDef> = classes.into_iter().map(|(_, (d, _))| d).collect();
            // По ключу, а не в порядке обхода `HashMap`: меню выбора обязано
            // выглядеть одинаково при каждом запуске.
            list.sort_by(|a, b| a.key.cmp(&b.key));
            list
        },
        class,
        levels,
    })
}

impl Content {
    /// Статы героя для класса: класс главнее базы, но только теми полями,
    /// которые объявил. `None` — забег без класса, чистая база.
    pub fn stats_for(&self, class: Option<&ClassDef>) -> (i32, i32) {
        let hp = class.and_then(|c| c.hp).unwrap_or(self.hero_hp);
        let speed = class.and_then(|c| c.speed).unwrap_or(self.hero_speed);
        (hp, speed)
    }

    /// Играть другой класс, чем записан в контенте.
    ///
    /// Выбор класса идёт ДО старта забега: игрок видит `classes` и передаёт
    /// ключ, а бой собирается уже с ним. Ключ, которого нет в контенте, —
    /// отказ с его именем, а не молчаливая игра прежним классом.
    pub fn with_class(mut self, key: &str) -> Result<Self, LoadError> {
        let def = self
            .classes
            .iter()
            .find(|c| c.key == key)
            .cloned()
            .ok_or_else(|| err("класс", key, "класс не найден среди classes"))?;
        self.class = Some(def);
        Ok(self)
    }
}

fn as_array<'a>(v: &'a Value, file: &str, what: &str) -> Result<&'a Vec<Value>, LoadError> {
    v.as_array()
        .ok_or_else(|| err(file, what, format!("{what} должен быть массивом")))
}

fn key_of(item: &Value, file: &str, mod_id: &str, index: usize) -> Result<String, LoadError> {
    let id = item
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| err(file, &format!("#{index}"), "нет id"))?;
    if id.is_empty() || id.contains(':') {
        return Err(err(file, id, "id пустой или содержит двоеточие"));
    }
    Ok(format!("{mod_id}:{id}"))
}

fn parse_one_effect(ef: &Value, file: &str, key: &str, i: usize) -> Result<EffectSpec, LoadError> {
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
fn parse_passives(item: &Value, file: &str, key: &str) -> Result<Vec<EffectSpec>, LoadError> {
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
fn parse_drop(item: &Value, file: &str, key: &str) -> Result<Option<DropDef>, LoadError> {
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
fn parse_item(item: &Value, file: &str, mod_id: &str, index: usize) -> Result<ItemDef, LoadError> {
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
fn parse_loot(item: &Value, file: &str, mod_id: &str, index: usize) -> Result<(String, LootTable), LoadError> {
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

fn parse_effects(item: &Value, file: &str, key: &str) -> Result<Vec<EffectSpec>, LoadError> {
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

fn parse_trigger(item: &Value, file: &str, key: &str) -> Result<Trigger, LoadError> {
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

fn parse_spell(item: &Value, file: &str, mod_id: &str, index: usize) -> Result<Spell, LoadError> {
    let key = key_of(item, file, mod_id, index)?;
    Ok(Spell {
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
fn parse_projectile(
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
fn parse_brain(item: &Value, file: &str, key: &str) -> Result<Brain, LoadError> {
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

fn parse_enemy(item: &Value, file: &str, mod_id: &str, index: usize) -> Result<EnemyDef, LoadError> {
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
    Ok(EnemyDef {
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

fn parse_wave(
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
    Ok(Wave {
        key,
        file: file.to_string(),
        spawns,
        at,
        every,
        bursts,
    })
}

fn parse_upgrade(item: &Value, file: &str, mod_id: &str, index: usize) -> Result<Upgrade, LoadError> {
    let key = key_of(item, file, mod_id, index)?;
    Ok(Upgrade {
        effects: parse_effects(item, file, &key)?,
        file: file.to_string(),
        key,
    })
}
