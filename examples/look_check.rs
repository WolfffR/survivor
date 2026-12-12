// PNG одного кадра — чтобы ПОСМОТРЕТЬ глазами, а не доверять числам.
use std::io::Write;

fn main() {
    let content = "android/app/src/main/assets/content".to_string();
    let c = std::ffi::CString::new(content).unwrap();
    let rc = unsafe { survivor::ffi::survivor_open(c.as_ptr()) };
    println!("open = {rc}");

    let (w, h) = (540u32, 1100u32);
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    // Прокрутим до момента, когда враги уже подошли.
    let code = unsafe { survivor::ffi::survivor_render_rgb(rgb.as_mut_ptr(), rgb.len() as u32, 200, w, h) };
    println!("render_rgb(tick=200) = {code}");

    // Сколько пикселей отличается от фона — грубая проверка «что-то есть».
    let bg = [rgb[0], rgb[1], rgb[2]];
    let diff = rgb.chunks_exact(3).filter(|p| p[0] != bg[0] || p[1] != bg[1] || p[2] != bg[2]).count();
    println!("пикселей не-фона: {diff} из {}", w * h);
    println!("цвет фона: {bg:?}");

    let mut st = [0i32; 8];
    unsafe { survivor::ffi::survivor_state(st.as_mut_ptr(), 8) };
    println!("тик={} hp={} врагов={}", st[0], st[1], st[4]);

    // Записать PPM — открою через конвертацию в PNG.
    let mut f = std::fs::File::create("/tmp/frame.ppm").unwrap();
    write!(f, "P6\n{w} {h}\n255\n").unwrap();
    f.write_all(&rgb).unwrap();
    println!("записан /tmp/frame.ppm");
}
