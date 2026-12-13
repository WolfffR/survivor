// Почему сундук не виден в кадре: где он и когда появляется.
use std::fs;
use std::path::Path;
use survivor::{load_dir, Battle};

fn main() {
    let base = fs::read_to_string(
        "/root/projects/survivor/android/app/src/main/assets/content/base.json",
    )
    .unwrap();
    let d: &Path = &std::env::temp_dir().join("surv-chest-where");
    let _ = fs::remove_dir_all(d);
    fs::create_dir_all(d).unwrap();
    fs::write(d.join("c.json"), &base).unwrap();
    let mut b = Battle::new(load_dir(d).unwrap()).unwrap();

    println!("сундуков запланировано, ещё не вышло: {}", b.chests_left());
    let mut seen = 0;
    for _ in 0..3200u32 {
        b.set_move(0, 0).unwrap();
        if b.awaiting_choice() {
            let o = b.choice_options();
            if o.is_empty() { break; }
            b.choose_at(b.choice_serial(), &o[0]).unwrap();
        }
        if b.step_once().is_err() { break; }
        let c = b.chests_xy();
        if !c.is_empty() {
            let (hx, hy) = b.hero_pos();
            for (x, y) in &c {
                let dx = x - hx;
                let dy = y - hy;
                let dist = ((dx * dx + dy * dy) as f64).sqrt();
                println!(
                    "тик {}: сундук в ({x},{y}), герой ({hx},{hy}), дистанция {dist:.0}",
                    b.tick()
                );
            }
            seen += 1;
            if seen > 3 { break; }
        }
        if b.hero_hp() <= 0 { println!("герой погиб на {}", b.tick()); break; }
    }
    println!("кадров с сундуком: {seen}, осталось выставить: {}", b.chests_left());
}
