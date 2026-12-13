//! Геометрия боя: касания, развёрнутые отрезки, шаг по осям и мозгам.
//!
//! Вынесено из `sim.rs`. Здесь только математика без состояния боя, поэтому
//! модуль не знает ни о `Battle`, ни о таблицах контента, кроме описания
//! мозга. Снаружи зовётся через реэкспорт в `sim`: вызовы не менялись.

use super::{Axis, CONTACT_RADIUS_DEFAULT};
use crate::content::{Brain, BrainKind};

/// Доля пути вдоль отрезка (a -> b), на которой он впервые попадает в квадрат
/// со стороной 2r вокруг точки t. MILLI, граница включительная.
///
/// Нужен, чтобы из нескольких врагов на пути выбрать ПЕРВОГО, а не первого
/// выданного `hecs`: порядок обхода — не порядок вдоль траектории.
pub(super) fn hit_fraction_milli(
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
pub(super) fn isqrt64(n: u64) -> u64 {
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
pub(super) fn advance(pos: i32, rem: i64, dir_milli: i32, speed: i32) -> (i32, i64) {
    let delta = rem + i64::from(dir_milli) * i64::from(speed);
    let next = i64::from(pos) + delta / 1000;
    let clamped = next.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    (clamped as i32, if next == clamped { delta % 1000 } else { 0 })
}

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

/// cos и sin для 32 направлений, масштаб 1000. Целочисленно и точно:
/// таблица, а не f32, чтобы тот же сид давал те же точки на любой машине.
pub(super) fn cos_sin_32(dir: i32) -> (i32, i32) {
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

pub(super) fn axis_interval(p0: i64, d: i64, h: i64, r: i64) -> Axis {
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
pub(super) fn brain_step(brain: Brain, hx: i32, hy: i32, x: i32, y: i32, speed: i32) -> (i32, i32) {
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
pub(super) fn keep_axis(delta: i32, range: i32) -> i32 {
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
pub(super) fn clamp_to_budget(step: i32, budget: i32) -> i32 {
    let mag = step.abs().min(budget.max(0));
    step.signum() * mag
}

pub(super) fn step_components(dx: i32, dy: i32, speed: i32) -> (i32, i32) {
    if dx != 0 && dy != 0 {
        let c = speed * 7071 / 10000;
        (dx * c, dy * c)
    } else {
        (dx * speed, dy * speed)
    }
}
