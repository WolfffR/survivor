use survivor::*;
fn main() {
    for strategy in 0..4 {
        let c = load_dir(std::path::Path::new("android/app/src/main/assets/content")).unwrap();
        let mut b = Battle::new(c).unwrap();
        let mut completed = 0;
        for _ in 0..30000 {
            if b.awaiting_choice() {
                let options = b.choice_options();
                let i = match strategy {
                    0 => 0,
                    1 => 1,
                    2 => b.choice_serial() as usize,
                    _ => b.choice_serial() as usize * 3 + 1,
                };
                b.choose(&options[i % options.len()]).unwrap();
                continue;
            }
            let in_trial = b.arena().is_some();
            b.step_once().unwrap();
            if strategy == 1
                && [4620, 11160].contains(&b.tick())
                && std::env::var_os("TRIAL_FRAMES").is_some()
            {
                let (x, y) = b.hero_pos();
                std::fs::create_dir_all("frames").unwrap();
                Frame::render(&b, 1080, 1920, Camera::new(x, y, b.camera_zoom()))
                    .save_png(std::path::Path::new(&format!(
                        "frames/trial-{}.png",
                        b.tick()
                    )))
                    .unwrap();
            }
            if in_trial && b.arena().is_none() {
                completed += 1;
                println!("cleared {}s", b.tick() / 60);
            }
            if b.tick() % 3600 == 0 || b.hero_hp() <= 0 {
                println!(
                    "{} t={} hp={} xp={} level={} count={} trial={:?}",
                    strategy,
                    b.tick() / 60,
                    b.hero_hp(),
                    b.xp(),
                    b.level(),
                    b.living_count(),
                    b.arena()
                );
            }
            if b.hero_hp() <= 0 || completed >= 2 {
                break;
            }
        }
    }
}
