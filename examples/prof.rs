// Замер с p99, а не средним: среднее скрывает хвосты, а кадр роняет хвост.
// Запуск: cargo run --release --example prof [тиков] [врагов] [эффектов_на_тик]
use std::fs;
use std::time::Instant;

use survivor::{load_dir, Battle};

fn pct(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[idx]
}

fn main() {
    let mut args = std::env::args().skip(1);
    let ticks: u32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(3000);
    let enemies: i32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(128);
    let effects: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(1);

    let dir = std::env::temp_dir().join(format!("surv-prof-{enemies}-{effects}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // effects заклинаний, каждое бьёт каждым тиком — это худший случай,
    // когда ApplyFn зовётся effects раз за тик на каждую цель.
    let spell_effects: Vec<String> = (0..effects)
        .map(|_| r#"{"kind":"damage","amount":1}"#.to_string())
        .collect();

    let nwaves = (enemies / 64).max(1);
    let waves: Vec<String> = (0..nwaves)
        .map(|i| {
            format!(
                r#"{{"id":"w{i}","at":{at},"spawns":[{{"enemy":"core:slime","count":64}}]}}"#,
                at = i + 1
            )
        })
        .collect();

    fs::write(
        dir.join("c.json"),
        format!(
            r#"{{"mod":"core","seed":99,"hero":{{"hp":100000000,"speed":0}},
            "limits":{{"max_alive":200000}},
            "enemies":[{{"id":"slime","hp":100000000,"speed":0}}],
            "spells":[{{"id":"bolt","trigger":{{"kind":"interval","every":1}},
                       "effects":[{}]}}],
            "waves":[{}]}}"#,
            spell_effects.join(","),
            waves.join(",")
        ),
    )
    .unwrap();

    let mut b = match Battle::new(load_dir(&dir).unwrap()) {
        Ok(b) => b,
        Err(e) => {
            println!("не создался: {e:?}");
            return;
        }
    };

    // Прогрев: 300 тиков, чтобы аллокации/страницы устоялись.
    b.run(300, None).unwrap();
    let alive = b.enemies_xy().len();

    // run(limit) — это абсолютный тик, а не «сколько шагнуть»: считаем сами.
    let mut absolute = 300u32;
    let mut samples = Vec::with_capacity(ticks as usize);
    for _ in 0..ticks {
        absolute += 1;
        let t = Instant::now();
        b.run(absolute, None).unwrap();
        samples.push(t.elapsed().as_secs_f64() * 1e6);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let mean = samples.iter().sum::<f64>() / samples.len() as f64;
    println!(
        "врагов {alive:6} | эффектов/тик {effects:2} | mean {:7.2} | p50 {:7.2} | p99 {:8.2} | max {:8.2} мкс",
        mean,
        pct(&samples, 0.50),
        pct(&samples, 0.99),
        samples.last().copied().unwrap_or(0.0)
    );
}
