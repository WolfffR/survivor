// Крупный рендер маски врага: 24x24 выводится в 240x240 (x10).
// Нужен, чтобы ПОСМОТРЕТЬ глазами, читается ли силуэт как монстр:
// рога, глаза (нулевые биты = фон), плотное тело.
use survivor::Frame;

fn main() {
    let raw = std::fs::read_to_string(
        "/root/projects/survivor/android/app/src/main/assets/content/base.json",
    )
    .unwrap();
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let rows: Vec<String> = v["look"]["enemy_sprite"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_str().unwrap().to_string())
        .collect();
    let refs: Vec<&str> = rows.iter().map(|s| s.as_str()).collect();
    let sprite = survivor::content::Sprite::from_rows(&refs).expect("маска разобралась");
    println!("маска {}x{}", sprite.size, sprite.size);

    // Кадр 240x240: рисуем спрайт в 240 (x10 от 24).
    let n = 240u32;
    let mut f = Frame::new(n, n);
    // Явно заливаем «фоном» тёмный цвет контента.
    let mut px = vec![0u8; (n * n * 3) as usize];
    for i in 0..(n * n) as usize {
        px[i * 3] = 12;
        px[i * 3 + 1] = 12;
        px[i * 3 + 2] = 16;
    }
    // Рисуем по маске с масштабом 10.
    let color = [230u8, 80, 70];
    let scale = 10usize;
    for dy in 0..(sprite.size as usize * scale) {
        for dx in 0..(sprite.size as usize * scale) {
            let sx = (dx / scale) as u32;
            let sy = (dy / scale) as u32;
            if sprite.cover(sx, sy) {
                let i = (dy * n as usize + dx) * 3;
                px[i] = color[0];
                px[i + 1] = color[1];
                px[i + 2] = color[2];
            }
        }
    }
    f.pixels = px;
    f.save_png(std::path::Path::new("/tmp/enemy_big.png")).unwrap();
    println!("записано /tmp/enemy_big.png (маска x10)");
}
