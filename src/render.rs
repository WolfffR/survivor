//! Отладочный рендер кадра боя в память.
//!
//! Никакого окна, GPU и Android: состояние мира -> растровое изображение -> PNG.
//! Рендерер только читает состояние боя, игровой логики здесь нет.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

pub const BG: [u8; 3] = [12, 12, 16];
pub const HERO_COLOR: [u8; 3] = [80, 200, 255];
pub const ENEMY_COLOR: [u8; 3] = [230, 80, 70];
pub const SHOT_COLOR: [u8; 3] = [255, 210, 80];

pub const HERO_RADIUS: i32 = 6;
pub const ENEMY_RADIUS: i32 = 5;
pub const SHOT_RADIUS: i32 = 2;

/// Камера: какая мировая точка попадает в центр кадра.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub cx: i32,
    pub cy: i32,
    /// Пикселей экрана на мировую единицу.
    pub scale: f32,
}

impl Camera {
    pub fn new(cx: i32, cy: i32, scale: f32) -> Self {
        Self { cx, cy, scale }
    }

    fn to_screen(&self, wx: i32, wy: i32, width: u32, height: u32) -> (i32, i32) {
        let sx = (wx - self.cx) as f32 * self.scale + width as f32 / 2.0;
        let sy = (wy - self.cy) as f32 * self.scale + height as f32 / 2.0;
        (sx.round() as i32, sy.round() as i32)
    }
}

pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// RGB8, три байта на пиксель, построчно сверху вниз.
    pub pixels: Vec<u8>,
}

impl Frame {
    pub fn new(width: u32, height: u32) -> Self {
        let mut pixels = Vec::with_capacity((width * height * 3) as usize);
        for _ in 0..(width * height) {
            pixels.extend_from_slice(&BG);
        }
        Self { width, height, pixels }
    }

    pub fn pixel(&self, x: i32, y: i32) -> [u8; 3] {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return BG;
        }
        let i = ((y as u32 * self.width + x as u32) * 3) as usize;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]]
    }

    fn put(&mut self, x: i32, y: i32, color: [u8; 3]) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let i = ((y as u32 * self.width + x as u32) * 3) as usize;
        self.pixels[i..i + 3].copy_from_slice(&color);
    }

    fn disc(&mut self, cx: i32, cy: i32, radius: i32, color: [u8; 3]) {
        let r2 = radius * radius;
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dy * dy <= r2 {
                    self.put(cx + dx, cy + dy, color);
                }
            }
        }
    }

    /// Нарисовать кадр по состоянию боя. Только чтение, в мир ничего не пишет.
    pub fn render(battle: &crate::sim::Battle, width: u32, height: u32, cam: Camera) -> Self {
        Self::render_with_enemy_x(battle, width, height, cam, None)
    }

    /// То же, но с подменённой x-координатой врагов — чтобы проверить, что картинка
    /// следует за состоянием, не трогая сам мир боя.
    pub fn render_shifted_enemy(
        battle: &crate::sim::Battle,
        width: u32,
        height: u32,
        cam: Camera,
        enemy_x: i32,
    ) -> Self {
        Self::render_with_enemy_x(battle, width, height, cam, Some(enemy_x))
    }

    fn render_with_enemy_x(
        battle: &crate::sim::Battle,
        width: u32,
        height: u32,
        cam: Camera,
        override_x: Option<i32>,
    ) -> Self {
        let mut frame = Frame::new(width, height);
        let (hx, hy) = battle.hero_pos();
        let (hpx, hpy) = cam.to_screen(hx, hy, width, height);
        frame.disc(hpx, hpy, HERO_RADIUS, HERO_COLOR);

        for (_, ex, ey) in battle.enemies_xy() {
            let x = override_x.unwrap_or(ex);
            let (px, py) = cam.to_screen(x, ey, width, height);
            frame.disc(px, py, ENEMY_RADIUS, ENEMY_COLOR);
        }
        for (sx, sy) in battle.shots_xy() {
            let (px, py) = cam.to_screen(sx, sy, width, height);
            frame.disc(px, py, SHOT_RADIUS, SHOT_COLOR);
        }
        frame
    }

    /// Экранная точка, где окажется мировая координата (для тестов).
    pub fn project(&self, wx: i32, wy: i32, cam: Camera) -> (i32, i32) {
        cam.to_screen(wx, wy, self.width, self.height)
    }

    pub fn save_png(&self, path: &Path) -> std::io::Result<()> {
        let file = File::create(path)?;
        let w = BufWriter::new(file);
        let mut enc = png::Encoder::new(w, self.width, self.height);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc
            .write_header()
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        writer
            .write_image_data(&self.pixels)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        Ok(())
    }
}
