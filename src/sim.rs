use std::collections::HashMap;

use hecs::{Entity, World};

use crate::content::{Brain, BrainKind, Content, EffectSpec, EnemyDef, LevelDef, Spell, Trigger, Upgrade};
use crate::rng::{sub_seed, Rng};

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
struct Tag { key: String }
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

/// Доля пути вдоль отрезка (a -> b), на которой он впервые попадает в квадрат
/// со стороной 2r вокруг точки t. MILLI, граница включительная.
///
/// Нужен, чтобы из нескольких врагов на пути выбрать ПЕРВОГО, а не первого
/// выданного `hecs`: порядок обхода — не порядок вдоль траектории.
fn hit_fraction_milli(
    ax: i32, ay: i32, bx: i32, by: i32, tx: i32, ty: i32, r: i32,
) -> Option<u32> {
    if r < 0 {
        return None;
    }
    // enter/exit как дроби enter_n/enter_d, сравнение умножением на i128:
    // деление срезало бы касание ровно на границе.
    let (mut en, mut ed) = (0i128, 1i128);
    let (mut xn, mut xd) = (1i128, 1i128);
    let r = i128::from(r);
    for (a, b, t) in [(ax, bx, tx), (ay, by, ty)] {
        let a = i128::from(a);
        let d = i128::from(b) - a;
        let rel = i128::from(t) - a;
        if d == 0 {
            // Отрезок перпендикулярен оси: либо стоит в полосе, либо промах.
            if rel.abs() > r {
                return None;
            }
            continue;
        }
        let center = rel * d.signum();
        let lo = (center - r, d.abs());
        let hi = (center + r, d.abs());
        if lo.0 * ed > en * lo.1 {
            en = lo.0;
            ed = lo.1;
        }
        if hi.0 * xd < xn * hi.1 {
            xn = hi.0;
            xd = hi.1;
        }
        if en * xd > xn * ed {
            return None;
        }
    }
    Some(((1000 * en) / ed) as u32)
}

/// Целочисленный квадратный корень (метод Ньютона). Нужен для нормализации
/// направления без f32: `f32::sqrt` даёт разное округление на разных
/// платформах, и «тот же сид — тот же бой» перестаёт держаться.
fn isqrt64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

/// Шаг полёта по одной оси: целая часть откладывается в позицию, дробная
/// остаётся в остатке. Так скорость 0.5 за тик даёт сдвиг на 1 через тик,
/// а не ноль навсегда.
fn advance(pos: i32, rem: i64, dir_milli: i32, speed: i32) -> (i32, i64) {
    let delta = rem + i64::from(dir_milli) * i64::from(speed);
    let next = i64::from(pos) + delta / 1000;
    let clamped = next.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    (clamped as i32, if next == clamped { delta % 1000 } else { 0 })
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

/// Соприкасаются ли два тела по конечным позициям тика.
/// Граница включительная: ровно на расстоянии CONTACT_RADIUS_DEFAULT по каждой оси — уже касание.
/// Это вариант с радиусом по умолчанию; бой использует `touching_with` и берёт
/// радиус из контента.
pub fn touching(ax: i32, ay: i32, bx: i32, by: i32) -> bool {
    touching_with(ax, ay, bx, by, CONTACT_RADIUS_DEFAULT)
}

/// То же, но с явным радиусом касания.
pub fn touching_with(ax: i32, ay: i32, bx: i32, by: i32, radius: i32) -> bool {
    (ax - bx).abs() <= radius && (ay - by).abs() <= radius
}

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

/// cos и sin для 32 направлений, масштаб 1000. Целочисленно и точно:
/// таблица, а не f32, чтобы тот же сид давал те же точки на любой машине.
fn cos_sin_32(dir: i32) -> (i32, i32) {
    const COS: [i32; 32] = [
        1000, 981, 924, 831, 707, 556, 383, 195,
        0, -195, -383, -556, -707, -831, -924, -981,
        -1000, -981, -924, -831, -707, -556, -383, -195,
        0, 195, 383, 556, 707, 831, 924, 981,
    ];
    const SIN: [i32; 32] = [
        0, 195, 383, 556, 707, 831, 924, 981,
        1000, 981, 924, 831, 707, 556, 383, 195,
        0, -195, -383, -556, -707, -831, -924, -981,
        -1000, -981, -924, -831, -707, -556, -383, -195,
    ];
    let i = (dir.rem_euclid(32)) as usize;
    (COS[i], SIN[i])
}

fn axis_interval(p0: i64, d: i64, h: i64, r: i64) -> Axis {
    if d == 0 {
        return if (h - p0).abs() <= r { Axis::Any } else { Axis::Never };
    }
    // p0 + t*d ∈ [h-r, h+r]. При d > 0: t ∈ [(h-r-p0)/d, (h+r-p0)/d].
    // При d < 0 обе границы делятся на отрицательное: интервал переворачивается,
    // удобнее домножить числители и знаменатель на -1 и работать с d > 0.
    let (a, b, den) = if d > 0 {
        (h - p0 - r, h - p0 + r, d)
    } else {
        (p0 - h - r, p0 - h + r, -d)
    };
    Axis::Range { lo: a as i128, hi: b as i128, den: den as i128 }
}

/// Касается ли тело, прошедшее за тик из `(x0,y0)` в `(x1,y1)`, героя в `(hx,hy)`.
///
/// Квадрат касания (как у `touching_with`), а не круг: пока шаг нулевой,
/// результат обязан совпадать с точечной проверкой байт в байт, иначе правка
/// молча меняет уже сданное поведение контакта.
pub fn swept_touching(
    hx: i32,
    hy: i32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    radius: i32,
) -> bool {
    let (hx, hy) = (hx as i64, hy as i64);
    let r = radius as i64;
    let x = axis_interval(x0 as i64, x1 as i64 - x0 as i64, hx, r);
    let y = axis_interval(y0 as i64, y1 as i64 - y0 as i64, hy, r);
    let (mut lo_n, mut lo_d) = (0i128, 1i128);
    let (mut hi_n, mut hi_d) = (1i128, 1i128);
    for ax in [x, y] {
        match ax {
            Axis::Never => return false,
            Axis::Any => {}
            Axis::Range { lo, hi, den } => {
                if lo * lo_d > lo_n * den {
                    lo_n = lo;
                    lo_d = den;
                }
                if hi * hi_d < hi_n * den {
                    hi_n = hi;
                    hi_d = den;
                }
            }
        }
    }
    lo_n * hi_d <= hi_n * lo_d
}

/// Шаг по осям: по оси ровно speed, по диагонали нормированно (1/√2 ≈ 7071/10000),
/// чтобы длина шага не зависела от направления.
/// Шаг врага за один тик по его мозгу.
///
/// Мозг решает направление, скорость остаётся общей для всех мозгов —
/// поэтому `keep` не быстрее `chase` при одинаковой `speed`.
///
/// `keep` держит дистанцию `range` по квадрату, как и вся геометрия движка:
/// пока расстояние по оси больше `range`, враг подходит; пока меньше —
/// отходит. Шаг ОБРЕЗАЕТСЯ бюджетом `| |d| - range |`, иначе враг со
/// скоростью больше остатка перелетает границу и начинает дёргаться
/// туда-обратно каждый тик (амплитуда ровно `speed`). На самой границе
/// бюджет нулевой, и враг стоит — это и есть «держит дистанцию».
///
/// У `chase` обрезки нет: там прежнее поведение обязано совпасть байт в байт,
/// а перелёт героя закрыт контактом по отрезку, а не шагом.
fn brain_step(brain: Brain, hx: i32, hy: i32, x: i32, y: i32, speed: i32) -> (i32, i32) {
    match brain.kind {
        BrainKind::Chase => step_components((hx - x).signum(), (hy - y).signum(), speed),
        BrainKind::Keep => {
            let dx = hx - x;
            let dy = hy - y;
            let (sx, sy) = step_components(
                keep_axis(dx, brain.range),
                keep_axis(dy, brain.range),
                speed,
            );
            (
                clamp_to_budget(sx, (dx.abs() - brain.range).abs()),
                clamp_to_budget(sy, (dy.abs() - brain.range).abs()),
            )
        }
    }
}

/// Направление к границе `range` по одной оси: 0 — уже на границе.
fn keep_axis(delta: i32, range: i32) -> i32 {
    let d = delta.abs();
    if d > range {
        delta.signum()
    } else if d < range {
        -delta.signum()
    } else {
        0
    }
}

/// Урезать шаг по оси до бюджета, не переворачивая направление.
fn clamp_to_budget(step: i32, budget: i32) -> i32 {
    let mag = step.abs().min(budget.max(0));
    step.signum() * mag
}

fn step_components(dx: i32, dy: i32, speed: i32) -> (i32, i32) {
    if dx != 0 && dy != 0 {
        let c = speed * 7071 / 10000;
        (dx * c, dy * c)
    } else {
        (dx * speed, dy * speed)
    }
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
    kill_index: u64,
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
            kill_index: 0,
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
        for (key, next) in &snap.spells {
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
        self.pending = false;
        self.offered.clear();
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

    pub fn step_once(&mut self) -> Result<(), PlayError> {
        self.step()
    }

    /// Родить летящий снаряд в сторону цели.
    ///
    /// Направление считается один раз, целыми в MILLI: длина нормализуется
    /// вручную, без f32, чтобы тот же сид давал тот же полёт на любой машине.
    /// Веер дополнительных снарядов — детерминированно, без ГСЧ.
    ///
    /// Поворот направления на 90°/180°/270° — это обмен и смена знака
    /// компонент, то есть ТОЧНО и без sin/cos. Так веер одинаков на всех
    /// платформах при одном сиде, а `shot_index` разносит залпы по кругу,
    /// чтобы дополнительные снаряды не летели всегда в одну и ту же сторону.
    fn spawn_projectile_fan(
        &mut self,
        target: Entity,
        damage: i32,
        pdef: crate::content::ProjectileDef,
        extra: i32,
        shot_index: u32,
    ) -> Result<(), PlayError> {
        let Ok(hero) = self.world.get::<&Pos>(self.hero) else {
            return Ok(());
        };
        let (hx, hy) = (hero.x, hero.y);
        drop(hero);
        let Ok(tp) = self.world.get::<&Pos>(target) else {
            return Ok(());
        };
        let (dx, dy) = (tp.x - hx, tp.y - hy);
        drop(tp);
        let len = isqrt64((dx as i64 * dx as i64 + dy as i64 * dy as i64) as u64);
        let (bx, by) = if len == 0 {
            (1000, 0)
        } else {
            (
                ((dx as i64) * 1000 / len as i64) as i32,
                ((dy as i64) * 1000 / len as i64) as i32,
            )
        };
        for k in 0..extra {
            // Каждый дополнительный снаряд — поворот на 90° шагами.
            // Поворот (x, y) на 90° по часовой: (y, -x).
            let mut vx = bx;
            let mut vy = by;
            let turns = 1 + ((shot_index as i32 + k) % 3);
            for _ in 0..turns {
                let nx = vy;
                let ny = -vx;
                vx = nx;
                vy = ny;
            }
            self.projectile_speed = pdef.speed;
            self.world.spawn((
                Pos { x: hx, y: hy },
                Projectile {
                    damage,
                    dir_x_milli: vx,
                    dir_y_milli: vy,
                    rem_x: 0,
                    rem_y: 0,
                    ttl: pdef.ttl,
                },
            ));
        }
        Ok(())
    }

    /// Родить летящий снаряд в сторону цели.
    ///
    /// Направление считается один раз, целыми в MILLI: длина нормализуется
    /// вручную, без f32, чтобы тот же сид давал тот же полёт на любой машине.
    fn spawn_projectile(
        &mut self,
        target: Entity,
        damage: i32,
        pdef: crate::content::ProjectileDef,
    ) -> Result<(), PlayError> {
        let Ok(hero) = self.world.get::<&Pos>(self.hero) else {
            return Ok(());
        };
        let (hx, hy) = (hero.x, hero.y);
        drop(hero);
        let Ok(tp) = self.world.get::<&Pos>(target) else {
            return Ok(());
        };
        let (dx, dy) = (tp.x - hx, tp.y - hy);
        drop(tp);
        // Нормализация целыми: len = sqrt(dx^2+dy^2) через целочисленный корень,
        // чтобы не зависеть от f32-округления.
        let len = isqrt64((dx as i64 * dx as i64 + dy as i64 * dy as i64) as u64);
        let (dir_x, dir_y) = if len == 0 {
            // Цель ровно на герое: стреляем вправо, чтобы снаряд не стоял.
            (1000, 0)
        } else {
            (
                ((dx as i64) * 1000 / len as i64) as i32,
                ((dy as i64) * 1000 / len as i64) as i32,
            )
        };
        self.projectile_speed = pdef.speed;
        self.world.spawn((
            Pos { x: hx, y: hy },
            Projectile {
                damage,
                dir_x_milli: dir_x,
                dir_y_milli: dir_y,
                rem_x: 0,
                rem_y: 0,
                ttl: pdef.ttl,
            },
        ));
        Ok(())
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

    fn move_hero(&mut self) {
        let (dx, dy) = self.hero_dir;
        if dx == 0 && dy == 0 {
            return;
        }
        let (sx, sy) = step_components(dx, dy, self.hero_speed);
        let Ok(mut pos) = self.world.get::<&mut Pos>(self.hero) else {
            return;
        };
        pos.x += sx;
        pos.y += sy;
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

    /// Восстановить опыт и номер ступени из сейва.
    fn set_progress(&mut self, xp: i64, level: u32) -> Result<(), PlayError> {
        // Ступень выше таблицы — сейв от контента, где уровней было больше.
        // Молча обрезать нельзя: игрок потеряет уже полученные награды.
        if level as usize > self.levels.len() {
            return Err(PlayError {
                detail: format!(
                    "в сейве уровень {level}, а ступеней в контенте {}",
                    self.levels.len()
                ),
                key: "snap.level".into(),
            });
        }
        self.xp = xp;
        self.level = level as usize;
        Ok(())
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

    /// Номер текущего предложения. Растёт с каждым новым розыгрышем.
    /// UI передаёт его обратно в choose: тап по старому меню не применится.
    pub fn choice_serial(&self) -> u64 {
        self.choice_index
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
        // По зачистке — сразу следующая волна; по времени волны идут своим чередом.
        if !self.uses_time_waves() {
            self.advance()?;
        }
        Ok(())
    }

    fn step(&mut self) -> Result<(), PlayError> {
        // Пауза: тик стоит. Никакой очереди пропущенных тиков не существует —
        // после снятия паузы бой идёт с того же номера тика.
        if self.paused {
            return Ok(());
        }
        self.tick += 1;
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
        self.move_enemies();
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
        self.apply_contact()?;
        if self.done {
            return Ok(());
        }
        self.collect_orbs()?;
        self.check_choice_from_xp();
        self.check_choice_timer();
        self.check_clear()?;
        Ok(())
    }

    /// Старая семантика контакта: урон складывается со ВСЕХ готовых врагов.
    ///
    /// Живёт только для контента без `contact_guard_ticks`: старые моды и
    /// тесты фиксируют именно сумму, и менять их исход молча нельзя. Живой
    /// контент сюда не попадает — у него отсрочка задана числом.
    fn apply_contact_legacy(&mut self) -> Result<(), PlayError> {
        let (hx, hy) = self.hero_pos();
        let r_body = self.body_radius();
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
                    r_body,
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
    fn bodies_overlap(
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
    fn body_radius(&self) -> i32 {
        (self.look.hero_radius + self.look.enemy_radius).max(1)
    }

    /// Пересекался ли ПУТЬ врага за тик с телом героя.
    ///
    /// Отрезок, а не точка: враг со скоростью больше окна касания за один тик
    /// перелетает героя, и точечная проверка урона не видит. Но радиус —
    /// сумма РАДИУСОВ ТЕЛ, поэтому «пролёт» значит реальное пересечение, а не
    /// проход в километре от героя.
    fn swept_bodies_overlap(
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

    /// Выставить сундуки, чей тик наступил, и подобрать те, что рядом.
    ///
    /// Место — на кольце 90..140 вокруг ГЕРОЯ (по Опусу): близко, чтобы игрок
    /// заметил и дошёл, но не под ногами. Направление берётся из отдельного
    /// потока случайности с ключом (сид, "chestpos", номер сундука), поэтому
    /// добавление врагов или выстрелов не сдвигает позиции сундуков.
    fn spawn_due_chests(&mut self) {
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
    fn detonate_mines(&mut self) {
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

    /// Герой ли это (у него нет Tag, но есть Hero).
    fn is_hero_entity(&self, e: Entity) -> bool {
        e == self.hero
    }

    fn apply_contact(&mut self) -> Result<(), PlayError> {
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
        let r_body = self.body_radius();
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
            if !Self::swept_bodies_overlap(hx, hy, from.x, from.y, pos.x, pos.y, r_body) {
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
        let total = if self.limits.contact_damage_cap > 0 {
            damage.min(self.limits.contact_damage_cap)
        } else {
            damage
        };
        self.contact_ready = self.tick.saturating_add(self.limits.contact_guard_ticks);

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

    /// Полёт снарядов: сдвинуть, проверить отрезок пути, при попадании — урон.
    ///
    /// Цель фиксируется на выстреле и не меняется: снаряд летит прямо. Если
    /// цель ушла с траектории, снаряд пролетает мимо и умирает по ttl — это и
    /// есть разница с мгновенным уроном, которую мы вводим.
    fn fly_projectiles(&mut self) -> Result<(), PlayError> {
        // Собираем всё до изменений: иначе запрос по миру во время despawn
        // читает уже изменённое состояние.
        struct Flying {
            e: Entity,
            ax: i32,
            ay: i32,
            dmg: i32,
            dir_x: i32,
            dir_y: i32,
            rem_x: i64,
            rem_y: i64,
            ttl: u32,
            speed: i32,
        }
        let mut flying: Vec<Flying> = Vec::new();
        for (e, (pos, pr)) in self.world.query::<(&Pos, &Projectile)>().iter() {
            flying.push(Flying {
                e,
                ax: pos.x,
                ay: pos.y,
                dmg: pr.damage,
                dir_x: pr.dir_x_milli,
                dir_y: pr.dir_y_milli,
                rem_x: pr.rem_x,
                rem_y: pr.rem_y,
                ttl: pr.ttl,
                speed: self.projectile_speed,
            });
        }
        // Стабильный порядок: снаряд с меньшим адресом сущности бьёт первым.
        // Порядок обхода hecs — не контракт, а детерминизм — контракт.
        flying.sort_by_key(|f| f.e.to_bits().get());

        for f in flying {
            if f.ttl == 0 {
                self.world.despawn(f.e).ok();
                continue;
            }
            let (bx, rem_x) = advance(f.ax, f.rem_x, f.dir_x, f.speed);
            let (by, rem_y) = advance(f.ay, f.rem_y, f.dir_y, f.speed);

            // Первое попадание ВДОЛЬ пути, а не первое выданное запросом.
            let mut best: Option<(u32, Entity)> = None;
            // Радиус попадания = тело снаряда ПЛЮС тело цели: стрелять в
            // точку нельзя, иначе снаряд проходит мимо врага радиусом 14
            // при радиусе попадания 5 и «выстрел не наносит урона».
            // Радиус цели берём из того же Look, что и рисунок.
            let radius = (self.look.shot_radius + self.look.enemy_radius).max(1);
            for (e, (pos, hp)) in self.world.query::<(&Pos, &Hp)>().iter() {
                // Герой тоже в Pos+Hp и стоит ровно на дуле: без этой проверки
                // снаряд бьёт СТРЕЛКА на первом тике (t=0) и не летит вовсе.
                if e == f.e || e == self.hero || hp.cur <= 0 {
                    continue;
                }
                if let Some(t) = hit_fraction_milli(f.ax, f.ay, bx, by, pos.x, pos.y, radius) {
                    let better = match best {
                        None => true,
                        Some((bt, be)) => {
                            t < bt || (t == bt && e.to_bits().get() < be.to_bits().get())
                        }
                    };
                    if better {
                        best = Some((t, e));
                    }
                }
            }

            match best {
                Some((_, target)) => {
                    // Присвоение и запись в журнал — РАЗНЫЕ заимствования:
                    // `world.get::<&mut Hp>` держит `&self.world` до конца
                    // блока `if let`, а `note()` берёт `&mut self` целиком.
                    // Поэтому забираем hp внутри блока, а журнал пишем после.
                    let after = if let Ok(mut hp) = self.world.get::<&mut Hp>(target) {
                        hp.cur -= f.dmg;
                        Some(hp.cur)
                    } else {
                        None
                    };
                    if let Some(after) = after {
                        let name = self.name_of(target);
                        self.note(format!(
                            "тик {}: снаряд попал в {name}, урон {}, hp {after}",
                            self.tick, f.dmg
                        ));
                        self.events.push(Ev::Hit {
                            spell: "снаряд".into(),
                            target: name,
                            damage: f.dmg,
                            hp_after: after,
                        });
                    }
                    self.world.despawn(f.e).ok();
                }
                None => {
                    // Промах: живём дальше, если есть время.
                    if f.ttl <= 1 {
                        self.world.despawn(f.e).ok();
                    } else {
                        if let Ok(mut pos) = self.world.get::<&mut Pos>(f.e) {
                            pos.x = bx;
                            pos.y = by;
                        }
                        if let Ok(mut pr) = self.world.get::<&mut Projectile>(f.e) {
                            pr.rem_x = rem_x;
                            pr.rem_y = rem_y;
                            pr.ttl -= 1;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn resolve_shots(&mut self) -> Result<(), PlayError> {
        let pending: Vec<(Entity, i32, Entity)> = self
            .world
            .query::<&Shot>()
            .iter()
            .map(|(e, s)| (e, s.damage, s.target))
            .collect();
        for (shot, damage, target) in pending {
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
            let every = (base_every as i64 + self.interval_bonus as i64).max(1) as u32;
            self.spells[idx].next = self.tick + every;
            let target = match cached {
                Some(t) if self.is_alive(t) => t,
                _ => {
                    let Some(t) = self.nearest_living() else { continue };
                    cached = Some(t);
                    t
                }
            };
            let effects = self.spells[idx].spell.effects.clone();
            let key = self.spells[idx].spell.key.clone();
            match self.spells[idx].spell.projectile {
                Some(pdef) => {
                    // Снаряд летит, урон будет при попадании. Направление —
                    // на цель в момент выстрела, дальше прямо: цель может уйти.
                    let damage: i32 = effects
                        .iter()
                        .filter(|e| e.kind == "damage")
                        .map(|e| e.amount)
                        .sum();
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

    fn emit_hit(&mut self, target: Entity) -> Result<(), PlayError> {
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

    fn apply_on_hit(&mut self, target: Entity) -> Result<(), PlayError> {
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

    fn emit_pickup(&mut self) -> Result<(), PlayError> {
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

    fn apply(&mut self, target: Entity, ef: &EffectSpec, spell: &str) -> Result<(), PlayError> {
        let kind = ef.kind.clone();
        let f = *self.effects.get(kind.as_str()).ok_or_else(|| PlayError {
            detail: format!("нет обработчика эффекта {kind}"),
            key: spell.into(),
        })?;
        f(self, target, ef, spell);
        Ok(())
    }

    fn reap(&mut self) -> Result<(), PlayError> {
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
            self.world.spawn((Pos { x, y }, Xp { value: xp_value }));
            // Номер убийства растёт ВСЕГДА, даже если дропа нет: иначе
            // следующий враг с дропом получит чужой номер и сид поедет.
            let kill_no = self.kill_index;
            self.kill_index += 1;
            let drop_def = self.enemies.get(&key).and_then(|d| d.drop.clone());
            match crate::items::enemy_drop(drop_def.as_ref(), &self.loot_tables, self.seed, kill_no) {
                Ok(Some(item)) => {
                    self.world.spawn((Pos { x, y }, ItemDrop { key: item.clone() }));
                    self.note(format!("тик {}: выпал предмет {item}", self.tick));
                    self.events.push(Ev::ItemDropped { item });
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

    fn move_enemies(&mut self) {
        let tick = self.tick;
        let (hx, hy) = self.hero_pos();
        for (_e, (pos, mv, from, mind)) in
            self.world.query_mut::<(&mut Pos, &Move, &mut From, &Mind)>()
        {
            let speed = if tick < mv.until {
                mv.base * mv.mul_milli / 1000
            } else {
                mv.base
            };
            let (sx, sy) = brain_step(mind.brain, hx, hy, pos.x, pos.y, speed);
            // Запоминаем «откуда» ДО шага: контакт считается по отрезку пути.
            from.x = pos.x;
            from.y = pos.y;
            pos.x += sx;
            pos.y += sy;
        }
    }

    /// Поднять предметы, до которых герой дошёл.
    ///
    /// Сначала проверяются ВСЕ эффекты, потом применяются: предмет с одним
    /// неизвестным эффектом не должен оставить применённым предыдущий.
    fn collect_items(&mut self) -> Result<(), PlayError> {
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

    fn collect_orbs(&mut self) -> Result<(), PlayError> {
        let (hx, hy) = self.hero_pos();
        let orbs: Vec<(Entity, i32)> = self
            .world
            .query::<(&Xp, &Pos)>()
            .iter()
            .filter(|(_, (_, pos))| {
                (pos.x - hx).abs() <= self.limits.pickup_radius
                    && (pos.y - hy).abs() <= self.limits.pickup_radius
            })
            .map(|(e, (xp, _))| (e, xp.value))
            .collect();
        if orbs.is_empty() {
            return Ok(());
        }
        let total: i32 = orbs.iter().map(|(_, v)| *v).sum();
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
    fn gain_xp(&mut self, amount: i64) -> Result<(), PlayError> {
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
    fn spawn_due_waves(&mut self) -> Result<(), PlayError> {
        let mut due: Vec<usize> = Vec::new();
        for (i, w) in self.waves.iter().enumerate() {
            let Some(at) = w.at else { continue };
            let fired = self.fired.get(i).copied().unwrap_or(0);
            if fired >= w.bursts {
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

    /// Предложение улучшения по ТАЙМЕРУ.
    ///
    /// Отдельно от `check_clear`: там выбор привязан к пустому полю, а при
    /// непрерывных волнах поле не пустеет никогда — меню не открывалось
    /// вовсе (проверено примером choice_check: «не открылось за 200 тиков»).
    /// Выбор по опыту. Таймер здесь НЕ второй источник: при непустой таблице
    /// ступеней выбор приходит только за опыт, иначе игрок получал бы две
    /// независимые прокачки (одну за убийства, другую за время).
    fn check_choice_from_xp(&mut self) {
        if self.pending || self.done || self.upgrades.is_empty() {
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
    fn check_choice_timer(&mut self) {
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

    fn check_clear(&mut self) -> Result<(), PlayError> {
        if self.pending || self.done {
            return Ok(());
        }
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
    fn can_choose(&self) -> bool {
        if !self.limits.choice_per_wave {
            return !self.chose;
        }
        // На расписании «волна» не одна ступень, а кривая: паузы между
        // порциями. Пауза опознаётся числом уже вышедших врагов — после
        // выбора на этой паузе повторно не предлагаем, а новая пауза
        // (враг вышел, убит) получит своё число и своё меню.
        self.offered_at_spawned != Some(self.spawned_so_far)
    }

    fn advance(&mut self) -> Result<(), PlayError> {
        self.wave_index += 1;
        if let Some(n) = self.fired.get_mut(self.wave_index) {
            *n = 1;
        }
        self.spawn_wave_burst(self.wave_index, 0).map(|_| ())
    }

    /// Все ли порции всех волн уже вышли. Победа на расписании — это не «волна
    /// начала приходить», а «поток волны закончился»: иначе бой объявляется
    /// выигранным на первой порции из пяти.
    fn all_bursts_done(&self) -> bool {
        self.waves
            .iter()
            .enumerate()
            .all(|(i, w)| self.fired.get(i).copied().unwrap_or(0) >= w.bursts)
    }

    /// Хотя бы одна волна задана временем — значит бой идёт по расписанию, не по зачистке.
    fn uses_time_waves(&self) -> bool {
        self.waves.iter().any(|w| w.at.is_some())
    }

    fn check_time_done(&mut self) -> Result<(), PlayError> {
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

    /// Записать строку в журнал боя с соблюдением потолка `LOG_CAP`.
    ///
    /// Единая точка записи: 16 мест в файле писали в `self.log` напрямую, и
    /// любой пропущенный `push` вернул бы неограниченный рост памяти.
    fn note(&mut self, line: String) {
        self.log.push(line);
        // Чистим пачкой: сдвиг вектора на каждый push стоил бы дороже
        // самой записи, а лишние 256 строк памяти не значат ничего.
        if self.log.len() > LOG_CAP * 2 {
            let drop = self.log.len() - LOG_CAP;
            self.log.drain(0..drop);
        }
    }

    /// Открыть предложение улучшений: N из пула, выбор по сиду забега.
    ///
    /// Пул сортируется по ключу — порядок обхода HashMap не должен влиять
    /// на результат. Поток случайности свой, с меткой "choice" и номером
    /// предложения: лишний бросок на спавн не сдвинет улучшения.
    /// Выбранные ключи сохраняются в `offered`: повторный запрос из UI
    /// читает то же предложение, а не разыгрывает новое.
    fn open_choice(&mut self) {
        let mut pool: Vec<String> = self.upgrades.keys().cloned().collect();
        pool.sort();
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
        let options: Vec<String> = pool.into_iter().take(want).collect();

        self.pending = true;
        self.offered = options.clone();
        self.choice_index += 1;
        self.note(format!("выбор: {}", options.join(", ")));
        self.offered_at_spawned = Some(self.spawned_so_far);
        self.events.push(Ev::Choice { options });
    }

    /// Одна порция спавна волны. Свой поток случайности на (волна, порция):
    /// иначе порции одного потока вставали бы в одинаковые точки, а число
    /// выстрелов сдвигало бы раскладку следующих волн.
    ///
    /// Возвращает `true`, если порция вышла целиком. Не влезла в пул — остаток
    /// уходит в `spawn_queue` и будет доспан позже, когда освободятся слоты.
    /// Раньше здесь был `Err`, и волна, которая просит больше `max_alive`,
    /// навсегда останавливала забег (на живом контенте — тик 3135).
    fn spawn_wave_burst(&mut self, index: usize, burst: u32) -> Result<bool, PlayError> {
        self.spawn_wave_burst_from(index, burst, 0)
    }

    /// Доспавн порции с уже вышедшего номера врага.
    ///
    /// `start_n` — сколько врагов этой порции уже вышло. Поток случайности
    /// проматывается заново от нуля до `start_n`, поэтому точка каждого
    /// следующего врага та же, что была бы при непрерывном спавне: отложенный
    /// спавн не сдвигает раскладку.
    fn spawn_wave_burst_from(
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
                    // Пул полон. Остаток порции — в очередь, а не в ошибку.
                    self.spawn_queue.push_back((index, burst, n - 1));
                    return Ok(false);
                }
                room -= 1;
                let hp = Hp { cur: def.hp };
                let mv = Move { base: def.speed, mul_milli: 1000, until: 0 };
                let tag = Tag { key: def.key.clone() };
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
    fn drain_spawn_queue(&mut self) -> Result<(), PlayError> {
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

    /// Жив ли враг к этому моменту тика. Врага, убитого предыдущим
    /// заклинанием, `reap()` ещё не убрал, и `nearest_living()` его пропускает
    /// по `hp <= 0` — кэшу цели нужен тот же признак.
    fn is_alive(&self, e: Entity) -> bool {
        self.world.get::<&Hp>(e).map(|h| h.cur > 0).unwrap_or(false)
    }

    /// Ближайший к ГЕРОЮ живой враг. Расстояние считается от позиции героя,
    /// а не от начала координат: как только герой поехал, `pos.x² + pos.y²`
    /// выбирает врага, ближайшего к центру мира, и болт улетает в пустоту.
    fn nearest_living(&self) -> Option<Entity> {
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

    fn name_of(&self, e: Entity) -> String {
        self.world
            .get::<&Tag>(e)
            .map(|t| t.key.clone())
            .unwrap_or_else(|_| "герой".into())
    }
}

fn effect_table() -> HashMap<&'static str, ApplyFn> {
    let mut m = HashMap::new();
    m.insert("damage", apply_damage as ApplyFn);
    m.insert("slow", apply_slow as ApplyFn);
    m.insert("add_damage", apply_add_damage as ApplyFn);
    // Герой: здоровье, скорость, размер выстрела, число выстрелов, темп.
    // Всё — данные: новый мод добавляет свой вид через этот же реестр.
    m.insert("add_hp", apply_add_hp as ApplyFn);
    m.insert("add_speed", apply_add_speed as ApplyFn);
    m.insert("add_radius", apply_add_radius as ApplyFn);
    m.insert("add_shots", apply_add_shots as ApplyFn);
    m.insert("add_interval", apply_add_interval as ApplyFn);
    // Выбор улучшения включает СПЯЩУЮ магию: она уже описана в контенте,
    // но не стреляла. Так три новые магии появляются как выбор, а не как
    // стартовый набор.
    m.insert("grant_spell", apply_grant_spell as ApplyFn);
    // Три магии владельца. Каждая — свой ВИД эффекта, а не цифра в другом:
    // заморозка по площади, мина на маршруте, цепь по плотной группе.
    m.insert("radial_freeze", apply_radial_freeze as ApplyFn);
    m.insert("drop_mine", apply_drop_mine as ApplyFn);
    m.insert("chain_hit", apply_chain_hit as ApplyFn);
    m
}

/// Ледяное кольцо: урон и заморозка ВСЕМ в радиусе вокруг героя.
///
/// Зачем своя механика, а не `slow`: `slow` бьёт по ОДНОЙ цели (той, в кого
/// попало заклинание). Игроку нужно вырваться из окружения, то есть
/// подействовать на толпу сразу. Урон мал (5 при hp 25) — это не убийство,
/// а окно выйти.
fn apply_radial_freeze(battle: &mut Battle, _target: Entity, ef: &EffectSpec, spell: &str) {
    let (hx, hy) = battle.hero_pos();
    let radius = ef.radius; // радиус в МИРОВЫХ единицах, отдельное поле
    let freeze_ticks = ef.ticks.max(0) as u32;
    // Радиус в квадрат считаем в i128: координаты большие.
    let r2 = (radius as i128) * (radius as i128);
    let mut hit: Vec<(Entity, i32, i32)> = Vec::new();
    for (e, (pos, hp)) in battle.world.query::<(&Pos, &Hp)>().iter() {
        if e == battle.hero || hp.cur <= 0 {
            continue;
        }
        let dx = (pos.x - hx) as i128;
        let dy = (pos.y - hy) as i128;
        if dx * dx + dy * dy <= r2 {
            hit.push((e, pos.x, pos.y));
        }
    }
    let until = battle.tick.saturating_add(freeze_ticks);
    let mut killed = 0;
    for (e, _x, _y) in &hit {
        if let Ok(mut hp) = battle.world.get::<&mut Hp>(*e) {
            hp.cur -= ef.amount;
            if hp.cur <= 0 {
                killed += 1;
            }
        }
        // Заморозка = множитель скорости 0 до тика.
        if let Ok(mut mv) = battle.world.get::<&mut Move>(*e) {
            mv.mul_milli = 0;
            mv.until = until;
        }
    }
    if !hit.is_empty() {
        battle.log.push(format!(
            "тик {}: {spell} накрыл {} врагов в радиусе {radius}, заморозка на {freeze_ticks} тиков, убито {killed}",
            battle.tick,
            hit.len()
        ));
    }
}

/// Пепельная печать: мина на месте героя, взрывается по врагу рядом.
///
/// Зачем: маршрут героя становится оружием. Игрок убегает — а преследователи
/// натыкаются на печать. Это меняет ИГРУ, а не цифру урона.
fn apply_drop_mine(battle: &mut Battle, _target: Entity, ef: &EffectSpec, _spell: &str) {
    let (hx, hy) = battle.hero_pos();
    battle.world.spawn((
        Pos { x: hx, y: hy },
        Mine {
            // Взводится через `ticks`, живёт 160 тиков (по Опусу), радиус
            // взрыва — `radius`.
            arm_at: battle.tick.saturating_add(ef.ticks.max(0) as u32),
            die_at: battle.tick.saturating_add(160),
            blast: ef.radius,
            damage: ef.amount,
        },
    ));
}

/// Цепная молния: урон по плотной группе, слаба против одиночки.
fn apply_chain_hit(battle: &mut Battle, _target: Entity, ef: &EffectSpec, spell: &str) {
    let (hx, hy) = battle.hero_pos();
    // Первая цель — ближайшая к герою в радиусе; дальше — ближайшая к
    // предыдущей. Количество прыжков = ticks, урон убывает на amount.
    let jumps = ef.ticks.max(1) as usize;
    let range = ef.radius;
    let mut hit: Vec<Entity> = Vec::new();
    let mut from = (hx, hy);
    let mut dmg = ef.amount;
    for _ in 0..jumps {
        let r2 = (range as i128) * (range as i128);
        let mut best: Option<(i128, Entity, i32, i32)> = None;
        for (e, (pos, hp, sid)) in battle
            .world
            .query::<(&Pos, &Hp, &SpawnId)>()
            .iter()
        {
            if hp.cur <= 0 || hit.contains(&e) {
                continue;
            }
            let dx = (pos.x - from.0) as i128;
            let dy = (pos.y - from.1) as i128;
            let d2 = dx * dx + dy * dy;
            if d2 > r2 {
                continue;
            }
            // При равном расстоянии — меньший SpawnId: детерминизм.
            let better = match best {
                None => true,
                Some((bd, _, _, _)) => d2 < bd,
            };
            if better {
                best = Some((d2, e, pos.x, pos.y));
            }
            let _ = sid;
        }
        let Some((_, e, x, y)) = best else { break };
        if let Ok(mut hp) = battle.world.get::<&mut Hp>(e) {
            hp.cur -= dmg;
        }
        hit.push(e);
        from = (x, y);
        dmg = (dmg * 4) / 5; // каждый прыжок слабее
    }
    if !hit.is_empty() {
        battle.log.push(format!(
            "тик {}: {spell} прошла по {} целям",
            battle.tick,
            hit.len()
        ));
    }
}

/// Включить заклинание по ключу из `EffectSpec::spell`.
///
/// Повторный выбор того же улучшения ничего не ломает: магия уже активна,
/// ключа в `dormant_spells` нет, и вызов тихо ничего не делает.
fn apply_grant_spell(battle: &mut Battle, _target: Entity, ef: &EffectSpec, _spell: &str) {
    let key = ef.spell.clone();
    let Some(spell) = battle.dormant_spells.remove(&key) else {
        return;
    };
    let next = match spell.trigger {
        Trigger::Interval { every } => every,
        _ => 0,
    };
    battle.log.push(format!("тик {}: открыта магия {key}", battle.tick));
    battle.spells.push(LiveSpell { spell, next, shot_index: 0 });
}

fn apply_damage(battle: &mut Battle, target: Entity, ef: &EffectSpec, spell: &str) {
    let bonus = battle.bonus();
    let amount = ef.amount + bonus;
    let Ok(mut hp) = battle.world.get::<&mut Hp>(target) else { return };
    hp.cur -= amount;
    let after = hp.cur;
    drop(hp);
    let name = battle.name_of(target);
    battle.log.push(format!(
        "тик {}: {spell} попал в {name}, урон {amount}, hp {after}",
        battle.tick
    ));
    battle.events.push(Ev::Hit {
        spell: spell.to_string(),
        target: name,
        damage: amount,
        hp_after: after,
    });
}

fn apply_slow(battle: &mut Battle, target: Entity, ef: &EffectSpec, spell: &str) {
    let until = battle.tick.saturating_add(ef.ticks as u32);
    if let Ok(mut mv) = battle.world.get::<&mut Move>(target) {
        mv.mul_milli = ef.factor_milli;
        mv.until = until;
    } else {
        return;
    }
    let name = battle.name_of(target);
    battle.log.push(format!(
        "тик {}: {spell} замедлил {name} до {} на {} тиков",
        battle.tick,
        ef.factor_milli as f32 / 1000.0,
        ef.ticks
    ));
    battle.events.push(Ev::Slow {
        spell: spell.to_string(),
        target: name,
    });
}

fn apply_add_damage(battle: &mut Battle, target: Entity, ef: &EffectSpec, _spell: &str) {
    let who = if target == battle.hero {
        battle.hero
    } else {
        battle.hero
    };
    if let Ok(mut bonus) = battle.world.get::<&mut Bonus>(who) {
        bonus.damage += ef.amount;
    }
}

/// Прибавка к запасу здоровья. Текущее тоже растим: иначе улучшение
/// «здоровье +20» не лечит, а только поднимает потолок — игрок не видит
/// эффекта и считает выбор бесполезным.
fn apply_add_hp(battle: &mut Battle, _target: Entity, ef: &EffectSpec, _spell: &str) {
    if ef.amount <= 0 {
        return;
    }
    // И лечит, и поднимает потолок: в жанре «+20 здоровья» значит больше
    // ЗАПАСА, а не залитую дырку. Иначе улучшение здоровья бесполезно на
    // полном hp — а игрок именно на полном его и берёт.
    battle.hero_hp_max += ef.amount;
    if let Ok(mut hp) = battle.world.get::<&mut Hp>(battle.hero) {
        hp.cur += ef.amount;
    }
}

/// Прибавка к скорости героя.
fn apply_add_speed(battle: &mut Battle, _target: Entity, ef: &EffectSpec, _spell: &str) {
    // Скорость хранится в Battle, а не в компоненте: так её меняет и
    // замедление врагов через Move, без гонки двух источников правды.
    battle.hero_speed = (battle.hero_speed + ef.amount).max(0);
}

/// Прибавка к радиусу выстрела — в Look, откуда берётся при отрисовке.
fn apply_add_radius(battle: &mut Battle, _target: Entity, ef: &EffectSpec, _spell: &str) {
    let r = battle.look.shot_radius + ef.amount;
    battle.look.shot_radius = r.clamp(1, 256);
}

/// Больше снарядов за выстрел.
fn apply_add_shots(battle: &mut Battle, _target: Entity, ef: &EffectSpec, _spell: &str) {
    battle.extra_shots = (battle.extra_shots + ef.amount).max(0);
}

/// Быстрее стрельба: минус к интервалу в тиках.
fn apply_add_interval(battle: &mut Battle, _target: Entity, ef: &EffectSpec, _spell: &str) {
    battle.interval_bonus += ef.amount;
}
