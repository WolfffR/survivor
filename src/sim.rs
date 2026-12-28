use std::collections::HashMap;

use hecs::{Entity, World};

use crate::content::{Brain, BrainKind, Content, EffectSpec, EnemyDef, LevelDef, Spell, Trigger, Upgrade};
use crate::rng::{sub_seed, Rng};

mod expedition;
mod mastery;
pub use expedition::RunState;
pub(crate) use mastery::{Trace,Shape};
mod effects;
mod input;
mod query;
mod loot;
mod waves;
mod combat;
mod projectiles;
mod geom;

pub use geom::{swept_touching, touching, touching_with};
use geom::{advance, brain_step, cos_sin_32, hit_fraction_milli, isqrt64, step_components};


use effects::effect_table;

const CONTACT_RADIUS_DEFAULT: i32 = 1_000;

/// Потолок человекочитаемого журнала боя. Строки сверх него отбрасываются
/// пачками, а не по одной: `drain` раз в несколько сотен строк дешевле, чем
/// сдвиг вектора на каждый `push`. Последние строки — то, что нужно для
/// разбора; журнал за весь забег не читает никто.
const LOG_CAP: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ev {
    Spawn { wave: String, enemy: String },
    Hit { spell: String, target: String, damage: i32, hp_after: i32 },
    Slow { spell: String, target: String },
    Kill { enemy: String },
    Pickup { xp: i32 },
    /// С врага выпал предмет: он лежит на земле и ждёт подбора.
    ItemDropped { item: String },
    /// Предмет поднят и применён. `stacks` — сколько стаков стало.
    ItemTaken { item: String, stacks: u32 },
    /// Герой перешёл на новую ступень. `level` — номер ступени с 1, `xp` —
    /// накопленный опыт в момент перехода.
    LevelUp { level: u32, xp: i64 },
    Choice { options: Vec<String> },
    Chosen { key: String, bonus: i32 },
    Touch { damage: i32, hp_after: i32 },
    HeroDown,
    Done,
}

#[derive(Debug)]
pub struct PlayError {
    pub detail: String,
    pub key: String,
}

impl std::fmt::Display for PlayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: ключ {}", self.detail, self.key)
    }
}

impl std::error::Error for PlayError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Done,
    NeedChoice,
    Timeout,
    /// Сим стоит на паузе: тик не идёт и не копится.
    Paused,
}

struct Pos { x: i32, y: i32 }
struct Hp { cur: i32 }
struct Move { base: i32, mul_milli: i32, until: u32 }
/// Мозг на теле врага: копируется из `EnemyDef` при спавне, чтобы ходьба
/// не ходила в контент за определением на каждом тике.
#[derive(Clone, Copy)]
struct Mind { brain: Brain }
struct Tag { key: String, radius: i32 }
#[derive(Clone)]
struct OnHit { key: String, spec: EffectSpec }
struct Xp { value: i32 }

/// Предмет на земле: ждёт, пока герой дойдёт.
struct ItemDrop { key: String }
struct Hero;
struct Bonus { damage: i32 }
struct Shot { damage: i32, target: Entity }

/// Летящий снаряд. Позиция живёт в общем `Pos`, здесь — направление и время.
///
/// Направление в MILLI (1000 = полная скорость по оси): без f32, чтобы бой
/// воспроизводился от сида на любой платформе.
struct Projectile {
    damage: i32,
    dir_x_milli: i32,
    dir_y_milli: i32,
    /// Остаток пути по осям, в милли — чтобы скорость меньше 1 единицы за тик
    /// не терялась в округлении: без него снаряд со скоростью 0.5 стоял бы.
    rem_x: i64,
    rem_y: i64,
    ttl: u32,
}



struct Touch {
    damage: i32,
    /// Раз в сколько тиков бьёт. 1 — каждый тик.
    every: u32,
    /// С какого тика удар снова разрешён. 0 — сразу.
    ready: u32,
}
/// Позиция тела на начало тика. Нужна контакту: враг, который за один тик
/// перелетает героя, по конечной позиции его не касается, а по пути — касается.
#[derive(Clone, Copy)]
struct From { x: i32, y: i32 }

/// Стабильный порядковый номер врага на весь бой.
///
/// Нужен контакту: из нескольких готовых атакующих выбирается ОДИН, и выбор
/// обязан быть детерминированным. Порядок обхода `hecs` контрактом не является,
/// а `Entity` переиспользуется после despawn — оба дают «то же нажатие, другой
/// бой». Номер растёт при спавне и не переиспользуется.
#[derive(Clone, Copy)]
struct SpawnId(u32);

/// Сундук на земле: подбирается как предмет, даёт опыт пачкой.
///
/// Отдельный компонент, а не `ItemDrop`: сундук НЕ предмет инвентаря, у него
/// нет стаков и потолка — он награда за то, что герой дошёл до него.
struct Chest {
    /// Сколько опыта внутри.
    xp: i32,
    /// Тик, на котором сундук выставлен. Нужен, чтобы он прожил ХОТЯ БЫ
    /// один кадр: спавн и подбор в одном тике делали его невидимым.
    born_tick: u32,
}

/// Печать на земле: взрывается, когда враг подходит, если уже взведена.
struct Mine {
    /// Тик, с которого печать активна (до него враг не подорвёт).
    arm_at: u32,
    /// Тик, когда печать исчезает сама.
    die_at: u32,
    /// Радиус взрыва в мировых единицах.
    blast: i32,
    /// Урон по всем в радиусе взрыва.
    damage: i32,
}

struct LiveSpell {
    spell: Spell,
    next: u32,
    /// Номер выстрела этого заклинания: от него считается разброс веера
    /// дополнительных снарядов. Детерминированно (не ГСЧ), чтобы тот же сид
    /// давал тот же бой при одинаковом вводе.
    shot_index: u32,
}

type ApplyFn = fn(&mut Battle, Entity, &EffectSpec, &str);



/// Опорный интервал параметра t по одной оси: при каких `t` координата
/// `p0 + t*d` лежит в `[h - r, h + r]`.
enum Axis {
    /// Ось не ограничивает t (тело на этой оси не двигалось), ограничение выполнено.
    Any,
    /// Ось не ограничивает t, потому что ограничение нарушено при любом t.
    Never,
    /// `t` от `lo/den` до `hi/den`, `den > 0`, `lo <= hi`.
    Range { lo: i128, hi: i128, den: i128 },
}








pub struct Battle {
    world: World,
    hero: Entity,
    hero_speed: i32,
    /// Дополнительные снаряды за выстрел — цель улучшения «снаряды».
    extra_shots: i32,
    /// Потолок здоровья героя. Растёт вместе с `add_hp`: иначе полоса
    /// здоровья не имеет знаменателя, а «здоровье +20» не отличить от
    /// лечения — игрок не видит, вырос ли запас.
    hero_hp_max: i32,
    /// Что герой уже носит: предмет → стаки.
    inventory: crate::items::Inventory,
    /// Сколько врагов убито за забег. Растёт на КАЖДОЕ убийство, даже без
    /// дропа: иначе номер сдвигается и сид перестаёт воспроизводиться.
    run_state: RunState,
    viewport: (u32,u32),
    traces: Vec<Trace>,
    /// Таблицы дропа из контента: нужны в бою, чтобы ролл не ходил в контент.
    loot_tables: std::collections::HashMap<String, crate::items::LootTable>,
    /// Определения предметов: что даёт один стак и сколько стаков максимум.
    items: std::collections::HashMap<String, crate::items::ItemDef>,
    /// Скорость снаряда за тик. Берётся из спелла при выстреле; поле нужно,
    /// чтобы система полёта не ходила в контент за каждым снарядом.
    projectile_speed: i32,
    /// Прибавка к темпу стрельбы (минус к интервалу в тиках).
    interval_bonus: i32,
    hero_dir: (i32, i32),
    seed: u64,
    limits: crate::content::Limits,
    look: crate::content::Look,
    /// Ключи, показанные в текущем предложении. Читает UI, не разыгрывает заново.
    offered: Vec<String>,
    /// Заклинания контента, которые ЕЩЁ НЕ активны: включаются выбором
    /// улучшения `grant_spell`. Ключ -> описание. Нужно, чтобы три новые
    /// магии существовали в данных, но не стреляли с первого тика: иначе
    /// игрок получал бы всё сразу и выбор терял смысл.
    dormant_spells: HashMap<String, Spell>,
    /// Номер предложения: свой поток случайности на каждое.
    choice_index: u64,
    tick: u32,
    spells: Vec<LiveSpell>,
    enemies: HashMap<String, EnemyDef>,
    waves: Vec<crate::content::Wave>,
    upgrades: HashMap<String, Upgrade>,
    named: HashMap<String, EffectSpec>,
    wave_index: usize,
    /// Сколько порций спавна каждой волны уже вышло. Поток (`every`) идёт
    /// по одной порции за раз; волна без `every` — одна порция на всю жизнь.
    fired: Vec<u32>,
    pending: bool,
    /// Сколько выборов заработано и ещё не потрачено. Ступень опыта даёт
    /// один; меню тратит один. Очередь, а не флаг: крупная орба может
    /// перекрыть две ступени, и второй выбор терять нельзя.
    pending_choices: u32,
    chose: bool,
    /// Сколько врагов вышло за бой. Идентификатор паузы между ступенями:
    /// по нему видно, что предложение на ЭТОЙ паузе уже открывали.
    spawned_so_far: u32,
    /// Тики, на которых в забеге появляются сундуки (2-3 штуки).
    ///
    /// Расписание считается ОДИН раз при сборке боя от сида: разбиваем окно
    /// 20..180 секунд на N равных частей и берём по одной точке в каждой.
    /// Так два сундука не выпадают подряд на границе окон, а число попадает
    /// в просьбу «2-3 за 3-4 минуты». Детерминизм: тот же сид — те же тики.
    chest_ticks: Vec<u32>,
    /// Сколько сундуков уже выставлено (индекс в `chest_ticks`).
    chest_next: usize,
    /// Глобальная отсрочка контактного урона герою.
    ///
    /// Было: у каждого врага свой `Touch.ready`, и урон СУММИРОВАЛСЯ со всех
    /// готовых. При 14 врагах в контакте замер дал 4.6 урона за касание, и
    /// забег жил 39 секунд из заявленных 4 волн (последняя на 80-й секунде).
    /// Толпа давала почти линейный рост входящего DPS: чем больше врагов
    /// прилипло, тем быстрее смерть, — а выйти из толпы нечем.
    ///
    /// Теперь контакт — ОДНО читаемое событие: один атакующий (минимальный
    /// `SpawnId`, чтобы выбор был детерминирован), не больше `CONTACT_DAMAGE_CAP`
    /// урона, и отсрочка на `CONTACT_GUARD_TICKS` для всех. Толпа перестаёт
    /// умножать урон, у игрока появляется окно выйти.
    contact_ready: u32,
    /// Чему был равен `spawned_so_far`, когда на паузе открывали выбор.
    offered_at_spawned: Option<u32>,
    /// Волна, на зачистке которой выбор уже открывался. Нужен режиму
    /// `limits.choice_per_wave`: `chose` хранит только «выбор был хоть раз».
    done: bool,
    /// Сим стоит: тик не идёт и, главное, не копится.
    paused: bool,
    /// Ввод заблокирован. Отдельный флаг от паузы: бой может идти,
    /// пока палец занят меню или мини-игрой.
    input_blocked: bool,
    pub events: Vec<Ev>,
    /// Человекочитаемый журнал боя — КОЛЬЦЕВОЙ.
    ///
    /// Было `Vec<String>` без потолка: каждая строка — аллокация, и на забеге
    /// в 20 минут (72 000 тиков) это десятки тысяч живых строк, которые никто
    /// не читает целиком. Теперь держим последние `LOG_CAP` строк: журнал
    /// остаётся полезным (последние события — то, что нужно для разбора),
    /// а память не растёт с длиной забега. Замер: 700 строк к тику 3000.
    pub log: Vec<String>,
    effects: HashMap<&'static str, ApplyFn>,
    /// Ключ выбранного класса забега. None — контент без классов.
    class_key: Option<String>,
    /// Таблица уровней героя (данные мода). Пусто — уровней нет, и опыт
    /// копится впустую, как было до этой механики.
    levels: Vec<LevelDef>,
    /// Накопленный опыт за забег. Орбы подбирались и раньше, но сумма
    /// нигде не хранилась: опыт был событием, а не прогрессом.
    xp: i64,
    /// Сколько ступеней уже пройдено (`0..=levels.len()`). Индекс в `levels`,
    /// а не номер уровня: порог следующей ступени — `levels[self.level].at`.
    level: usize,
    /// Порции волн, которые не влезли в пул и ждут места.
    ///
    /// Было: превышение `limits.max_alive` возвращало ОШИБКУ, и забег умирал
    /// навсегда — в логе телефона `drawArgb код 6 truck=2640..3403`, после
    /// чего цикл вставал. На живом контенте это тик 3135: 4 волны просят 545
    /// врагов при пределе 128, и третья волна просто не могла выйти.
    /// Теперь порция не теряется и не рушит бой, а ждёт свободного слота:
    /// волна идёт по расписанию, спавн отстаёт, контракт `alive <= max_alive`
    /// выполняется. Очередь ограничена сверху (см. `SPAWN_QUEUE_CAP`), чтобы
    /// «враги не убиваются» не превращалось в бесконечный поток очереди.
    spawn_queue: std::collections::VecDeque<(usize, u32, u32)>,
}

/// Всё, что нужно бою, чтобы продолжить забег с сохранённого состояния.
///
/// Объявлено здесь, в нижнем слое, а не в `save`: иначе `sim` пришлось бы
/// знать о слое хранения, и таблицы сейва диктовали бы форму боя. Обратное
/// направление верное: `save` заполняет этот снимок из файла и сериализует
/// его обратно. Формат файла — дело `save`, форма состояния — дело `sim`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub run_state: RunState,
    pub tick: u32,
    pub hero_hp: i32,
    pub hero_x: i32,
    pub hero_y: i32,
    pub bonus: i32,
    pub choice_serial: u64,
    pub wave_index: usize,
    pub fired: Vec<u32>,
    pub spawned_so_far: u32,
    pub chose: bool,
    /// Когда выстрелит каждое интервальное заклинание: ключ и абсолютный тик.
    pub spells: Vec<(String, u32)>,
    pub xp: i64,
    pub level: u32,
    /// Класс, которым играется забег (`mod:id`).
    pub class: Option<String>,
}

impl Battle {
    pub fn new(content: Content) -> Result<Self, PlayError> {
        Self::build(content, true)
    }

    /// Собрать бой и продолжить его с сейва.
    ///
    /// `new` начинает забег с нуля: стартовая волна спавнится, пассивки класса
    /// применяются. При загрузке обе вещи уже позади — волна могла быть пройдена,
    /// а бонус урона записан числом, — поэтому спавн и пассивки пропускаются, а
    /// состояние (тик, волна, порции, заклинания) ставится из сейва.
    ///
    /// Без этого «сейв» не восстанавливал ничего: загрузка начинала забег
    /// заново и заново спавнила уже пройденные волны.
    pub fn resume(content: Content, snap: &Snapshot) -> Result<Self, PlayError> {
        // Класс забега берётся из сейва, а не из контента: игрок мог выбрать
        // другого, и продолжение чужим классом отдало бы ему не те статы и не
        // тот набор заклинаний — без единого признака подмены.
        let content = match &snap.class {
            Some(key) => content.with_class(key).map_err(|e| PlayError {
                detail: "в контенте нет класса из сейва".into(),
                key: format!("{key} ({})", e.detail),
            })?,
            None => content,
        };
        let mut battle = Self::build(content, false)?;
        battle.apply_snapshot(snap)?;
        Ok(battle)
    }

    fn build(content: Content, start: bool) -> Result<Self, PlayError> {
        if content.waves.is_empty() {
            return Err(PlayError { detail: "нет волн".into(), key: "-".into() });
        }
        let mut world = World::new();
        // Статы героя — база контента, переопределённая выбранным классом.
        // Считается здесь, а не при загрузке: класс выбирает игрок, и второй
        // выбор обязан считаться от базы, а не от предыдущего класса.
        let (hero_hp, hero_speed) = content.stats_for(content.class.as_ref());
        let hero = world.spawn((Pos { x: 0, y: 0 }, Hp { cur: hero_hp }, Hero, Bonus { damage: 0 }));
        let effects = effect_table();
        // Пассивки класса — те же эффекты, что и у улучшений, и применяются
        // к герою до первого спавна: класс задаёт стартовые статы данными,
        // а не веткой в коде.
        let passives = content
            .class
            .as_ref()
            .map(|c| (c.key.clone(), c.passives.clone()))
            .unwrap_or_default();
        let class_key = content.class.as_ref().map(|c| c.key.clone());
        // Заполняется в блоке `spells:` ниже: то, что не активно, можно
        // включить выбором (`grant_spell`).
        let mut dormant: HashMap<String, Spell> = HashMap::new();
        // Расписание сундуков от СИДА. Свой поток случайности ("chests"),
        // чтобы число волн или выстрелов не сдвигало их появление.
        let mut chest_rng = Rng::new(sub_seed(content.seed, "chests", 0));
        let chest_count = 2 + (chest_rng.next_u64() % 2) as usize; // 2 или 3
        let hz = content.limits.tick_hz.max(1) as u64;
        let from = 20u64 * hz as u64; // 20 секунд
        let to = 180u64 * hz as u64; // 180 секунд
        let span = (to - from) / chest_count as u64;
        let mut chest_ticks: Vec<u32> = Vec::with_capacity(chest_count);
        for i in 0..chest_count {
            let a = from + span * i as u64;
            let b = a + span;
            // Четверть окна с каждой стороны: не на границе.
            let q = span / 4;
            let lo = a + q;
            let hi = b.saturating_sub(q).max(lo + 1);
            let t = lo + (chest_rng.next_u64() % (hi - lo).max(1));
            chest_ticks.push(t.min(u32::MAX as u64) as u32);
        }
        let mut battle = Self {
            world,
            hero,
            hero_speed,
            extra_shots: 0,
            hero_hp_max: hero_hp,
            inventory: crate::items::Inventory::default(),
            run_state: RunState::default(),
            viewport: (1080,1920),
            traces: Vec::new(),
            loot_tables: content.loot,
            items: content.items,
            projectile_speed: 6,
            interval_bonus: 0,
            hero_dir: (0, 0),
            seed: content.seed,
            limits: content.limits,
            look: content.look,
            offered: Vec::new(),
            // Пусто: `dormant` заполняется в блоке `spells:` НИЖЕ по литералу,
            // поэтому здесь копия была бы пустой. Присваивается после сборки.
            dormant_spells: HashMap::new(),
            chest_ticks,
            chest_next: 0,
            choice_index: 0,
            tick: 0,
            spells: {
                // Стартовый набор класса сужает список заклинаний боя. Класс
                // без списка (или его отсутствие) оставляет все заклинания
                // контента — прежнее поведение.
                let allowed = content
                    .class
                    .as_ref()
                    .map(|c| c.spells.clone())
                    .unwrap_or_default();
                // Заклинание с `dormant: true` НЕ стреляет до выбора
                // улучшения `grant_spell`. Так три новые магии лежат в
                // данных, но не даются на старте.
                let mut active = Vec::new();
                dormant = HashMap::new();
                for spell in content.spells {
                    let in_class = allowed.is_empty() || allowed.iter().any(|k| k == &spell.key);
                    if !in_class || spell.dormant {
                        dormant.insert(spell.key.clone(), spell);
                        continue;
                    }
                    let next = match spell.trigger {
                        Trigger::Interval { every } => every,
                        _ => 0,
                    };
                    active.push(LiveSpell { spell, next, shot_index: 0 });
                }
                active
            },
            enemies: content.enemies,
            waves: content.waves,
            upgrades: content.upgrades,
            named: content.effects,
            wave_index: 0,
            fired: Vec::new(),
            pending: false,
            pending_choices: 0,
            chose: false,
            spawned_so_far: 0,
            contact_ready: 0,
            offered_at_spawned: None,
            done: false,
            paused: false,
            input_blocked: false,
            events: Vec::new(),
            log: Vec::new(),
            effects,
            class_key,
            levels: content.levels,
            xp: 0,
            level: 0,
            spawn_queue: std::collections::VecDeque::new(),
        };
        battle.fired = vec![0; battle.waves.len()];
        // Спящие магии — ПОСЛЕ литерала: блок `spells:` заполнил `dormant`
        // уже во время сборки, и здесь его значение наконец попадает в бой.
        battle.dormant_spells = dormant;
        if !start {
            return Ok(battle);
        }
        {
            let (key, list) = passives;
            for ef in &list {
                battle.apply(battle.hero, ef, &key)?;
            }
        }
        // Волна с `at` ждёт своего тика; без `at` — старое поведение, старт сразу.
        if battle.waves[0].at.is_none() {
            battle.fired[0] = 1;
            battle.spawn_wave_burst(0, 0)?;
        }
        Ok(battle)
    }

    /// Поставить бой в состояние из сейва: тик, герой, бонус, прогресс волн и
    /// расписание заклинаний.
    ///
    /// Проверяется то, что могло разъехаться между контентом и сейвом: сейв
    /// помнит больше волн, чем есть сейчас, или заклинание по ключу пропало.
    /// Молча начинать забег с нуля в этом случае нельзя — игрок потеряет
    /// прогресс и не узнает почему.
    fn apply_snapshot(&mut self, snap: &Snapshot) -> Result<(), PlayError> {
        if snap.fired.len() > self.waves.len() {
            return Err(PlayError {
                detail: format!(
                    "в сейве {} порций волн, а в контенте {} волн",
                    snap.fired.len(),
                    self.waves.len()
                ),
                key: "save.waves".into(),
            });
        }
        if snap.wave_index > self.waves.len() - 1 {
            return Err(PlayError {
                detail: format!(
                    "сейв на волне {}, а волн в контенте {}",
                    snap.wave_index + 1,
                    self.waves.len()
                ),
                key: "save.waves".into(),
            });
        }
        self.tick=snap.tick;
        self.run_state=snap.run_state.clone();
        for (key, next) in &snap.spells {
            if let Some(spell)=self.dormant_spells.remove(key){
                self.spells.push(LiveSpell{spell,next:*next,shot_index:0});
            }
            if let Some((7,Some(i)))=self.run_state.ranks.get(key).copied() {
                self.equip(key,i)?;
            }
            let live = self
                .spells
                .iter_mut()
                .find(|s| &s.spell.key == key)
                .ok_or_else(|| PlayError {
                    detail: "в контенте нет заклинания из сейва".into(),
                    key: key.clone(),
                })?;
            live.next = *next;
        }

        self.tick = snap.tick;
        self.wave_index = snap.wave_index;
        self.fired = snap.fired.clone();
        self.fired.resize(self.waves.len(), 0);
        self.spawned_so_far = snap.spawned_so_far;
        self.chose = snap.chose;
        self.choice_index = snap.choice_serial;
        self.restore_expedition()?;
        self.offered_at_spawned = None;
        self.done = false;

        if let Ok(mut pos) = self.world.get::<&mut Pos>(self.hero) {
            pos.x = snap.hero_x;
            pos.y = snap.hero_y;
        }
        if let Ok(mut hp) = self.world.get::<&mut Hp>(self.hero) {
            hp.cur = snap.hero_hp;
        }
        if let Ok(mut bonus) = self.world.get::<&mut Bonus>(self.hero) {
            bonus.damage = snap.bonus;
        }
        self.set_progress(snap.xp, snap.level)?;
        self.hero_dir = (0, 0);
        Ok(())
    }





    pub fn step_once(&mut self) -> Result<(), PlayError> {
        self.step()
    }











































    fn step(&mut self) -> Result<(), PlayError> {
        // Пауза: тик стоит. Никакой очереди пропущенных тиков не существует —
        // после снятия паузы бой идёт с того же номера тика.
        if self.paused || (self.period()>0 && (self.done || self.pending)) {
            return Ok(());
        }
        self.tick += 1;
        self.traces.retain(|t| t.end>self.tick);
        self.begin_trial();
        self.spawn_due_waves()?;
        // Отложенные порции — ПОСЛЕ плановых: слоты освободил reap прошлого
        // тика, и голодная волна должна получить их первой.
        self.drain_spawn_queue()?;
        self.resolve_shots()?;
        // Полёт РАНЕЕ созданных снарядов — до выстрела новых. Обратный порядок
        // дал бы попадание в тик рождения, то есть мгновенный урон.
        self.fly_projectiles()?;
        self.fire_intervals()?;
        self.move_hero();
        if !self.hidden() { self.move_enemies(); }
        self.explore()?;
        // Подбор ПЕРЕД reap: reap кладёт в мир предметы этого тика, и они
        // обязаны прожить кадр на земле. Подбор после reap поднимал их в
        // тот же тик — при убийстве «в упор» игрок предмета не видел.
        self.collect_items()?;
        // Сундуки — до подбора: выставленный на этом тике сундук игрок
        // увидит на земле, а не получит мгновенно.
        self.spawn_due_chests();
        // Печати взрываются ПОСЛЕ движения: враг успел на них наступить.
        // До reap — чтобы убитый взрывом враг попал в общий разбор и дал опыт.
        self.detonate_mines();
        self.reap()?;
        self.finish_trial();
        if !self.hidden() { self.apply_contact()?; }
        if self.done {
            return Ok(());
        }
        self.collect_orbs()?;
        if self.period()>0 && self.tick==self.limits.tick_hz.saturating_mul(2) {
            self.pending_choices+=1;
        }
        self.check_choice_from_xp();
        self.check_choice_timer();
        self.check_clear()?;
        Ok(())
    }











    fn fire_intervals(&mut self) -> Result<(), PlayError> {
        let due: Vec<usize> = self
            .spells
            .iter()
            .enumerate()
            .filter(|(_, s)| matches!(s.spell.trigger, Trigger::Interval { .. }) && self.tick >= s.next)
            .map(|(i, _)| i)
            .collect();
        // Цель держится между выстрелами одного тика, пока жива.
        //
        // Раньше `nearest_living()` звался НА КАЖДОЕ заклинание — O(N) на
        // выстрел. При 64 заклинаниях и 10k врагов тик стоил 1643 мкс
        // (замер: `SPELLS=64 examples/prof_spells.rs`). Внутри тика позиции
        // не меняются (движение идёт позже), поэтому живой ближайший остаётся
        // ближайшим, и повторный проход по миру — чистая работа впустую.
        // Пересчёт нужен только когда цель погибла, а это бывает не каждый тик.
        let mut cached: Option<Entity> = None;
        for idx in due {
            let base_every = match self.spells[idx].spell.trigger {
                Trigger::Interval { every } => every,
                _ => continue,
            };
            // СКОРОСТРЕЛЬНОСТЬ. Поле `interval_bonus` копилось улучшением и
            // НИКЕМ не читалось: игрок брал «скорострельность», число росло,
            // выстрелы не учащались. Замер до правки: 0 упоминаний чтения.
            //
            // Бонус отрицательный (add_interval: -5), поэтому интервал
            // уменьшается. Нижняя граница 1 тик: интервал 0 или отрицательный
            // повесил бы цикл (условие `tick >= next` стало бы истинным всегда).
            let floor = if self.period()>0 { (base_every/3).max(1) } else { 1 };
            let every = (base_every as i64 + self.interval_bonus as i64).max(floor as i64) as u32;
            self.spells[idx].next = self.tick + every;
            let target = match cached {
                Some(t) if self.is_alive(t) => t,
                _ => {
                    let Some(t) = self.nearest_living() else { continue };
                    cached = Some(t);
                    t
                }
            };
            let mut effects = self.spells[idx].spell.effects.clone();
            let key = self.spells[idx].spell.key.clone();
            let rank = self.rank(&key);
            if rank>1 && self.spells[idx].spell.perks.len()==2 && rank<7 {
                for ef in &mut effects {
                    ef.amount = ef.amount.saturating_mul(100 + (rank as i32-1)*25)/100;
                    ef.radius = ef.radius.saturating_mul(100 + (rank as i32-1)*6)/100;
                }
            }
            if self.period()>0 {
                for ef in &mut effects {
                    if ef.kind!="damage" && ef.amount>0 && !ef.kind.starts_with("add_") {
                        ef.amount=ef.amount.saturating_add(self.bonus());
                    }
                }
            }
            match self.spells[idx].spell.projectile {
                Some(pdef) => {
                    // Снаряд летит, урон будет при попадании. Направление —
                    // на цель в момент выстрела, дальше прямо: цель может уйти.
                    let damage: i32 = effects
                        .iter()
                        .filter(|e| e.kind == "damage")
                        .map(|e| e.amount)
                        .sum();
                    let damage = if self.period()>0 { damage+self.bonus() } else {damage};
                    if damage > 0 {
                        // ДОПОЛНИТЕЛЬНЫЕ СНАРЯДЫ. `extra_shots` копился
                        // улучшением и не читался — «+снаряд» не давал ничего.
                        // Стреляем веером: основной в цель, остальные
                        // разнесены по кругу детерминированно (по номеру
                        // выстрела), без ГСЧ, чтобы тот же сид давал тот же бой.
                        self.spawn_projectile(target, damage, pdef)?;
                        let extra = self.extra_shots.max(0).min(8);
                        if extra > 0 {
                            let i = self.spells[idx].shot_index;
                            self.spells[idx].shot_index = i.wrapping_add(1);
                            self.spawn_projectile_fan(target, damage, pdef, extra, i)?;
                        }
                    }
                }
                None => {
                    for ef in &effects {
                        self.apply(target, ef, &key)?;
                    }
                    self.emit_hit(target)?;
                    self.apply_on_hit(target)?;
                }
            }
        }
        Ok(())
    }






    fn move_enemies(&mut self) {
        let tick = self.tick;
        let (hx, hy) = self.hero_pos();
        let expedition=self.period()>0;
        for (_e, (pos, mv, from, mind)) in
            self.world.query_mut::<(&mut Pos, &Move, &mut From, &Mind)>()
        {
            let speed = if tick < mv.until {
                mv.base * mv.mul_milli / 1000
            } else {
                mv.base
            };
            let (sx,sy)=if expedition && mind.brain.kind==BrainKind::Chase {
                // На диагонали прежнее округление превращало скорость 1 в 0.
                // Дробный шаг распределён по тикам.
                let dx=hx-pos.x;
                let dy=hy-pos.y;
                let len=(dx as f32).hypot(dy as f32).max(1.);
                let step=|d:i32| {
                    let v=d as f32*(speed as f32/len).min(1.);
                    (v*(tick%32+1) as f32).round() as i32-(v*(tick%32) as f32).round() as i32
                };
                (step(dx),step(dy))
            } else {brain_step(mind.brain,hx,hy,pos.x,pos.y,speed)};
            // Запоминаем «откуда» ДО шага: контакт считается по отрезку пути.
            from.x = pos.x;
            from.y = pos.y;
            pos.x += sx;
            pos.y += sy;
        }
    }
























}

#[cfg(test)]
mod expedition_tests;
