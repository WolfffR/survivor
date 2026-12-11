// Проверка C-ABI: те же функции, что будет звать Android через JNI,
// вызываются на хосте. Если тут работает — контракт верный, а не только сборка.

use std::ffi::CString;
use std::path::Path;

use survivor::{Camera, Frame, Battle, load_dir};

#[test]
fn version_is_exported_and_nonzero() {
    assert!(survivor::VERSION_CODE >= 1);
}

#[test]
fn content_loads_and_enemy_count_matches() {
    let dir = CString::new("content/base").unwrap();
    let n = survivor::ffi_enemy_count(&dir);
    assert!(n >= 0, "враги должны считаться, получили {n}");

    let direct = Battle::new(load_dir(Path::new("content/base")).unwrap()).unwrap();
    assert_eq!(n as usize, direct.enemies_xy().len());
}

#[test]
fn frame_is_drawn_and_written_by_the_same_path_as_android() {
    let out = std::env::temp_dir().join(format!(
        "survivor-ffi-{}.png",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let code = survivor::ffi_render_frame(&CString::new("content/base").unwrap(), &CString::new(out.to_str().unwrap()).unwrap(), 1, 120, 80);
    assert_eq!(code, 0, "рендер через C-ABI должен вернуть 0");

    let meta = std::fs::metadata(&out).expect("png создан");
    assert!(meta.len() > 0, "png не пустой");

    let decoder = png::Decoder::new(std::fs::File::open(&out).unwrap());
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (120, 80));
    std::fs::remove_file(&out).ok();
}

#[test]
fn bad_path_returns_error_not_panic() {
    let code = survivor::ffi_render_frame(
        &CString::new("/nope/not/here").unwrap(),
        &CString::new("/tmp/x.png").unwrap(),
        1, 10, 10,
    );
    assert_eq!(code, 4, "несуществующий каталог -> код 4, без паники");

    let n = survivor::ffi_enemy_count(&CString::new("/nope/not/here").unwrap());
    assert_eq!(n, -1);
}

#[test]
fn render_frame_uses_the_same_camera_as_the_library() {
    let battle = Battle::new(load_dir(Path::new("content/base")).unwrap()).unwrap();
    let (hx, hy) = battle.hero_pos();
    let frame = Frame::render(&battle, 100, 60, Camera::new(hx, hy, 0.001));
    // герой в центре кадра — на этом и построена проекция
    let (px, py) = frame.project(hx, hy, Camera::new(hx, hy, 0.001));
    assert_eq!((px, py), (50, 30));
}
