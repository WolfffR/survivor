// Кадр живого боя с летящими снарядами.
//
// Через C-ABI (`survivor_open` + `survivor_render_rgb`), а не через свой
// Battle: код 13 значил «глобальный BATTLE пуст» — пример рисовал из своего
// объекта, а рисовалка смотрела в глобальный. Отсюда чёрный кадр.
use std::ffi::CString;

use survivor::{ffi_open, ffi_render_rgb, ffi_state};

fn main() {
    let dir = CString::new("android/app/src/main/assets/content").unwrap();
    let open = ffi_open(&dir);
    println!("open = {open}");
    if open != 0 {
        return;
    }

    let (w, h) = (540u32, 1100u32);
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    let mut st = [0i32; 7];

    // Первый выстрел возможен только когда есть цель, а волна выходит на своём
    // тике из контента. Поэтому ищем кадр, где бой УЖЕ идёт: есть враги и hp
    // героя упал — значит снаряды долетают, а не растворяются в пути.
    let mut best = None;
    let mut last = (0u32, 0i32, 0i32);
    for t in 1..=250u32 {
        if ffi_render_rgb(&mut rgb, t, w, h) != 0 {
            continue;
        }
        ffi_state(&mut st);
        let (enemies, hero_hp) = (st[4], st[1]);
        last = (t, enemies, hero_hp);
        // Близкий враг определяется по цвету его пикселей в кадре: счётчик
        // живых считает и тех, кто за краем, и по нему «видно/не видно»
        // не определить. Красный канал у врага 230, у фона 12.
        let red = rgb.chunks_exact(3).filter(|p| p[0] > 180 && p[1] < 120).count();
        if red > 100 {
            best = Some((t, enemies, hero_hp));
            break;
        }
    }
    match best {
        Some((t, n, hp)) => println!("бой идёт: тик {t}, врагов {n}, hp героя {hp}"),
        None => println!(
            "бой не состоялся за 250 кадров: тик {}, врагов {}, hp {}",
            last.0, last.1, last.2
        ),
    }

    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    out.extend_from_slice(&rgb);
    std::fs::write("/tmp/proj_frame.ppm", out).unwrap();
    println!("кадр сохранён");
}
