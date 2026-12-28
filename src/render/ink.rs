//! Один набор штрихов для кадров RGB8 и прямой поверхности RGB565.
use super::Camera;
use crate::sim::{Battle, Shape};

type Ink = [u8; 3];
const BLACK: Ink = [8, 10, 14];
const BONE: Ink = [240, 230, 200];
const GOLD: Ink = [247, 183, 77];
const ICE: Ink = [108, 224, 210];
const RED: Ink = [234, 76, 61];
const VIOLET: Ink = [193, 154, 243];

struct Brush<F>(F);
impl<F: FnMut(i32, i32, i32, Ink)> Brush<F> {
    fn dash(&mut self, x: i32, y: i32, u: i32, v: i32, r: i32, c: Ink) {
        let n = (u - x).abs().max((v - y).abs()).clamp(1, 4096);
        for i in 0..=n {
            let px = x + (u - x) * i / n;
            let py = y + (v - y) * i / n;
            let w = r * (n * 2 - i) / (n * 2);
            (self.0)(py, px - w, px + w, c);
            if r > 0 {
                (self.0)(py + 1, px - w, px + w, c);
            }
        }
    }
    fn stroke(&mut self, x: i32, y: i32, u: i32, v: i32, r: i32, c: Ink) {
        self.dash(x, y, u, v, r, c);
        if r > 1 {
            self.dash(x - 2, y + r / 2, u + 1, v + 1, r / 2, c);
            self.dash(x + 1, y - r / 2, u - 2, v - 2, 1, c);
        }
    }
    fn ring(&mut self, x: i32, y: i32, r: i32, width: i32, c: Ink) {
        let point = |i: i32| {
            let a = i as f32 * std::f32::consts::TAU / 48.;
            let rad = (r + (i * 19 % 5) - 2) as f32;
            (x + (a.cos() * rad) as i32, y + (a.sin() * rad) as i32)
        };
        for i in 0..48 {
            if i % 13 == 7 {
                continue;
            }
            let (a, b) = point(i);
            let (u, v) = point(i + 1);
            self.dash(a, b, u, v, width, c);
        }
    }
    fn gem(&mut self, x: i32, y: i32, r: i32, c: Ink) {
        for j in -r..=r {
            let d = (r - j.abs()) * 3 / 4;
            (self.0)(y + j, x - d, x + d, c);
        }
    }
    fn enemy(&mut self, x: i32, y: i32, r: i32, c: Ink) {
        for j in -r..=r {
            let d = ((r * r - j * j) as f32).sqrt() as i32;
            let edge = (j * 31 + x).rem_euclid(5);
            (self.0)(y + j, x - d - edge, x + d + 2, BLACK);
            if j % 7 != 2 {
                (self.0)(y + j, x - d + edge, x + d - 3, c);
            }
            (self.0)(y + j, x - d * 2 / 3, x + d / 2, BLACK);
        }
        if r <= 13 {
            for i in -1..=1 {
                self.dash(x + i * 5, y - 3, x + i * 11, y - 20, 2, c);
            }
            self.gem(x, y, 5, ICE);
            return;
        }
        for sign in [-1, 1] {
            let sx = x + sign * r / 2;
            if r >= 40 {
                self.dash(sx, y - r / 3, x + sign * r, y - r, 5, [102, 67, 61]);
                self.stroke(
                    sx,
                    y - r / 3,
                    x + sign * r / 2,
                    y - r - r / 3,
                    r / 5,
                    [124, 85, 66],
                );
            } else {
                self.stroke(sx, y - r / 3, x + sign * r, y - r - r / 3, r / 4, c);
            }
            self.dash(sx, y + r / 2, x + sign * r, y + r + 3, r / 5, BLACK);
            if r >= 30 {
                self.stroke(sx, y, x + sign * r * 3 / 2, y - r / 2, 5, RED);
                self.dash(sx, y - 3, x + sign * r, y + r / 2, 3, GOLD);
            }
        }
        self.gem(x, y, (r / 3).max(4), if r >= 30 { GOLD } else { RED });
        self.dash(x - r / 3, y + 1, x + r / 3, y - 2, 1, BONE);
    }
    fn ruin(&mut self, x: i32, y: i32, k: u8, used: bool) {
        let c = if used {
            [62, 62, 64]
        } else {
            [ICE, VIOLET, GOLD][k as usize]
        };
        self.ring(x, y, 63, 2, [54, 57, 61]);
        for i in -3i32..=3 {
            self.stroke(x - 38, y + 24 + i * 3, x + 38, y + 22 + i * 3, 3, BLACK);
        }
        for i in [-1, 1] {
            self.stroke(x + 31 * i, y + 23, x + 26 * i, y - 22, 7, c);
            self.dash(x + 40 * i, y + 25, x + 32 * i, y - 10, 3, c);
        }
        self.stroke(x - 41, y + 20, x + 39, y + 18, 3, c);
        match k {
            0 => {
                self.gem(x, y - 12, 16, c);
                self.ring(x, y - 14, 24, 1, c);
            }
            1 => {
                for i in [-1, 1] {
                    for j in 0..4 {
                        self.stroke(x, y + 5 - 6 * j, x + i * 21, y - 6 - 6 * j, 2, c);
                    }
                }
            }
            _ => {
                self.stroke(x - 38, y - 17, x, y - 46, 4, c);
                self.stroke(x + 38, y - 17, x, y - 46, 4, c);
                self.stroke(x, y - 19, x, y + 7, 3, c);
                self.stroke(x - 10, y - 10, x + 12, y - 11, 2, c);
            }
        }
    }
    fn chest(&mut self, x: i32, y: i32) {
        self.ring(x, y, 45, 2, [151, 100, 44]);
        for j in -22i32..=21 {
            let w = 30 - (-j - 12).max(0);
            let c = if j.abs() >= 18 || (-5..=-2).contains(&j) {
                GOLD
            } else {
                [103, 51, 23]
            };
            (self.0)(y + j, x - w, x + w, c);
        }
        for i in [-23, 23] {
            self.stroke(x + i, y - 17, x + i, y + 22, 3, GOLD);
        }
        self.gem(x, y - 1, 12, BONE);
        self.gem(x, y - 1, 6, BLACK);
        for i in -2..=2 {
            self.dash(
                x + i * 10,
                y - 31,
                x + i * 17,
                y - 49 + i.abs() * 5,
                2,
                GOLD,
            );
        }
    }
    fn rune(&mut self, x: i32, y: i32, k: u8) {
        let c = [RED, VIOLET, ICE, GOLD][k as usize];
        self.gem(x, y, 34, c);
        self.gem(x, y, 29, BLACK);
        match k {
            0 => {
                for i in [-5, 5] {
                    self.stroke(x + i - 5, y + 11, x + i + 5, y - 12, 3, c);
                }
            }
            1 => {
                self.ring(x, y, 10, 2, c);
                self.stroke(x - 10, y + 13, x + 11, y - 15, 2, c);
            }
            2 => {
                self.stroke(x - 8, y - 10, x - 8, y + 7, 3, c);
                self.stroke(x + 8, y - 10, x + 8, y + 7, 3, c);
                self.stroke(x - 9, y + 8, x + 9, y + 8, 3, c);
            }
            _ => {
                for i in [-1, 1] {
                    self.stroke(x + i * 10, y - 11, x - i * 10, y + 11, 3, c);
                }
            }
        }
    }
}

pub(super) fn paint(
    b: &Battle,
    cam: Camera,
    w: u32,
    h: u32,
    override_x: Option<i32>,
    line: impl FnMut(i32, i32, i32, Ink),
) {
    let mut pen = Brush(line);
    let at = |x, y| cam.to_screen(x, y, w, h);
    let visible =
        |x: i32, y: i32| x >= -100 && y >= -100 && x < w as i32 + 100 && y < h as i32 + 100;
    let look = b.look();
    // Гравюра привязана к миру. Штрихи не дрожат при неподвижной камере.
    let scale = cam.scale.clamp(0.1, 10.);
    let left = cam.cx - (w as f32 * 0.5 / scale) as i32;
    let top = cam.cy - (h as f32 * 0.5 / scale) as i32;
    for i in left.div_euclid(96) - 1..=(2 * cam.cx - left).div_euclid(96) + 1 {
        for j in top.div_euclid(96) - 1..=(2 * cam.cy - top).div_euclid(96) + 1 {
            let hash = (i.wrapping_mul(73856093) ^ j.wrapping_mul(19349663)) as u32;
            let (x, y) = at(
                i * 96 + (hash % 64) as i32,
                j * 96 + (hash / 91 % 61) as i32,
            );
            for n in 0..(hash % 8 + 3) as i32 {
                let d = ((hash >> n) % 43) as i32;
                pen.dash(
                    x + 4 * n,
                    y + 3 * n,
                    x + d + 4 * n,
                    y + 3 * n - d / 2,
                    1,
                    [31, 34, 37],
                );
            }
            if hash % 13 == 0 {
                pen.stroke(x - 43, y + 9, x + 28, y - 15, 3, [41, 42, 42]);
            }
        }
    }
    if let Some((cx, cy, _)) = b.arena() {
        let (x, y) = at(cx, cy);
        let r = (b.limits().arena_radius as f32 * scale) as i32;
        for i in [-1, 1] {
            pen.stroke(x - r, y + i * r, x + r, y + i * r, 5, RED);
            pen.stroke(x + i * r, y - r, x + i * r, y + r, 5, RED);
            for d in (-r..r).step_by(30) {
                pen.dash(x + d, y + i * r, x + d + 10, y + i * (r + 15), 2, RED);
                pen.dash(x + i * r, y + d, x + i * (r + 15), y + d + 10, 2, RED);
            }
        }
    } else {
        for (u, v, k, used) in b.sites() {
            let (x, y) = at(u, v);
            if visible(x, y) {
                pen.ruin(x, y, k, used);
            }
        }
    }
    for (u, v, k) in b.markers() {
        let (x, y) = at(u, v);
        if !visible(x, y) {
            continue;
        }
        match k {
            0 => {
                pen.gem(x, y, 10, [36, 105, 109]);
                pen.gem(x, y, 7, ICE);
                pen.gem(x - 1, y - 2, 3, BONE);
            }
            1 => pen.gem(x, y, 9, GOLD),
            _ => pen.ring(x, y, 19, 3, RED),
        }
    }
    for (u, v, r) in b.bodies() {
        let (x, y) = at(override_x.unwrap_or(u), v);
        if visible(x, y) {
            pen.enemy(
                x,
                y,
                (r as f32 * scale).clamp(4., 100.) as i32,
                look.enemy_color,
            );
        }
    }
    for t in b.traces() {
        let (x, y) = at(t.origin.0, t.origin.1);
        let r = (t.radius as f32 * scale).min(3000.) as i32;
        let width = (t.end.saturating_sub(b.tick()) / 2) as i32 + 1;
        let (dx, dy) = ((r as f32 * t.dir.0) as i32, (r as f32 * t.dir.1) as i32);
        match t.shape {
            Shape::Cross => {
                pen.stroke(x - r, y, x + r, y, width, GOLD);
                pen.stroke(x, y - r, x, y + r, width, GOLD);
            }
            Shape::Beam => {
                pen.stroke(x, y, x + dx, y + dy, width, ICE);
                pen.dash(x, y, x + dx, y + dy, 1, BONE);
            }
            Shape::Blast => {
                pen.ring(x, y, r, width, if t.dir == (0., 0.) { ICE } else { GOLD });
                pen.ring(x, y, r * 9 / 10, 1, BONE);
            }
            Shape::Halo => {
                pen.ring(x, y, r, width, VIOLET);
                pen.ring(x, y, r / 2, 2, VIOLET);
            }
            Shape::Cone => {
                let mut last = (x, y);
                for i in -8..=8 {
                    let a = i as f32 * std::f32::consts::PI / 32.;
                    let p = (
                        x + (dx as f32 * a.cos() - dy as f32 * a.sin()) as i32,
                        y + (dx as f32 * a.sin() + dy as f32 * a.cos()) as i32,
                    );
                    pen.stroke(last.0, last.1, p.0, p.1, width, ICE);
                    last = p;
                }
                pen.dash(last.0, last.1, x, y, width, ICE);
            }
        }
    }
    // Светлая кромка остаётся видимой в самой плотной волне.
    if let Some((cx, cy, _)) = b.arena() {
        let (x, y) = at(cx, cy);
        let r = (b.limits().arena_radius as f32 * scale) as i32;
        for i in [-1, 1] {
            pen.dash(x - r, y + i * r, x + r, y + i * r, 2, [255, 146, 91]);
            pen.dash(x + i * r, y - r, x + i * r, y + r, 2, [255, 146, 91]);
        }
    }
    for (u, v) in b.chests_xy() {
        let (x, y) = at(u, v);
        pen.chest(x, y);
    }
    for &(u, v, k, _) in b.runes() {
        let (x, y) = at(u, v);
        pen.rune(x, y, k);
    }
    for (u, v) in b.projectiles_xy() {
        let (x, y) = at(u, v);
        pen.gem(x, y, look.shot_radius, look.shot_color);
        pen.gem(x, y, 4, BONE);
    }
    let (u, v) = b.hero_pos();
    let (x, y) = at(u, v);
    let c = if b.hidden() { VIOLET } else { look.hero_color };
    pen.ring(
        x,
        y,
        32,
        1,
        if b.hidden() { VIOLET } else { [117, 110, 89] },
    );
    for j in -20i32..=18 {
        let d = if j < -7 {
            (j + 22) * 4 / 5
        } else {
            10 + (j + 7) / 3
        };
        (pen.0)(y + j, x - d, x + d, c);
    }
    for i in -2..=2 {
        pen.dash(x + i * 6, y + 9, x + i * 9 - 6, y + 25 - (i * i), 3, c);
    }
    pen.gem(x, y - 7, 10, BLACK);
    pen.dash(x - 4, y - 8, x + 4, y - 8, 1, ICE);
    pen.stroke(x + 15, y + 20, x + 24, y - 25, 2, GOLD);
    pen.gem(x + 24, y - 24, 6, ICE);
}
