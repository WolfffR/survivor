// Кадр в буфер окна RGB565: путь для ANativeWindow без PNG.
//
// Проверяется то, что видно только по расположению пикселя в буфере:
// шаг строки окна больше ширины кадра, пиксель (x,y) обязан лежать в
// y*stride+x, хвост строки не трогается, последняя строка кончается на
// ширине, а не на шаге. Подмена шага шириной даёт косую картинку — тест
// обязан это видеть.

use std::ffi::CString;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::{
    ffi_draw_rgb565, ffi_rgb565_len, ffi_render_rgb, rgb565, rgb565_to_rgb, Camera, Frame, Battle,
    load_dir,
};

fn scratch(name: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-565-{name}-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn arena(name: &str) -> Battle {
    let d = scratch(name);
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","seed":5,"hero":{"hp":100,"speed":10},
            "enemies":[{"id":"slime","hp":30,"speed":0}],
            "waves":[{"id":"w1","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    )
    .unwrap();
    Battle::new(load_dir(&d).unwrap()).unwrap()
}

#[test]
fn rgb565_keeps_the_high_bits_and_the_extremes() {
    // Крайности обязаны быть точными: чёрный — 0, белый — 0xFFFF. Это
    // единственное, что можно обещать без округления.
    assert_eq!(rgb565(0, 0, 0), 0x0000);
    assert_eq!(rgb565(255, 255, 255), 0xffff);
    // Канал не переполняет свой участок: синий бит не лезет в зелёный.
    assert_eq!(rgb565(0, 0, 255), 0x001f);
    assert_eq!(rgb565(255, 0, 0), 0xf800);
    assert_eq!(rgb565(0, 255, 0), 0x07e0);

    // Усечение, а не округление: 0x07 уходит в 0, 0xF8 в 0x1F.
    assert_eq!(rgb565(7, 3, 7), 0x0000, "младшие биты срезаются, а не округляются");
    // 8>>3 = 1 во всех трёх каналах: 1<<11 | 1<<5 | 1 = 0x0821.
    assert_eq!(rgb565(8, 4, 8), 0x0821);

    // Обратное расширение оставляет крайности на месте и не выходит за 255.
    assert_eq!(rgb565_to_rgb(0x0000), [0, 0, 0]);
    assert_eq!(rgb565_to_rgb(0xffff), [255, 255, 255]);
    for v in [0x1234u16, 0x8000, 0x07ff, 0xabcd] {
        let [r, g, b] = rgb565_to_rgb(v);
        assert_eq!(rgb565(r, g, b), v, "обратное расширение возвращает тот же код: {v:#06x}");
    }
}

#[test]
fn a_row_goes_to_stride_not_to_width() {
    // Шаг окна больше ширины: пиксель (x, y) обязан оказаться в y*stride+x.
    // Если писать плотно (y*w+x), вторая строка съедет влево на разницу —
    // на экране это косая, а не мелкий сдвиг.
    let (w, h, stride) = (5u32, 4u32, 8u32);
    let mut f = Frame::new(w, h);
    // Метка в каждом пикселе своя: перепутать строки невозможно.
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 3) as usize;
            f.pixels[i] = (10 + x) as u8;
            f.pixels[i + 1] = (20 + y) as u8;
            f.pixels[i + 2] = 30;
        }
    }
    let need = Frame::rgb565_len(w, h, stride);
    assert_eq!(need, ((h - 1) * stride + w) as usize, "длина = (h-1)*stride + w");
    let mut out = vec![0xDEADu16; need + 3];
    f.pack_rgb565(&mut out[..need], stride).expect("буфер достаточный");

    for y in 0..h {
        for x in 0..w {
            let want = rgb565((10 + x) as u8, (20 + y) as u8, 30);
            assert_eq!(
                out[(y * stride + x) as usize], want,
                "пиксель ({x},{y}) обязан лежать в {} (y*stride+x со stride={stride})",
                y * stride + x
            );
        }
        // Хвост строки — собственность окна, туда не пишем.
        for x in w..stride {
            assert_eq!(
                out[(y * stride + x) as usize], 0xDEAD,
                "хвост строки {y} (x={x}) не должен затираться"
            );
        }
    }
    // Последняя строка кончается на ширине: всё, что дальше, не наше.
    assert_eq!(out[need..], [0xDEAD, 0xDEAD, 0xDEAD], "за пределом кадра ничего не пишется");
}

#[test]
fn a_narrow_stride_is_refused_by_its_own_field() {
    let f = Frame::new(6, 3);
    let mut out = vec![0u16; 64];
    let err = f.pack_rgb565(&mut out, 5).expect_err("шаг меньше ширины не бывает");
    assert!(err.narrow, "отказ обязан называть причину: строка не влезает");
    assert_eq!(err.stride, 5);
    assert_eq!(out[0], 0, "отказ не пишет в буфер");
}

#[test]
fn a_short_buffer_is_refused_with_both_numbers() {
    let f = Frame::new(4, 4);
    let need = Frame::rgb565_len(4, 4, 4);
    let mut out = vec![0u16; need - 1];
    let err = f.pack_rgb565(&mut out, 4).expect_err("буфер меньше кадра");
    assert_eq!((err.need, err.got), (need, need - 1), "нужно и дано — оба числа в отказе");
    assert!(!err.narrow, "узкий буфер — не узкая строка");
}

#[test]
fn the_window_path_returns_the_same_picture_as_the_rgb_path() {
    // Один и тот же тик двумя путями: RGB8 копией и RGB565 в окно. Сверяется
    // не «оба вернули 0», а совпадение пикселей после обратного расширения —
    // расхождение в раскладке видно сразу.
    let c = CString::new("content/base").unwrap();
    assert_eq!(
        survivor::ffi_open(&c),
        0,
        "бой из content/base обязан открыться"
    );
    let (w, h) = (32u32, 24u32);
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    assert_eq!(ffi_render_rgb(&mut rgb, 3, w, h), 0);

    // Шаг больше ширины — так и бывает на телефоне (строка выровнена).
    let stride = w + 5;
    let need = ffi_rgb565_len(w, h, stride);
    assert_eq!(need as usize, ((h - 1) * stride + w) as usize);
    let mut out = vec![0xFFFFu16; need as usize];
    assert_eq!(
        ffi_draw_rgb565(&mut out, 3, w, h, stride),
        0,
        "упаковка в окно должна пройти"
    );

    let mut diff = 0;
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 3) as usize;
            let want = rgb565(rgb[i], rgb[i + 1], rgb[i + 2]);
            let got = out[(y * stride + x) as usize];
            if got != want {
                diff += 1;
            }
        }
    }
    assert_eq!(diff, 0, "все пиксели кадра в окне совпадают с RGB8-путём");
    survivor::ffi_reset();
}

#[test]
fn the_window_path_refuses_what_it_cannot_do() {
    let c = CString::new("content/base").unwrap();
    survivor::ffi_reset();
    let mut out = vec![0u16; 64];
    assert_eq!(
        ffi_draw_rgb565(&mut out, 1, 8, 8, 8),
        13,
        "бой не открыт — код 13, а не отрисовка пустоты"
    );

    assert_eq!(survivor::ffi_open(&c), 0);
    assert_eq!(
        ffi_draw_rgb565(&mut out, 1, 8, 8, 4),
        15,
        "шаг меньше ширины — свой код 15"
    );
    let need = ffi_rgb565_len(8, 8, 8);
    let mut small = vec![0u16; need as usize - 1];
    assert_eq!(
        ffi_draw_rgb565(&mut small, 1, 8, 8, 8),
        12,
        "малый буфер — код 12, без записи за границу"
    );
    // Кадр остаётся прежним: отказ не портит мир и не двигает тик.
    survivor::ffi_reset();
}

#[test]
fn a_real_frame_packs_identically_at_any_stride() {
    // Настоящий бой, один и тот же тик, два шага строки: плотный (stride = w)
    // и выровненный (stride = w + 7, как в окне телефона). Картинка обязана
    // совпасть пиксель в пиксель — меняется только раскладка, не изображение.
    let battle = arena("stride-real");
    let (w, h) = (48u32, 32u32);
    let (hx, hy) = battle.hero_pos();
    let frame = Frame::render(&battle, w, h, Camera::new(hx, hy, 0.001));

    let mut tight = vec![0u16; Frame::rgb565_len(w, h, w)];
    frame.pack_rgb565(&mut tight, w).unwrap();

    let wide = w + 7;
    let mut loose = vec![0xBEEFu16; Frame::rgb565_len(w, h, wide)];
    frame.pack_rgb565(&mut loose, wide).unwrap();

    for y in 0..h {
        for x in 0..w {
            assert_eq!(
                loose[(y * wide + x) as usize],
                tight[(y * w + x) as usize],
                "пиксель ({x},{y}) одинаков при любом шаге"
            );
        }
        // У последней строки хвоста нет: буфер кончается на её ширине.
        if y + 1 < h {
            for x in w..wide {
                assert_eq!(
                    loose[(y * wide + x) as usize], 0xBEEF,
                    "хвост строки {y} остался нетронутым"
                );
            }
        }
    }
    assert!(
        tight.iter().any(|p| *p != tight[0]),
        "на кадре обязан быть не только фон, иначе сверять нечего"
    );
}
