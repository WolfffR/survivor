// Проверка меню выбора: снимок отдаёт варианты, тап применяет ровно один.
// Это то, на чём стояла игра на телефоне: тик 61 открывал выбор, а UI его
// не показывал, и кадры прекращались.
use survivor::ffi::*;

fn menu() -> Option<(i64, Vec<(String, String)>)> {
    let mut buf = vec![0u8; 8192];
    let len = unsafe { survivor_choice_menu(buf.as_mut_ptr() as *mut i8, 8192) };
    if len <= 0 {
        return None;
    }
    let len = len as usize;
    let serial = i64::from_le_bytes(buf[0..8].try_into().ok()?);
    let count = i32::from_le_bytes(buf[8..12].try_into().ok()?);
    let mut at = 12;
    let mut out = Vec::new();
    for _ in 0..count {
        let mut parts = Vec::new();
        for _ in 0..2 {
            let start = at;
            while at < len && buf[at] != 0 {
                at += 1;
            }
            parts.push(String::from_utf8_lossy(&buf[start..at]).to_string());
            at += 1;
        }
        out.push((parts[0].clone(), parts[1].clone()));
    }
    Some((serial, out))
}

fn main() {
    let content = "android/app/src/main/assets/content".to_string();
    let c = std::ffi::CString::new(content.clone()).unwrap();
    let rc = unsafe { survivor_open(c.as_ptr()) };
    println!("open = {rc}");

    let mut px = vec![0i32; 1080 * 2207];
    let mut opened_at = None;
    for tick in 1..=200u32 {
        let code = unsafe { survivor_draw_argb(px.as_mut_ptr(), (1080 * 2207) as u32, tick, 1080, 2207) };
        if code != 0 {
            println!("drawArgb(tick={tick}) = {code}  <-- КАДРА НЕТ");
            break;
        }
        if let Some(m) = menu() {
            if opened_at.is_none() {
                opened_at = Some(tick);
                println!("\nменю открылось на тике {tick}: serial={} вариантов={}", m.0, m.1.len());
                for (i, (k, l)) in m.1.iter().enumerate() {
                    println!("  {}. {}   [{}]", i + 1, l, k);
                }
                // Тап по первому варианту — как палец по строке.
                let first = std::ffi::CString::new(m.1[0].0.clone()).unwrap();
                let code = unsafe { survivor_choose_at(m.0 as u64, first.as_ptr()) };
                println!("\nвыбор 1 -> код {code}");
            }
        }
    }

    match opened_at {
        None => println!("\nМЕНЮ НЕ ОТКРЫЛОСЬ ЗА 200 ТИКОВ — это баг"),
        Some(t) => {
            // После выбора кадры обязаны идти дальше.
            let mut ok = 0;
            for tick in (t + 1)..=(t + 100) {
                let code = unsafe { survivor_draw_argb(px.as_mut_ptr(), (1080 * 2207) as u32, tick, 1080, 2207) };
                if code == 0 {
                    ok += 1;
                } else if menu().is_some() {
                    // Следующее меню — тоже норма, просто выбираем снова.
                    let m = menu().unwrap();
                    unsafe {
                        survivor_choose_at(m.0 as u64, std::ffi::CString::new(m.1[0].0.clone()).unwrap().as_ptr())
                    };
                    ok += 1;
                }
            }
            println!("после выбора кадров: {ok} из 100");
        }
    }
}
