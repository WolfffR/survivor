// Проверка того, что делает телефон: drawArgb на размере экрана vivo.
// Телефон 1080x2207, кадров нет. Здесь повторяем путь как в цикле: open(),
// clockAdvance(), затем drawArgb с массивом ровно w*h.
use survivor::ffi::*;

fn main() {
    let content = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "android/app/src/main/assets/content".to_string());

    let ver = unsafe { survivor_version() };
    println!("version = {ver}");

    let c = std::ffi::CString::new(content.clone()).unwrap();
    let opened = unsafe { survivor_open(c.as_ptr()) };
    println!("open({content}) = {opened}");
    if opened != 0 {
        let mut buf = vec![0u8; 256];
        let n = unsafe { survivor_reason(buf.as_mut_ptr() as *mut i8, 256) };
        println!("причина: {}", String::from_utf8_lossy(&buf[..n as usize]));
        return;
    }

    // Тот же размер, что в логе телефона.
    let (w, h) = (1080u32, 2207u32);
    let px = (w as usize) * (h as usize);
    println!("пикселей: {px}, массив: {} байт", px * 4);

    let mut out = vec![0i32; px];
    for tick in [1u32, 30, 55, 58, 59, 60, 61, 62, 63, 65, 70, 100, 200, 400] {
        let code = unsafe { survivor_draw_argb(out.as_mut_ptr(), px as u32, tick, w, h) };
        println!("drawArgb(tick={tick}) = {code}");
        if code != 0 {
            break;
        }
    }

    let nonzero = out.iter().filter(|v| **v != 0).count();
    println!("непустых пикселей: {nonzero} из {px}");
    let mut st = [0i32; 8];
    let sc = unsafe { survivor_state(st.as_mut_ptr(), 8) };
    println!("state код={sc} тик={} hp={} врагов={} ждёт_выбора={} номер={}",
        st[0], st[1], st[4], st[5], st[6]);
    println!(
        "первые 8: {:08x} {:08x} {:08x} {:08x}",
        out[0], out[1], out[2], out[3]
    );
}
