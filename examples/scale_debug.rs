// Диагностика кадра: где герой, где враги В ЭКРАННЫХ координатах.
use survivor::ffi::*;

fn main() {
    let c = std::ffi::CString::new("android/app/src/main/assets/content").unwrap();
    unsafe { survivor_open(c.as_ptr()) };

    let (w, h) = (540u32, 1100u32);
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    for tick in [1u32, 120, 400, 900] {
        unsafe { survivor_render_rgb(rgb.as_mut_ptr(), rgb.len() as u32, tick, w, h) };
        let mut st = [0i32; 8];
        unsafe { survivor_state(st.as_mut_ptr(), 8) };
        println!("тик {tick}: герой мир=({}, {}) врагов={}", st[2], st[3], st[4]);
    }

    // Проверим масштаб: насколько далеко враг от героя в мире и на экране.
    let mut st = [0i32; 8];
    unsafe { survivor_state(st.as_mut_ptr(), 8) };
    println!("\nмасштаб: нужно знать camera_zoom");
    // Один пиксель экрана = сколько мировых единиц?
    // При scale 0.0008: 1 мировая единица = 0.0008 пикселя.
    // Значит радиус героя должен быть ~4000 мировых единиц, чтобы дать 3 пикселя.
    println!("герой занимает {} пикселей при радиусе look.hero_radius * scale", st[2]);
}
