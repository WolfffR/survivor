//! Демо-кадры: собрать мир из JSON, прогнать бой и сохранить два PNG.
//!
//! cargo run --example frames -- <каталог json> <куда сохранять>

use std::path::Path;

use survivor::{load_dir, Battle, Camera, Frame};

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let content = args.next().unwrap_or_else(|| "content/base".to_string());
    let outdir = args.next().unwrap_or_else(|| "frames".to_string());
    let out = Path::new(&outdir);
    std::fs::create_dir_all(out)?;

    let content = match load_dir(Path::new(&content)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("не загрузился контент: {e}");
            std::process::exit(2);
        }
    };
    let mut battle = match Battle::new(content) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("бой не создался: {e}");
            std::process::exit(2);
        }
    };

    for (tick, name) in [(1u32, "tick1.png"), (30, "tick30.png"), (90, "tick90.png")] {
        battle.run(tick, Some("base:sharp")).ok();
        let (hx, hy) = battle.hero_pos();
        let cam = Camera::new(hx, hy, 0.0008);
        let frame = Frame::render(&battle, 480, 270, cam);
        frame.save_png(&out.join(name))?;
        println!(
            "тик {tick}: {name}, герой ({hx},{hy}), врагов {}, снарядов {}",
            battle.enemies_xy().len(),
            battle.shots_xy().len()
        );
    }
    Ok(())
}
