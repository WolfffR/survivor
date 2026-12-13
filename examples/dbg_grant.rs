// Почему `grant_spell` не включает магию. Проверяем ПОШАГОВО:
// 1. Попало ли заклинание в dormant_spells при сборке боя?
// 2. Вызывается ли apply_grant_spell при выборе?
// 3. Совпадает ли ключ?
use std::fs;
use std::path::Path;
use survivor::{load_dir, Battle};

fn main() {
    let base = fs::read_to_string(
        "/root/projects/survivor/android/app/src/main/assets/content/base.json",
    )
    .unwrap();
    let d: &Path = &std::env::temp_dir().join("surv-dbg-grant");
    let _ = fs::remove_dir_all(d);
    fs::create_dir_all(d).unwrap();
    fs::write(d.join("c.json"), &base).unwrap();
    let content = load_dir(d).unwrap();

    // 1. Что в контенте.
    println!("=== КОНТЕНТ ===");
    for s in &content.spells {
        println!("  {} dormant={} every={:?}", s.key, s.dormant, s.trigger);
    }
    for (k, u) in &content.upgrades {
        for e in &u.effects {
            if e.kind == "grant_spell" {
                println!("  улучшение {k} -> эффект grant_spell spell={:?}", e.spell);
            }
        }
    }

    // 2. Что в бою.
    let mut b = Battle::new(content).unwrap();
    println!("\n=== БОЙ ===");
    println!("  активных заклинаний: {}", b.spell_schedule().len());
    for (k, n) in b.spell_schedule() {
        println!("    {k} next={n}");
    }

    // 3. Берём улучшение магии напрямую и смотрим результат.
    println!("\n=== ПРИМЕНЕНИЕ grant_spell НАПРЯМУЮ ===");
    // Крутим до первого меню. 200 тиков мало: первый выбор приходит на
    // пороге 120 опыта, а это ~60 убийств. Ждём до 4000 тиков.
    for _ in 0..4000u32 {
        b.set_move(0, 0).unwrap();
        if b.awaiting_choice() { break; }
        if b.step_once().is_err() { break; }
        if b.hero_hp() <= 0 { break; }
    }
    let opts = b.choice_options();
    println!("  предложение: {opts:?}");
    // Ищем в предложении магию; если нет — проверим ключ вручную.
    let magic = opts.iter().find(|o| o.contains("magic_")).cloned();
    if let Some(m) = magic {
        println!("  берём {m}");
        match b.choose_at(b.choice_serial(), &m) {
            Ok(()) => println!("  выбор принят"),
            Err(e) => println!("  выбор ОТВЕРГНУТ: {e}"),
        }
        println!("  активных заклинаний СТАЛО: {}", b.spell_schedule().len());
        for (k, n) in b.spell_schedule() {
            println!("    {k} next={n}");
        }
        // Последние строки журнала: есть ли «открыта магия».
        println!("  журнал (последние 4):");
        for l in b.log.iter().rev().take(4).collect::<Vec<_>>().iter().rev() {
            println!("    {l}");
        }
    } else {
        println!("  магии в предложении нет — проверяем ключи вручную");
        println!("  допустимые улучшения: {:?}", b.choice_options());
    }
}
