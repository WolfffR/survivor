//! Снаряды: выстрел, веер, полёт.
//!
//! Вынесено из `sim.rs`. Методы остаются частью `impl Battle`:
//! несколько `impl`-блоков для одного типа в одном крейте законны,
//! а дочерний модуль видит приватные поля родителя — поэтому перенос
//! не потребовал ни одного изменения в вызовах.

use hecs::{Entity, World};

use super::*;

impl Battle {
    /// Родить летящий снаряд в сторону цели.
    ///
    /// Направление считается один раз, целыми в MILLI: длина нормализуется
    /// вручную, без f32, чтобы тот же сид давал тот же полёт на любой машине.
    pub(super) fn spawn_projectile(
        &mut self,
        target: Entity,
        damage: i32,
        pdef: crate::content::ProjectileDef,
    ) -> Result<(), PlayError> {
        let Ok(hero) = self.world.get::<&Pos>(self.hero) else {
            return Ok(());
        };
        let (hx, hy) = (hero.x, hero.y);
        drop(hero);
        let Ok(tp) = self.world.get::<&Pos>(target) else {
            return Ok(());
        };
        let (dx, dy) = (tp.x - hx, tp.y - hy);
        drop(tp);
        // Нормализация целыми: len = sqrt(dx^2+dy^2) через целочисленный корень,
        // чтобы не зависеть от f32-округления.
        let len = isqrt64((dx as i64 * dx as i64 + dy as i64 * dy as i64) as u64);
        let (dir_x, dir_y) = if len == 0 {
            // Цель ровно на герое: стреляем вправо, чтобы снаряд не стоял.
            (1000, 0)
        } else {
            (
                ((dx as i64) * 1000 / len as i64) as i32,
                ((dy as i64) * 1000 / len as i64) as i32,
            )
        };
        self.projectile_speed = pdef.speed;
        self.world.spawn((
            Pos { x: hx, y: hy },
            Projectile {
                damage,
                dir_x_milli: dir_x,
                dir_y_milli: dir_y,
                rem_x: 0,
                rem_y: 0,
                ttl: pdef.ttl,
            },
        ));
        Ok(())
    }

    /// Родить летящий снаряд в сторону цели.
    ///
    /// Направление считается один раз, целыми в MILLI: длина нормализуется
    /// вручную, без f32, чтобы тот же сид давал тот же полёт на любой машине.
    /// Веер дополнительных снарядов — детерминированно, без ГСЧ.
    ///
    /// Поворот направления на 90°/180°/270° — это обмен и смена знака
    /// компонент, то есть ТОЧНО и без sin/cos. Так веер одинаков на всех
    /// платформах при одном сиде, а `shot_index` разносит залпы по кругу,
    /// чтобы дополнительные снаряды не летели всегда в одну и ту же сторону.
    pub(super) fn spawn_projectile_fan(
        &mut self,
        target: Entity,
        damage: i32,
        pdef: crate::content::ProjectileDef,
        extra: i32,
        shot_index: u32,
    ) -> Result<(), PlayError> {
        let Ok(hero) = self.world.get::<&Pos>(self.hero) else {
            return Ok(());
        };
        let (hx, hy) = (hero.x, hero.y);
        drop(hero);
        let Ok(tp) = self.world.get::<&Pos>(target) else {
            return Ok(());
        };
        let (dx, dy) = (tp.x - hx, tp.y - hy);
        drop(tp);
        let len = isqrt64((dx as i64 * dx as i64 + dy as i64 * dy as i64) as u64);
        let (bx, by) = if len == 0 {
            (1000, 0)
        } else {
            (
                ((dx as i64) * 1000 / len as i64) as i32,
                ((dy as i64) * 1000 / len as i64) as i32,
            )
        };
        for k in 0..extra {
            // Каждый дополнительный снаряд — поворот на 90° шагами.
            // Поворот (x, y) на 90° по часовой: (y, -x).
            let mut vx = bx;
            let mut vy = by;
            let turns = 1 + ((shot_index as i32 + k) % 3);
            for _ in 0..turns {
                let nx = vy;
                let ny = -vx;
                vx = nx;
                vy = ny;
            }
            self.projectile_speed = pdef.speed;
            self.world.spawn((
                Pos { x: hx, y: hy },
                Projectile {
                    damage,
                    dir_x_milli: vx,
                    dir_y_milli: vy,
                    rem_x: 0,
                    rem_y: 0,
                    ttl: pdef.ttl,
                },
            ));
        }
        Ok(())
    }

    /// Полёт снарядов: сдвинуть, проверить отрезок пути, при попадании — урон.
    ///
    /// Цель фиксируется на выстреле и не меняется: снаряд летит прямо. Если
    /// цель ушла с траектории, снаряд пролетает мимо и умирает по ttl — это и
    /// есть разница с мгновенным уроном, которую мы вводим.
    pub(super) fn fly_projectiles(&mut self) -> Result<(), PlayError> {
        // Собираем всё до изменений: иначе запрос по миру во время despawn
        // читает уже изменённое состояние.
        struct Flying {
            e: Entity,
            ax: i32,
            ay: i32,
            dmg: i32,
            dir_x: i32,
            dir_y: i32,
            rem_x: i64,
            rem_y: i64,
            ttl: u32,
            speed: i32,
        }
        let mut flying: Vec<Flying> = Vec::new();
        for (e, (pos, pr)) in self.world.query::<(&Pos, &Projectile)>().iter() {
            flying.push(Flying {
                e,
                ax: pos.x,
                ay: pos.y,
                dmg: pr.damage,
                dir_x: pr.dir_x_milli,
                dir_y: pr.dir_y_milli,
                rem_x: pr.rem_x,
                rem_y: pr.rem_y,
                ttl: pr.ttl,
                speed: self.projectile_speed,
            });
        }
        // Стабильный порядок: снаряд с меньшим адресом сущности бьёт первым.
        // Порядок обхода hecs — не контракт, а детерминизм — контракт.
        flying.sort_by_key(|f| f.e.to_bits().get());

        for f in flying {
            if f.ttl == 0 {
                self.world.despawn(f.e).ok();
                continue;
            }
            let (bx, rem_x) = advance(f.ax, f.rem_x, f.dir_x, f.speed);
            let (by, rem_y) = advance(f.ay, f.rem_y, f.dir_y, f.speed);

            // Первое попадание ВДОЛЬ пути, а не первое выданное запросом.
            let mut best: Option<(u32, Entity)> = None;
            // Радиус попадания = тело снаряда ПЛЮС тело цели: стрелять в
            // точку нельзя, иначе снаряд проходит мимо врага радиусом 14
            // при радиусе попадания 5 и «выстрел не наносит урона».
            // Радиус цели берём из того же Look, что и рисунок.
            for (e, (pos, hp, tag)) in self.world.query::<(&Pos, &Hp, &Tag)>().iter() {
                let radius = (self.look.shot_radius + tag.radius).max(1);
                // Герой тоже в Pos+Hp и стоит ровно на дуле: без этой проверки
                // снаряд бьёт СТРЕЛКА на первом тике (t=0) и не летит вовсе.
                if e == f.e || e == self.hero || hp.cur <= 0 {
                    continue;
                }
                if let Some(t) = hit_fraction_milli(f.ax, f.ay, bx, by, pos.x, pos.y, radius) {
                    let better = match best {
                        None => true,
                        Some((bt, be)) => {
                            t < bt || (t == bt && e.to_bits().get() < be.to_bits().get())
                        }
                    };
                    if better {
                        best = Some((t, e));
                    }
                }
            }

            let damage=self.damage(f.dmg);
            match best {
                Some((_, target)) => {
                    // Присвоение и запись в журнал — РАЗНЫЕ заимствования:
                    // `world.get::<&mut Hp>` держит `&self.world` до конца
                    // блока `if let`, а `note()` берёт `&mut self` целиком.
                    // Поэтому забираем hp внутри блока, а журнал пишем после.
                    let after = if let Ok(mut hp) = self.world.get::<&mut Hp>(target) {
                        hp.cur -= damage;
                        Some(hp.cur)
                    } else {
                        None
                    };
                    if let Some(after) = after {
                        let name = self.name_of(target);
                        self.note(format!(
                            "тик {}: снаряд попал в {name}, урон {}, hp {after}",
                            self.tick, damage
                        ));
                        self.events.push(Ev::Hit {
                            spell: "снаряд".into(),
                            target: name,
                            damage,
                            hp_after: after,
                        });
                    }
                    self.world.despawn(f.e).ok();
                }
                None => {
                    // Промах: живём дальше, если есть время.
                    if f.ttl <= 1 {
                        self.world.despawn(f.e).ok();
                    } else {
                        if let Ok(mut pos) = self.world.get::<&mut Pos>(f.e) {
                            pos.x = bx;
                            pos.y = by;
                        }
                        if let Ok(mut pr) = self.world.get::<&mut Projectile>(f.e) {
                            pr.rem_x = rem_x;
                            pr.rem_y = rem_y;
                            pr.ttl -= 1;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
