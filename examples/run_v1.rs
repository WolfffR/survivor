// Прогон контента v1 с простым ИИ: убегать от ближайшего, брать первое улучшение.
// Нужен, чтобы честно докладывать «забег кончается», а не обещать это.
use std::path::Path;
use survivor::{load_dir, Battle, Ev};

fn main() {
    let mut b = Battle::new(load_dir(Path::new("content/v1")).unwrap()).unwrap();
    let mut menus = 0;
    let mut outcome = "таймаут";
    for _ in 0..12000u32 {
        let (hx, hy) = b.hero_pos();
        let mut near: Option<(i64, i32, i32)> = None;
        for (_k, x, y) in b.enemies_xy() {
            let d = (x as i64 - hx as i64).pow(2) + (y as i64 - hy as i64).pow(2);
            if near.map(|(bd, _, _)| d < bd).unwrap_or(true) { near = Some((d, x, y)); }
        }
        let dir = match near {
            Some((_, x, y)) => {
                let dx = (hx - x).signum(); let dy = (hy - y).signum();
                if dx.abs() >= dy.abs() { (dx, 0) } else { (0, dy) }
            }
            None => (0, 0),
        };
        b.set_move(dir.0, dir.1).unwrap();
        if b.awaiting_choice() {
            menus += 1;
            let o = b.choice_options();
            b.choose_at(b.choice_serial(), &o[0]).unwrap();
        }
        if let Err(e) = b.step_once() { println!("ошибка: {e}"); outcome = "ошибка"; break; }
        if b.hero_hp() <= 0 { outcome = "герой погиб"; break; }
        if b.events.iter().any(|e| matches!(e, Ev::Done)) { outcome = "победа"; break; }
    }
    let kills = b.events.iter().filter(|e| matches!(e, Ev::Kill{..})).count();
    println!("{outcome}: тик {}, hp {}, бонус {}, меню {}, убийств {}, живых {}",
        b.tick(), b.hero_hp(), b.bonus(), menus, kills, b.living_count());
}
