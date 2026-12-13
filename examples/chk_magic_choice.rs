// Проверка: три магии ДОСТУПНЫ как выбор улучшения и включаются.
// Именно это видел бы игрок: меню предлагает «Ледяное кольцо» и т.д.
use std::fs;
use std::path::Path;
use survivor::{load_dir, Battle};

fn main() {
    let base = fs::read_to_string(
        "/root/projects/survivor/android/app/src/main/assets/content/base.json",
    )
    .unwrap();
    let d: &Path = &std::env::temp_dir().join("surv-choice-magic");
    let _ = fs::remove_dir_all(d);
    fs::create_dir_all(d).unwrap();
    fs::write(d.join("c.json"), &base).unwrap();

    let content = load_dir(d).unwrap();
    println!("улучшений в контенте: {}", content.upgrades.len());
    let mut keys: Vec<&String> = content.upgrades.keys().collect();
    keys.sort();
    for k in &keys {
        println!("  {k}");
    }

    let mut b = Battle::new(content).unwrap();
    // Крутим, собирая ВСЕ предложения, и берём магию, когда она появится.
    let mut seen_magic: Vec<String> = Vec::new();
    let mut took_magic: Vec<String> = Vec::new();
    for _ in 0..20000u32 {
        b.set_move(0, 0).unwrap();
        if b.awaiting_choice() {
            let opts = b.choice_options();
            for o in &opts {
                if o.contains("magic_") && !seen_magic.contains(o) {
                    seen_magic.push(o.clone());
                }
            }
            if opts.is_empty() { break; }
            // Берём магию, если предложили, иначе первое.
            let pick = opts
                .iter()
                .find(|o| o.contains("magic_"))
                .cloned()
                .unwrap_or_else(|| opts[0].clone());
            if pick.contains("magic_") && !took_magic.contains(&pick) {
                took_magic.push(pick.clone());
            }
            b.choose_at(b.choice_serial(), &pick).unwrap();
        }
        if b.step_once().is_err() { break; }
        if b.hero_hp() <= 0 { break; }
    }
    println!("\nмагии, которые ПРЕДЛАГАЛИСЬ: {seen_magic:?}");
    println!("магии, которые ВЗЯТЫ: {took_magic:?}");
    // Проверяем, что взятая магия реально стреляла.
    let frost = b.log.iter().any(|l| l.contains("frost_ring накрыл"));
    let ash = b.log.iter().any(|l| l.contains("печать взорвалась"));
    let chain = b.log.iter().any(|l| l.contains("fork_lightning прошла"));
    println!("следы в журнале: frost={frost} ash={ash} chain={chain}");
    if seen_magic.is_empty() {
        println!("\nБАГ: ни одна магия не предложена за {} тиков", b.tick());
    }
}
