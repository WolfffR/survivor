// Замер: сколько тиков боя в секунду и где узкое место.
// Запуск: cargo run --release --example bench [тиков] [врагов]
use std::fs;
use std::time::Instant;

use survivor::{load_dir, Battle};

fn main() {
    let mut args = std::env::args().skip(1);
    let ticks: u32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(200);
    let enemies: i32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(128);
    let half = enemies / 2;

    let dir = std::env::temp_dir().join(format!("surv-bench-{enemies}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // Много волн по 64 врага в каждой: по-другому текущий код не даёт больше.
    let waves: Vec<String> = (0..(enemies / 64).max(1))
        .map(|i| {
            format!(
                r#"{{"id":"w{i}","at":{at},"spawns":[{{"enemy":"core:slime","count":32}},
                                              {{"enemy":"core:bat","count":32}}]}}"#,
                at = i + 1
            )
        })
        .collect();

    fs::write(
        dir.join("c.json"),
        format!(
            r#"{{"mod":"core","seed":1234,"hero":{{"hp":1000000,"speed":0}},
            "enemies":[{{"id":"slime","hp":1000,"speed":10}},{{"id":"bat","hp":500,"speed":20}}],
            "spells":[{{"id":"bolt","trigger":{{"kind":"interval","every":1}},
                       "effects":[{{"kind":"damage","amount":5}}]}}],
            "waves":[{}]}}"#,
            waves.join(",")
        ),
    )
    .unwrap();
    let _ = half;

    let mut b = match Battle::new(load_dir(&dir).unwrap()) {
        Ok(b) => b,
        Err(e) => {
            println!("врагов {enemies:5} | не создался: {e:?}");
            return;
        }
    };

    b.run(10, None).unwrap(); // прогрев

    let t = Instant::now();
    b.run(ticks, None).unwrap();
    let dt = t.elapsed();

    println!(
        "врагов {enemies:5} | {ticks} тиков | {:8.2} мс | {:>10.0} тиков/с | {:6.2} мкс/тик",
        dt.as_secs_f64() * 1000.0,
        ticks as f64 / dt.as_secs_f64(),
        dt.as_secs_f64() * 1e6 / ticks as f64,
    );
}
