// Где враги на самом деле: мировые координаты и попадание в кадр.
use survivor::ffi::*;

fn main() {
    let c = std::ffi::CString::new("android/app/src/main/assets/content").unwrap();
    unsafe { survivor_open(c.as_ptr()) };

    let (w, h) = (540u32, 1100u32);
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    unsafe { survivor_render_rgb(rgb.as_mut_ptr(), rgb.len() as u32, 400, w, h) };

    let mut st = [0i32; 8];
    unsafe { survivor_state(st.as_mut_ptr(), 8) };
    println!("герой=({}, {}) врагов={}", st[2], st[3], st[4]);

    // Враги через C-ABI недоступны по одному, но проверим косвенно:
    // сколько не-фоновых пикселей и есть ли красный цвет вообще.
    let bg = [12u8, 12, 16];
    let mut red = 0;
    let mut blue = 0;
    for p in rgb.chunks_exact(3) {
        if p[0] > 150 && p[1] < 120 {
            red += 1;
        }
        if p[2] > 150 && p[1] > 120 {
            blue += 1;
        }
        let _ = bg;
    }
    println!("красных пикселей (враги): {red}");
    println!("голубых пикселей (герой): {blue}");

    // Позиции врагов напрямую.
    let mut buf = vec![0i32; 2 * 64];
    let n = unsafe { survivor_debug_enemies(buf.as_mut_ptr(), 128) };
    println!("\nточек (герой+враги): {n}");
    if n > 0 {
        println!("герой: ({}, {})", buf[0], buf[1]);
        for i in 1..(n as usize).min(8) {
            let x = buf[i * 2];
            let y = buf[i * 2 + 1];
            let d = ((x * x + y * y) as f64).sqrt();
            println!("  враг {i}: ({x}, {y}) расстояние {d:.0}");
        }
    }
}
