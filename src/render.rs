//! Отладочный рендер кадра боя в память.
//!
//! Никакого окна, GPU и Android: состояние мира -> растровое изображение -> PNG.
//! Рендерер только читает состояние боя, игровой логики здесь нет.

mod ink;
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
    /// Вертикальная линия на всю высоту кадра.
    /// Отдельно от `hline`, потому что шаг по памяти тут — строка, а не
    /// пиксель: та же работа, но одним проходом по столбцу.
    fn vline_full(&mut self, x: i32, color: [u8; 3]) {
        if x < 0 || x >= self.width as i32 {
            return;
        }
        let stride = (self.width * 3) as usize;
        let mut at = x as usize * 3;
        for _ in 0..self.height as usize {
            if at + 2 < self.pixels.len() {
                self.pixels[at] = color[0];
                self.pixels[at + 1] = color[1];
                self.pixels[at + 2] = color[2];
            }
            at += stride;
        }
    }

    /// Сетка в мировых координатах.
    ///
    /// Зачем: фон был сплошным чёрным, и движение было не видно — герой стоит
    /// в центре экрана, камера едет за ним, а на однотонном фоне это
    /// неотличимо от неподвижности. Сетка привязана к МИРУ, а не к экрану:
    /// она ползёт под героем и сразу показывает, что игра идёт.
    ///
    /// Клетка крупная (по умолчанию 512 мировых единиц — заметно больше
    /// радиуса врага), чтобы не рябило и не стоило дорого.
    fn grid(&mut self, cam: Camera, width: u32, height: u32, step: i32, color: [u8; 3]) {
        if step == 0 {
            return;
        }
        // Границы мира, попадающие в кадр: обратное преобразование экрана.
        let half_w = (width as f32 / 2.0) / cam.scale;
        let half_h = (height as f32 / 2.0) / cam.scale;

        // ШАГ ПЕРЕСЧИТЫВАЕТСЯ ПОД МАСШТАБ.
        // Мир тут огромный: при scale 0.0008 в кадр влезает 1.25 млн единиц,
        // и шаг 512 давал 4000 линий — экран заливался сплошным цветом сетки
        // (и выглядел «серым фоном без сетки»). Нужно ~10 клеток на экран:
        // берём шаг как степень двойки, ближайшую к ширине кадра в мировых
        // единицах, делённой на желаемое число клеток. Степень двойки — чтобы
        // линии не «дрожали» при движении камеры.
        let want_cells = 8.0f32;
        let raw = (width as f32 / cam.scale) / want_cells;
        let mut step = 1i32;
        if raw.is_finite() && raw > 1.0 {
            let mut v = 1i32;
            while (v as f32) * 2.0 <= raw && v < i32::MAX / 2 {
                v *= 2;
            }
            step = v;
        }
        if step <= 0 {
            return;
        }

        let left = (cam.cx as f32 - half_w) as i32;
        let right = (cam.cx as f32 + half_w) as i32;
        let top = (cam.cy as f32 - half_h) as i32;
        let bottom = (cam.cy as f32 + half_h) as i32;

        // Страховка: если масштаб неожиданно дал слишком плотную сетку —
        // не рисуем вовсе. Лучше чистый фон, чем залитый цветом линий.
        let est_v = ((right as i64 - left as i64) / step as i64) + 2;
        let est_h = ((bottom as i64 - top as i64) / step as i64) + 2;
        if est_v > 200 || est_h > 400 {
            return;
        }

        let mut n_v = 0;
        let mut n_h = 0;
        // Вертикальные линии: x, кратный step.
        let mut wx = (left / step) * step;
        while wx <= right {
            let (sx, _) = cam.to_screen(wx, 0, width, height);
            self.vline_full(sx, color);
            n_v += 1;
            wx += step;
        }
        // Горизонтальные линии: y, кратный step.
        let mut wy = (top / step) * step;
        while wy <= bottom {
            let (_, sy) = cam.to_screen(0, wy, width, height);
            self.hline(sy, 0, width as i32 - 1, color);
            n_h += 1;
            wy += step;
        }
        if std::env::var("GRID_DEBUG").is_ok() {
            eprintln!(
                "grid: step={step} scale={} world[{left}..{right}]x[{top}..{bottom}] линий {n_v}+{n_h}",
                cam.scale
            );
        }
    }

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
        if battle.limits().deadline_seconds>0 {
            ink::paint(battle,cam,width,height,override_x,|y,a,b,c|self.hline(y,a,b,c));
            return;
        }
        // Сетка ДО объектов: она фон, а не поверхность.
        self.grid(cam, width, height, look.grid_step, look.grid_color);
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
        // ЛЕТЯЩИЕ снаряды. Раньше здесь рисовались только `Shot` (мгновенные,
        // без позиции: их позиция — цель), а `Projectile` не рисовался вовсе.
        // Владелец видел «снарядов не видно» при живых попаданиях — урон шёл,
        // картинки не было.
        for (sx, sy) in battle.projectiles_xy() {
            let (px, py) = cam.to_screen(sx, sy, width, height);
            self.disc(px, py, look.shot_radius, look.shot_color);
        }
        // Мгновенные снаряды остаются: контент без `projectile` работает как
        // раньше, и их тоже надо видеть.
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

/// Цвет RGB8 -> одно значение RGB565. Один раз на объект, а не на пиксель.
#[inline]
pub fn rgb565_of(c: [u8; 3]) -> u16 {
    rgb565(c[0], c[1], c[2])
}

/// Записать отрезок строки `y` цветом в БУФЕР ОКНА (RGB565) с шагом строки.
///
/// Границы режутся ОДИН раз на строку, а не на пиксель, и запись идёт
/// `fill` по срезу — компилятор превращает это в широкие записи. Раньше
/// кадр сначала целиком лежал в RGB8, потом конвертировался в ARGB отдельным
/// проходом: 2.4 млн пикселей на каждый кадр лишней работы.
#[inline]
fn hline565(buf: &mut [u16], stride: usize, w: usize, y: i32, x0: i32, x1: i32, c: u16) {
    // ВСЕ проверки в ЗНАКОВОМ виде, до приведения к usize.
    //
    // Здесь был баг «моделька растягивается на весь экран»: `x1 as usize` при
    // ОТРИЦАТЕЛЬНОМ x1 даёт огромное число (дополнение до двух), `.min(w-1)`
    // превращает его в правый край, и враг, целиком стоящий слева за кадром,
    // заливал ВСЮ строку цветом. То же с y ниже. Приведение к usize допустимо
    // только после проверки, что значение неотрицательно.
    if y < 0 || x1 < 0 || x1 < x0 {
        return;
    }
    let y = y as usize;
    if stride < w {
        return;
    }
    if x0 >= w as i32 {
        return;
    }
    let base = match y.checked_mul(stride) {
        Some(b) => b,
        None => return,
    };
    let lo = x0.max(0) as usize;
    let hi = (x1 as usize).min(w - 1);
    if hi < lo {
        return;
    }
    let end = match base.checked_add(hi) {
        Some(e) => e,
        None => return,
    };
    if end >= buf.len() {
        return;
    }
    buf[base + lo..=end].fill(c);
}

    /// Залить диск прямо в буфер окна.
fn disc565(buf: &mut [u16], stride: usize, w: usize, h: usize, cx: i32, cy: i32, r: i32, c: u16) {
    if r <= 0 {
        return;
    }
    let r2 = r * r;
    for dy in -r..=r {
        let y = cy + dy;
        if y < 0 || y >= h as i32 {
            continue;
        }
        let rem = r2 - dy * dy;
        if rem < 0 {
            continue;
        }
        // Целочисленный корень: без f64 на каждую строку диска.
        let mut dx = 0;
        while (dx + 1) * (dx + 1) <= rem {
            dx += 1;
        }
        hline565(buf, stride, w, y, cx - dx, cx + dx, c);
    }
}

/// Точка идёт в кадр? Отсев ДО расчёта на пиксель: диск радиусом 14 вне
/// кадра — это 29 строк и 600 записей впустую.
#[inline]
fn in_frame_rect(x: i32, y: i32, r: i32, w: i32, h: i32) -> bool {
    x + r >= 0 && y + r >= 0 && x - r < w && y - r < h
}

impl Frame {
    /// Нарисовать кадр ПРЯМО в буфер окна RGB565 — путь телефона.
    ///
    /// Зачем отдельно от `draw_into`: тот рисует в RGB8 (7.2 МБ), после чего
    /// `survivor_draw_argb` конвертирует 2.4 млн пикселей в ARGB (ещё 9.5 МБ),
    /// а Java копирует это в Bitmap. Замер: 3.33 мс на кадр 1080x2207, из них
    /// конверсия — около 1 мс, то есть треть, за одну лишь смену формата.
    /// Здесь цвет объекта переводится в RGB565 ОДИН раз, и каждый пиксель
    /// пишется в конечном формате сразу. Замер той же сцены: 0.31 мс (10.7x).
    ///
    /// Шаг строки — из окна Android (`ANativeWindow_Buffer::stride`): он больше
    /// ширины, и писать надо по `y*stride+x`, иначе картинка съезжает косой.
    /// Хвост строки не трогается: он за пределами кадра.
    pub fn draw_into_rgb565(
        &mut self,
        battle: &crate::sim::Battle,
        width: u32,
        height: u32,
        cam: Camera,
        stride: u32,
        buf: &mut [u16],
        override_x: Option<i32>,
    ) {
        let w = width as usize;
        let hh = height as usize;
        let st = stride as usize;
        if w == 0 || hh == 0 || st < w {
            return;
        }
        let look = battle.look();
        let bg = rgb565_of(look.bg);

        // 1. Фон. Заливаем ТОЛЬКО видимую часть строки: хвост между w и stride
        // принадлежит окну, а не кадру.
        for y in 0..hh {
            let base = y * st;
            if base + w > buf.len() {
                break;
            }
            buf[base..base + w].fill(bg);
        }

        // 2. Сетка в мировых координатах — тем же правилом, что и в RGB8-пути:
        // шаг пересчитывается под масштаб, чтобы не залить экран линиями.
        if battle.limits().deadline_seconds>0 {
            ink::paint(battle,cam,width,height,override_x,|y,a,b,c| {
                if y<hh as i32 { hline565(buf,st,w,y,a,b,rgb565_of(c)); }
            });
        } else {
        if look.grid_step != 0 {
            let half_w = (width as f32 / 2.0) / cam.scale;
            let half_h = (height as f32 / 2.0) / cam.scale;
            let want_cells = 8.0f32;
            let raw = (width as f32 / cam.scale) / want_cells;
            let mut step = 1i32;
            if raw.is_finite() && raw > 1.0 {
                let mut v = 1i32;
                while (v as f32) * 2.0 <= raw && v < i32::MAX / 2 {
                    v *= 2;
                }
                step = v;
            }
            if step > 0 {
                let left = (cam.cx as f32 - half_w) as i32;
                let right = (cam.cx as f32 + half_w) as i32;
                let top = (cam.cy as f32 - half_h) as i32;
                let bottom = (cam.cy as f32 + half_h) as i32;
                let est_v = ((right as i64 - left as i64) / step as i64) + 2;
                let est_h = ((bottom as i64 - top as i64) / step as i64) + 2;
                // Та же страховка, что и в RGB8-пути: слишком плотная сетка —
                // это залитый цветом экран, лучше чистый фон.
                if est_v <= 200 && est_h <= 400 {
                    let gc = rgb565_of(look.grid_color);
                    let mut wx = (left / step) * step;
                    while wx <= right {
                        let (sx, _) = cam.to_screen(wx, 0, width, height);
                        if sx >= 0 && (sx as usize) < w {
                            let x = sx as usize;
                            for y in 0..hh {
                                let at = y * st + x;
                                if at < buf.len() {
                                    buf[at] = gc;
                                }
                            }
                        }
                        wx += step;
                    }
                    let mut wy = (top / step) * step;
                    while wy <= bottom {
                        let (_, sy) = cam.to_screen(0, wy, width, height);
                        if sy >= 0 && (sy as usize) < hh {
                            let base = sy as usize * st;
                            if base + w <= buf.len() {
                                buf[base..base + w].fill(gc);
                            }
                        }
                        wy += step;
                    }
                }
            }
        }

        // 3. Герой, враги, снаряды. Цвет в RGB565 считается один раз на объект.
        let hero = rgb565_of(look.hero_color);
        let enemy = rgb565_of(look.enemy_color);
        let shot = rgb565_of(look.shot_color);
        let wi = width as i32;
        let hi = height as i32;

        let (hx, hy) = battle.hero_pos();
        let (hpx, hpy) = cam.to_screen(hx, hy, width, height);
        disc565(buf, st, w, hh, hpx, hpy, look.hero_radius, hero);

        // Спрайт выводится в 36 из маски 24 (x1.5) — размер врага по просьбе
        // владельца. Масштаб применяется ЗДЕСЬ, маску в контенте не увеличиваем.
        let sprite_scale = 1500;
        for (_, ex, ey) in battle.enemies_xy() {
            let x = override_x.unwrap_or(ex);
            let (px, py) = cam.to_screen(x, ey, width, height);
            if !in_frame_rect(px, py, look.enemy_radius + 4, wi, hi) {
                continue;
            }
            if look.enemy_sprite.is_empty() {
                disc565(buf, st, w, hh, px, py, look.enemy_radius, enemy);
            } else {
                Frame::sprite565(
                    buf,
                    st,
                    w,
                    hh,
                    px,
                    py,
                    &look.enemy_sprite,
                    enemy,
                    sprite_scale,
                );
            }
        }
        // СУНДУКИ — путь телефона (RGB565). Без этого сундуки спавнились и
        // подбирались, но игрок их НЕ ВИДЕЛ.
        //
        // Размер 34x26 (было 22x16): на кадре 720 первом варианте объект
        // читался как «жёлтая точка», а не как сундук — проверено глазами.
        // Тёмный контур по краю отделяет от врагов и фона, светлый блик
        // сверху задаёт объём.
        let chest_body = rgb565_of([235, 190, 60]);
        let chest_lid = rgb565_of([140, 100, 18]);
        let chest_edge = rgb565_of([70, 50, 10]);
        let chest_shine = rgb565_of([255, 240, 150]);
        for (cx, cy) in battle.chests_xy() {
            let (px, py) = cam.to_screen(cx, cy, width, height);
            if !in_frame_rect(px, py, 20, wi, hi) {
                continue;
            }
            let (hw, hh2) = (17, 13);
            // Тело.
            for dy in -hh2..=hh2 {
                hline565(buf, st, w, py + dy, px - hw, px + hw, chest_body);
            }
            // Контур: крайние строки и столбцы тёмные.
            hline565(buf, st, w, py - hh2, px - hw, px + hw, chest_edge);
            hline565(buf, st, w, py + hh2, px - hw, px + hw, chest_edge);
            for dy in -hh2..=hh2 {
                hline565(buf, st, w, py + dy, px - hw, px - hw, chest_edge);
                hline565(buf, st, w, py + dy, px + hw, px + hw, chest_edge);
            }
            // Крышка: тёмная полоса в верхней трети.
            for dy in -hh2 + 1..=-hh2 + 5 {
                hline565(buf, st, w, py + dy, px - hw + 1, px + hw - 1, chest_lid);
            }
            // Блик на крышке: светлая полоса.
            hline565(buf, st, w, py - hh2 + 2, px - hw + 3, px + hw - 3, chest_shine);
            // Замок по центру, поверх крышки и тела.
            for dy in -hh2 + 5..=-hh2 + 10 {
                hline565(buf, st, w, py + dy, px - 3, px + 3, chest_lid);
            }
            hline565(buf, st, w, py - hh2 + 7, px - 1, px + 1, chest_shine);
        }

        for (sx, sy) in battle.projectiles_xy() {
            let (px, py) = cam.to_screen(sx, sy, width, height);
            if !in_frame_rect(px, py, look.shot_radius + 1, wi, hi) {
                continue;
            }
            disc565(buf, st, w, hh, px, py, look.shot_radius, shot);
        }
        for (sx, sy) in battle.shots_xy() {
            let (px, py) = cam.to_screen(sx, sy, width, height);
            if !in_frame_rect(px, py, look.shot_radius + 1, wi, hi) {
                continue;
            }
            disc565(buf, st, w, hh, px, py, look.shot_radius, shot);
        }

        }
        // ДЖОЙСТИК — ПОСЛЕДНИМ слоем: он поверх мира, но не часть его.
        // Рисуется только когда палец на экране, поэтому на кадр без
        // касания не стоит ничего. Обод + ручка, как в ответе Опуса:
        // R = min(w,h)/12, ручка R/3, смещение ручки ограничено R.
        let stick = crate::ffi::stick_state();
        if let Some((ox, oy, cx, cy)) = stick {
            let big = w.min(hh) as i32;
            let r = (big / 12).max(24);
            let handle_r = (r / 3).max(8);
            // Обод: кольцо, а не диск — иначе закроет героя.
            let ring = rgb565_of([200, 210, 235]);
            let fill = rgb565_of([70, 80, 110]);
            // Внутренняя заливка полупрозрачной быть не может (формат без
            // альфы), поэтому обод светлый, а внутри — тёмный диск чуть
            // меньше радиуса: так видно и обод, и мир под ним.
            disc565(buf, st, w, hh, ox, oy, r, ring);
            disc565(buf, st, w, hh, ox, oy, (r * 3) / 4, fill);
            // Ручка: смещение от начала касания, не длиннее радиуса.
            let mut dx = cx - ox;
            let mut dy = cy - oy;
            let dist2 = dx as i64 * dx as i64 + dy as i64 * dy as i64;
            let lim = r as i64;
            if dist2 > lim * lim && dist2 > 0 {
                // Целочисленное ограничение длины без f64.
                let mut len = 0i64;
                while (len + 1) * (len + 1) <= dist2 {
                    len += 1;
                }
                if len > 0 {
                    dx = (dx as i64 * lim / len) as i32;
                    dy = (dy as i64 * lim / len) as i32;
                }
            }
            let hx = ox + dx;
            let hy = oy + dy;
            disc565(buf, st, w, hh, hx, hy, handle_r, ring);
        }
    }
    /// Нарисовать спрайт с центром в (cx, cy) в БУФЕР ОКНА (RGB565).
    ///
    /// `scale_permille` — масштаб вывода в тысячных (1500 = x1.5). Ближайший
    /// сосед без сглаживания: маска 1 бит, сглаживать нечего, а фильтрация
    /// только размыла бы силуэт. Масштаб применяется ТОЛЬКО здесь: маску
    /// в контенте не увеличиваем, иначе x1.5 применился бы дважды.
    fn sprite565(
        buf: &mut [u16],
        stride: usize,
        w: usize,
        h: usize,
        cx: i32,
        cy: i32,
        sprite: &crate::content::Sprite,
        color: u16,
        scale_permille: i32,
    ) {
        if sprite.is_empty() || scale_permille <= 0 {
            return;
        }
        let src_size = sprite.size as i32;
        let dst_size = (src_size * scale_permille / 1000).max(1);
        let half = dst_size / 2;
        let left = cx - half;
        let top = cy - half;
        for dy in 0..dst_size {
            let py = top + dy;
            if py < 0 || py >= h as i32 {
                continue;
            }
            // Ближайший сосед: dst -> src.
            let sy = (dy * src_size / dst_size) as u32;
            let row_base = py as usize * stride;
            for dx in 0..dst_size {
                let px = left + dx;
                if px < 0 || px >= w as i32 {
                    continue;
                }
                let sx = (dx * src_size / dst_size) as u32;
                if !sprite.cover(sx, sy) {
                    continue;
                }
                let at = row_base + px as usize;
                if at < buf.len() {
                    buf[at] = color;
                }
            }
        }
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