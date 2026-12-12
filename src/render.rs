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
        // Одна строка фона, размноженная на всю высоту: без вызова
        // extend_from_slice на каждый пиксель (было 2.6 млн вызовов на кадр).
        let stride = (width * 3) as usize;
        let mut row = Vec::with_capacity(stride);
        for _ in 0..width {
            row.extend_from_slice(&BG);
        }
        let mut pixels = Vec::with_capacity(stride * height as usize);
        for _ in 0..height {
            pixels.extend_from_slice(&row);
        }
        Self { width, height, pixels }
    }

    /// Переиспользовать буфер под новый кадр: та же геометрия — только заливка
    /// фона, без выделения 7.4 МБ заново. Замер: p99 1.44 → 0.36 мс (4×).
    pub fn reuse(&mut self, width: u32, height: u32) {
        self.reuse_with_bg(width, height, BG);
    }

    /// То же, но фон задаётся контентом.
    pub fn reuse_with_bg(&mut self, width: u32, height: u32, bg: [u8; 3]) {
        if self.width == width && self.height == height && self.pixels.len() == (width * height * 3) as usize {
            self.clear(bg);
            return;
        }
        let mut f = Self::new(width, height);
        if bg != BG {
            f.fill_bg(bg);
        }
        *self = f;
    }

    /// Залить фоном весь кадр, включая первый кадр с нестандартным фоном.
    fn fill_bg(&mut self, bg: [u8; 3]) {
        let stride = (self.width * 3) as usize;
        if stride == 0 || self.pixels.len() != stride * self.height as usize {
            return;
        }
        for chunk in self.pixels[..stride].chunks_exact_mut(3) {
            chunk.copy_from_slice(&bg);
        }
        let total = self.pixels.len();
        let mut filled = stride;
        while filled < total {
            let n = filled.min(total - filled);
            self.pixels.copy_within(0..n, filled);
            filled += n;
        }
    }

    /// Залить фоном, не трогая размер и не выделяя память.
    fn clear(&mut self, bg: [u8; 3]) {
        let stride = (self.width * 3) as usize;
        let total = stride * self.height as usize;
        if stride == 0 || self.pixels.len() != total {
            return;
        }
        // Первая строка — из фона, остальное — удвоением: логарифм числа строк
        // копирований вместо одной копии на строку (2400 копий → 12).
        for chunk in self.pixels[..stride].chunks_exact_mut(3) {
            chunk.copy_from_slice(&bg);
        }
        let mut filled = stride;
        while filled < total {
            let n = filled.min(total - filled);
            self.pixels.copy_within(0..n, filled);
            filled += n;
        }
    }

    pub fn pixel(&self, x: i32, y: i32) -> [u8; 3] {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return BG;
        }
        let i = ((y as u32 * self.width + x as u32) * 3) as usize;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]]
    }

    /// Залить горизонтальный отрезок строки `y` от `x0` до `x1` включительно.
    /// Отрезок обрезается по границам кадра один раз, а не на каждый пиксель.
    fn hline(&mut self, y: i32, x0: i32, x1: i32, color: [u8; 3]) {
        if y < 0 || y >= self.height as i32 || x1 < x0 {
            return;
        }
        let lo = x0.max(0) as u32;
        let hi = x1.min(self.width as i32 - 1);
        if hi < 0 || (hi as u32) < lo {
            return;
        }
        let start = ((y as u32 * self.width + lo) * 3) as usize;
        let end = ((y as u32 * self.width + hi as u32) * 3) as usize + 3;
        for chunk in self.pixels[start..end].chunks_exact_mut(3) {
            chunk.copy_from_slice(&color);
        }
    }

    /// Нарисовать спрайт с центром в (cx, cy). Форма берётся из маски,
    /// цвет — из вида. Позиция не округляется: центр спрайта там же, где
    /// был бы центр круга.
    pub fn sprite(&mut self, cx: i32, cy: i32, sprite: &crate::content::Sprite, color: [u8; 3]) {
        if sprite.is_empty() {
            return;
        }
        let size = sprite.size as i32;
        let half = size / 2;
        let left = cx - half;
        let top = cy - half;
        for y in 0..size {
            let py = top + y;
            if py < 0 || py >= self.height as i32 {
                continue;
            }
            for x in 0..size {
                if !sprite.cover(x as u32, y as u32) {
                    continue;
                }
                let px = left + x;
                if px < 0 || px >= self.width as i32 {
                    continue;
                }
                let i = ((py as u32 * self.width + px as u32) * 3) as usize;
                self.pixels[i..i + 3].copy_from_slice(&color);
            }
        }
    }

    /// Залить диск. Публичный, чтобы тест мог сверить его с эталонной формулой
    /// пиксель в пиксель.
    pub fn disc(&mut self, cx: i32, cy: i32, radius: i32, color: [u8; 3]) {
        // Границы кадра проверяются один раз на строку (в hline), а не на пиксель.
        let r2 = radius * radius;
        for dy in -radius..=radius {
            let y = cy + dy;
            if y < 0 || y >= self.height as i32 {
                continue;
            }
            // dx, при которых dx² + dy² <= r²  → |dx| <= sqrt(r² - dy²)
            let rem = r2 - dy * dy;
            if rem < 0 {
                continue;
            }
            let mut dx = 0;
            while (dx + 1) * (dx + 1) <= rem {
                dx += 1;
            }
            self.hline(y, cx - dx, cx + dx, color);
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
        frame.draw_into(battle, width, height, cam, override_x);
        frame
    }

    /// Нарисовать в СУЩЕСТВУЮЩИЙ буфер, переиспользуя его память.
    /// Это путь для кадрового цикла: без выделения 7.4 МБ на кадр.
    pub fn draw_into(
        &mut self,
        battle: &crate::sim::Battle,
        width: u32,
        height: u32,
        cam: Camera,
        override_x: Option<i32>,
    ) {
        // Вид берётся из контента: мод меняет палитру и размеры без пересборки.
        // На столкновения это не влияет — они считаются в мировых единицах.
        let look = battle.look();
        self.reuse_with_bg(width, height, look.bg);
        let (hx, hy) = battle.hero_pos();
        let (hpx, hpy) = cam.to_screen(hx, hy, width, height);
        self.disc(hpx, hpy, look.hero_radius, look.hero_color);

        for (_, ex, ey) in battle.enemies_xy() {
            let x = override_x.unwrap_or(ex);
            let (px, py) = cam.to_screen(x, ey, width, height);
            if look.enemy_sprite.is_empty() {
                self.disc(px, py, look.enemy_radius, look.enemy_color);
            } else {
                self.sprite(px, py, &look.enemy_sprite, look.enemy_color);
            }
        }
        for (sx, sy) in battle.shots_xy() {
            let (px, py) = cam.to_screen(sx, sy, width, height);
            self.disc(px, py, look.shot_radius, look.shot_color);
        }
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

/// Пиксель RGB565: 5 бит красного, 6 зелёного, 5 синего. Формат
/// `ANativeWindow` `WINDOW_FORMAT_RGB_565` — половина объёма кадра против
/// RGB888, и кодировать нечего: значение уходит на экран как есть.
///
/// Усечение, а не округление: `r >> 3`. Оно теряет до 7 уровней у 5-битных
/// каналов и до 3 у зелёного, и это записано в тесте явно — обещать точное
/// возвращение цвета нельзя ни одним способом упаковки.
#[inline]
pub fn rgb565(r: u8, g: u8, b: u8) -> u16 {
    ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3)
}

/// Обратное расширение для тестов и отладки: биты канала повторяются
/// в младшие разряды, чтобы белый остался белым, а чёрный — чёрным.
#[inline]
pub fn rgb565_to_rgb(v: u16) -> [u8; 3] {
    let r5 = ((v >> 11) & 0x1f) as u8;
    let g6 = ((v >> 5) & 0x3f) as u8;
    let b5 = (v & 0x1f) as u8;
    [(r5 << 3) | (r5 >> 2), (g6 << 2) | (g6 >> 4), (b5 << 3) | (b5 >> 2)]
}

/// Отказ упаковки кадра в буфер окна.
///
/// Свои поля, а не строка: вызывающий (C-ABI, JNI) переводит их в числовые
/// коды, а тест сверяет числа, а не текст сообщения.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackError {
    /// Сколько элементов нужно, чтобы кадр влез целиком.
    pub need: usize,
    /// Сколько дали.
    pub got: usize,
    /// Шаг строки, с которым просили упаковать.
    pub stride: u32,
    /// Шаг уже ширины кадра: строка не влезает физически.
    pub narrow: bool,
}

impl Frame {
    /// Сколько `u16` нужно для кадра при шаге строки `stride`.
    ///
    /// Шаг окна (`ANativeWindow_Buffer::stride`) может быть БОЛЬШЕ ширины:
    /// строка выровнена, и хвост — мусор, писать в него нельзя. Поэтому
    /// объём — `(h-1)*stride + w`, а не `w*h`: последняя строка кончается
    /// на `w`, а не на `stride`.
    pub fn rgb565_len(width: u32, height: u32, stride: u32) -> usize {
        if width == 0 || height == 0 {
            return 0;
        }
        (height as usize - 1) * stride as usize + width as usize
    }

    /// Упаковать кадр в буфер окна RGB565 построчно по `stride`.
    ///
    /// Запись идёт по строкам: пиксель `(x, y)` кадра попадает в
    /// `y * stride + x` выходного буфера, а не в `y * w + x`. Без шага
    /// картинка на экране съезжает косой — чем ниже строка, тем сильнее.
    pub fn pack_rgb565(&self, out: &mut [u16], stride: u32) -> Result<(), PackError> {
        let w = self.width as usize;
        let h = self.height as usize;
        if (stride as usize) < w {
            return Err(PackError { need: 0, got: out.len(), stride, narrow: true });
        }
        let need = Self::rgb565_len(self.width, self.height, stride);
        if out.len() < need {
            return Err(PackError { need, got: out.len(), stride, narrow: false });
        }
        let stride = stride as usize;
        for y in 0..h {
            let src = &self.pixels[y * w * 3..(y + 1) * w * 3];
            let base = y * stride;
            for (x, px) in src.chunks_exact(3).enumerate() {
                out[base + x] = rgb565(px[0], px[1], px[2]);
            }
        }
        Ok(())
    }
}
