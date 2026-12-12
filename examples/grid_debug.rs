// Отладка сетки: сколько линий рисуется и почему не видно.
use survivor::ffi::*;

fn main() {
    let c = std::ffi::CString::new("android/app/src/main/assets/content").unwrap();
    unsafe { survivor_open(c.as_ptr()) };

    let (w, h) = (540u32, 1100u32);
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    unsafe { survivor_render_rgb(rgb.as_mut_ptr(), rgb.len() as u32, 400, w, h) };

    // Гистограмма цветов: какой цвет сколько раз встречается.
    use std::collections::HashMap;
    let mut hist: HashMap<[u8; 3], usize> = HashMap::new();
    for p in rgb.chunks_exact(3) {
        *hist.entry([p[0], p[1], p[2]]).or_insert(0) += 1;
    }
    let mut v: Vec<_> = hist.into_iter().collect();
    v.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    println!("топ-6 цветов кадра:");
    for (c, n) in v.iter().take(6) {
        println!("  {c:?}: {n} пикселей");
    }

    // Позиция героя и врагов в экранных координатах — видно ли их вообще.
    let mut st = [0i32; 8];
    unsafe { survivor_state(st.as_mut_ptr(), 8) };
    println!("герой мир=({}, {}) hp={} врагов={}", st[2], st[3], st[1], st[4]);
}
