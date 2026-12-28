//! Игровое время: перевод кадров в тики.
//!
//! Вынесено из `ffi.rs`. Точки входа остаются точками входа:
//! `#[no_mangle] pub extern "C"`, просто лежат в своём файле.

use super::*;

/// Учесть кадр длиной `frame_ms` и отдать абсолютный тик, до которого бой
/// обязан дойти. Именно это число приложение передаёт в `survivor_run_to` /
/// `survivor_draw`: тик считается по СУММЕ времени, а не по числу кадров,
/// поэтому 30 и 144 кадра в секунду дают одинаковый мир.
///
/// Тик не двигает: шагает его обычный `run_to`. Так «сколько прошло времени»
/// и «сделать шаг» — разные решения, и одно можно проверить без другого.
///
/// 0 при успехе; 2 нулевой указатель; 19 часы не заведены (боя нет).
#[no_mangle]
pub extern "C" fn survivor_clock_advance(frame_ms: u32, out_tick: *mut u32) -> i32 {
    if out_tick.is_null() {
        return 2;
    }
    // Пауза не копит время — и это проверяется по ФАКТУ состояния боя, а не
    // вторым флагом рядом с часами: второй флаг разъезжается с первым, и
    // «снял паузу — бой догнал минуту» получается молча.
    let paused = match BATTLE.lock() {
        Ok(g) => match g.as_ref() {
            Some(b) => b.paused() || b.awaiting_choice(),
            None => return 19,
        },
        Err(_) => return 8,
    };
    let mut c = match CLOCK.lock() {
        Ok(c) => c,
        Err(_) => return 8,
    };
    match c.as_mut() {
        Some(clock) => {
            let tick = if paused { clock.target_tick() } else { clock.advance(frame_ms) };
            unsafe { *out_tick = tick };
            0
        }
        None => 19,
    }
}

/// Накопленное игровое время кадра в миллисекундах и частота тиков.
/// out — массив минимум из 3 i32: [elapsed_ms low, elapsed_ms high, rate_hz].
/// Нужно приложению для отладки и тесту — чтобы проверить, что пауза время
/// не копит, не читая состояние мира.
/// 0 при успехе; 2 буфер мал; 19 часы не заведены.
#[no_mangle]
pub extern "C" fn survivor_clock(out: *mut i32, cap: u32) -> i32 {
    if out.is_null() || cap < 3 {
        return 2;
    }
    let c = match CLOCK.lock() {
        Ok(c) => c,
        Err(_) => return 8,
    };
    match c.as_ref() {
        Some(clock) => {
            let ms = clock.elapsed_ms();
            unsafe {
                *out = ms as u32 as i32;
                *out.add(1) = (ms >> 32) as u32 as i32;
                *out.add(2) = clock.rate_hz() as i32;
            }
            0
        }
        None => 19,
    }
}
