// Замер игровых чисел на живом контенте: сколько урона доходит, сколько
// убийств, где гибнет забег. Нужен, потому что «работает плохо» — это не
// только кадры в секунду.
use std::path::Path;
use survivor::{load_dir, Battle, Ev};

fn main() {
    let content = load_dir(Path::new("android/app/src/main/assets/content")).unwrap();
    let mut b = Battle::new(content).unwrap();

    let mut shots = 0;
    let mut hits = 0;
    let mut kills = 0;
    let mut touch = 0;
    let mut dmg_dealt = 0i64;
    let mut dmg_taken = 0i64;
    let mut proj_live = 0usize;
    let mut max_proj = 0usize;
    let mut err = None;

    for _ in 0..6000u32 {
        let (hx, hy) = b.hero_pos();
        // Простой ИИ: стоять на месте (герой в центре, враги сами придут).
        let _ = (hx, hy);
        b.set_move(0, 0).unwrap();
        if b.awaiting_choice() {
            let o = b.choice_options();
            if o.is_empty() { break; }
            b.choose_at(b.choice_serial(), &o[0]).unwrap();
        }
        let before_ev = b.events.len();
        if let Err(e) = b.step_once() {
            err = Some((b.tick(), format!("{e}")));
            break;
        }
        for ev in &b.events[before_ev..] {
            match ev {
                Ev::Hit { damage, .. } => { hits += 1; dmg_dealt += *damage as i64; }
                Ev::Kill { .. } => kills += 1,
                Ev::Touch { damage, .. } => { touch += 1; dmg_taken += *damage as i64; }
                _ => {}
            }
        }
        proj_live = b.projectiles_xy().len();
        max_proj = max_proj.max(proj_live);
        if b.hero_hp() <= 0 { break; }
    }
    let _ = shots;
    let _ = &mut shots;
    println!("тик {} | живых {} | hp {} | убийств {}", b.tick(), b.living_count(), b.hero_hp(), kills);
    println!("попаданий {hits}, урона нанесено {dmg_dealt}, касаний {touch}, урона получено {dmg_taken}");
    println!("снарядов в полёте сейчас {proj_live}, пик {max_proj}");
    match err {
        Some((t, e)) => println!("ОШИБКА на тике {t}: {e}"),
        None => println!("ошибок нет"),
    }
    let last: Vec<&String> = b.log.iter().rev().take(6).collect();
    println!("последние строки журнала:");
    for l in last.iter().rev() { println!("  {l}"); }
}
