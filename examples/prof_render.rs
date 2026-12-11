// Замер рендера: кадр целиком против бюджета.
// Запуск: cargo run --release --example prof_render [врагов] [ширина] [высота] [кадров]
use std::ffi::CString;
use std::fs;
use std::time::Instant;

fn pct(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    sorted[((sorted.len() as f64 - 1.0) * p).round() as usize]
}

fn main() {
    let mut args = std::env::args().skip(1);
    let enemies: i32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(128);
    let w: i32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1080);
    let h: i32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(2400);
    let frames: u32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(200);

    let dir = std::env::temp_dir().join(format!("surv-render-{enemies}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let wu = w as u32;
    let hu = h as u32;

    let waves: Vec<String> = (0..(enemies / 64).max(1))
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
            r#"{{"mod":"core","seed":5,"hero":{{"hp":1000000,"speed":0}},
            "limits":{{"max_alive":200000}},
            "enemies":[{{"id":"slime","hp":1000000,"speed":0}}],
            "waves":[{}]}}"#,
            waves.join(",")
        ),
    )
    .unwrap();

    let dir_c = CString::new(dir.to_str().unwrap()).unwrap();
    let out = dir.join("f.png");
    let out_c = CString::new(out.to_str().unwrap()).unwrap();

    // прогрев
    let _ = survivor::ffi_render_frame(&dir_c, &out_c, 1, wu, hu);

    let mut samples = Vec::with_capacity(frames as usize);
    for i in 0..frames {
        let t = Instant::now();
        let code = survivor::ffi_render_frame(&dir_c, &out_c, i + 2, wu, hu);
        assert_eq!(code, 0, "рендер упал");
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let mean = samples.iter().sum::<f64>() / samples.len() as f64;
    println!(
        "врагов {enemies:5} | {w}x{h} | mean {mean:7.2} | p50 {:7.2} | p99 {:7.2} | max {:7.2} мс",
        pct(&samples, 0.50),
        pct(&samples, 0.99),
        samples.last().copied().unwrap_or(0.0)
    );
}
