// Диагностика жалобы «работает плохо»: живой контент base.json, простой ИИ.
// Печатает: где падает run(), когда гибнет герой, сколько живых и какой тик.
use std::ffi::CString;
use std::time::Instant;

use survivor::ffi::survivor_draw_argb;
use survivor::{ffi_open, load_dir, Battle, Ev};
use std::path::Path;

fn main() {
    // 1. Живой контент, бой напрямую.
    let content = load_dir(Path::new("android/app/src/main/assets/content")).unwrap();
    let mut b = Battle::new(content).unwrap();
    let mut menus = 0;
    let mut err = None;
    let mut death_tick = None;
    let mut peak_alive = 0;
    let mut t_start = Instant::now();
    for _ in 0..20000u32 {
        let (hx, hy) = b.hero_pos();
        let mut near: Option<(i64, i32, i32)> = None;
        for (_k, x, y) in b.enemies_xy() {
            let d = (x as i64 - hx as i64).pow(2) + (y as i64 - hy as i64).pow(2);
            if near.map(|(bd, _, _)| d < bd).unwrap_or(true) {
                near = Some((d, x, y));
            }
        }
        let dir = match near {
            Some((_, x, y)) => {
                let dx = (hx - x).signum();
                let dy = (hy - y).signum();
                if dx.abs() >= dy.abs() { (dx, 0) } else { (0, dy) }
            }
            None => (0, 0),
        };
        b.set_move(dir.0, dir.1).unwrap();
        if b.awaiting_choice() {
            menus += 1;
            let o = b.choice_options();
            if o.is_empty() { break; }
            b.choose_at(b.choice_serial(), &o[0]).unwrap();
        }
        if let Err(e) = b.step_once() {
            err = Some((b.tick(), format!("{e}")));
            break;
        }
        peak_alive = peak_alive.max(b.living_count());
        if b.hero_hp() <= 0 {
            death_tick = Some((b.tick(), t_start.elapsed().as_secs_f64()));
            break;
        }
    }
    let _ = &mut t_start;
    println!("--- бой (base.json) ---");
    println!("тик {} | hp {} | живых {} | пик живых {} | меню {}",
        b.tick(), b.hero_hp(), b.living_count(), peak_alive, menus);
    match &err {
        Some((t, e)) => println!("ОШИБКА на тике {t}: {e}"),
        None => println!("ошибок нет"),
    }
    match death_tick {
        Some((t, s)) => println!("герой погиб на тике {t} ({s:.1} с жизни)"),
        None => println!("герой жив до конца прогона"),
    }
    let kills = b.events.iter().filter(|e| matches!(e, Ev::Kill { .. })).count();
    println!("убийств {kills}");

    // 2. Цена кадра на пути телефона по тикам (где начинается деградация).
    println!("\n--- кадр 1080x2207 по тикам (путь телефона) ---");
    let dir = CString::new("android/app/src/main/assets/content").unwrap();
    assert_eq!(ffi_open(&dir), 0);
    let (w, h) = (1080u32, 2207u32);
    let mut px = vec![0i32; (w * h) as usize];
    let mut prev_tick = 0u32;
    for target in [60u32, 300, 900, 1500, 2400, 3000, 4000, 5000] {
        // догоняем до нужного тика
        let mut code = 0;
        while prev_tick < target {
            code = unsafe { survivor_draw_argb(px.as_mut_ptr(), px.len() as u32, prev_tick + 1, w, h) };
            prev_tick += 1;
            if code != 0 { break; }
        }
        let t0 = Instant::now();
        let code = unsafe { survivor_draw_argb(px.as_mut_ptr(), px.len() as u32, prev_tick, w, h) };
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!("тик {prev_tick:5} | код {code:3} | {ms:6.2} мс на кадр");
        if code != 0 { break; }
    }
}
