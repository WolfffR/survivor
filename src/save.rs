//! Сейв прогресса: атомарная запись и проверка модов при загрузке.
//!
//! Правила из ARCHITECTURE:
//! - временный файл в том же каталоге, запись, `sync_all`, потом `rename`;
//! - старый сейв заранее НЕ удаляется: пока rename не прошёл, на диске
//!   остаётся целый прошлый файл;
//! - в сейв пишутся ключи и версии модов, не индексы: порядок загрузки
//!   не имеет права менять смысл сейва;
//! - нет мода, с которым сейв записан, — отказ загрузки, а не молчаливый сброс.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::content::{Content, ModRef};
use crate::sim::Battle;

/// Версия формата сейва. Растёт, когда меняется смысл полей.
pub const SAVE_SCHEMA: u32 = 5;

#[derive(Debug)]
pub struct SaveError {
    pub field: String,
    pub detail: String,
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "сейв: {} — {}", self.field, self.detail)
    }
}

impl std::error::Error for SaveError {}

fn e(field: &str, detail: impl Into<String>) -> SaveError {
    SaveError { field: field.to_string(), detail: detail.into() }
}

/// Прогресс забега. Это не мир боя: восстанавливать позиции врагов и
/// середину тика из сейва нельзя — сейв пишется на границе волны.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Save {
    pub run_state: crate::sim::RunState,
    pub schema: u32,
    /// Моды и их версии, с которыми сейв записан. По алфавиту.
    pub mods: Vec<ModRef>,
    pub tick: u32,
    pub hero_hp: i32,
    pub hero_x: i32,
    pub hero_y: i32,
    pub bonus: i32,
    pub choice_serial: u64,
    /// На какой волне забег и сколько порций каждой волны уже вышло.
    /// Без этого загрузка начинала забег заново: `Battle::new` спавнит
    /// первую волну и не знает, что она давно пройдена.
    pub wave_index: usize,
    pub fired: Vec<u32>,
    /// Сколько врагов вышло за бой — по нему опознаётся пауза между порциями,
    /// на которой открывался выбор.
    pub spawned_so_far: u32,
    /// Выбор улучшения уже был в забеге (режим «один раз за бой»).
    pub chose: bool,
    /// Когда выстрелит каждое интервальное заклинание: ключ и абсолютный тик.
    /// Тик без расписания не восстанавливает ритм: после загрузки заклинание
    /// выстрелило бы сразу вместо «через остаток интервала».
    pub spells: Vec<(String, u32)>,
    /// Накопленный опыт и число пройденных ступеней.
    ///
    /// Схемы 1–2 их не знали, и это не ошибка чтения: в тех забегах уровней
    /// не было вовсе, поэтому 0 — правда про тот забег, а не потеря прогресса.
    /// Награды ступеней лежат в `bonus` числом и второй раз не выдаются.
    pub xp: i64,
    pub level: u32,
    /// Класс, которым играется забег (`mod:id`). Схемы 1–3 его не знали,
    /// и `None` — правда о тех забегах: класса в них не выбирали вовсе.
    ///
    /// Без этого поля загрузка собирала бой классом из КОНТЕНТА, то есть
    /// забег «стеклянного» героя продолжался бы «странником» с чужими
    /// статами и чужим набором заклинаний.
    pub class: Option<String>,
}

impl Save {
    /// Снять прогресс с боя.
    pub fn from_battle(b: &Battle) -> Self {
        let (x, y) = b.hero_pos();
        Self {
            schema: SAVE_SCHEMA,
            run_state:b.expedition_snapshot(),
            mods: Vec::new(),
            tick: b.tick(),
            hero_hp: b.hero_hp(),
            hero_x: x,
            hero_y: y,
            bonus: b.bonus(),
            choice_serial: b.choice_serial(),
            wave_index: b.wave_progress().0,
            fired: b.wave_progress().1,
            spawned_so_far: b.wave_progress().2,
            chose: b.chose(),
            spells: b.spell_schedule(),
            xp: b.xp(),
            level: b.level(),
            class: b.class_key().map(|k| k.to_string()),
        }
    }

    /// То же, но с записанным списком модов контента.
    pub fn from_battle_with_mods(b: &Battle, content: &Content) -> Self {
        let mut s = Self::from_battle(b);
        s.mods = content.mods.clone();
        s
    }

    /// Снимок для продолжения боя. `sim` не знает о `Save`, поэтому
    /// перевод между форматом файла и формой состояния живёт здесь.
    pub fn snapshot(&self) -> crate::sim::Snapshot {
        crate::sim::Snapshot {
            run_state:self.run_state.clone(),
            tick: self.tick,
            hero_hp: self.hero_hp,
            hero_x: self.hero_x,
            hero_y: self.hero_y,
            bonus: self.bonus,
            choice_serial: self.choice_serial,
            wave_index: self.wave_index,
            fired: self.fired.clone(),
            spawned_so_far: self.spawned_so_far,
            chose: self.chose,
            spells: self.spells.clone(),
            xp: self.xp,
            level: self.level,
            class: self.class.clone(),
        }
    }

    pub fn to_json(&self) -> String {
        let mods: Vec<Value> = self
            .mods
            .iter()
            .map(|m| serde_json::json!({ "id": m.id, "version": m.version }))
            .collect();
        let spells: Vec<Value> = self
            .spells
            .iter()
            .map(|(k, next)| serde_json::json!({ "key": k, "next": next }))
            .collect();
        serde_json::json!({
            "schema": self.schema,
            "expedition":self.run_state,
            "mods": mods,
            "tick": self.tick,
            "hero": { "x": self.hero_x, "y": self.hero_y, "hp": self.hero_hp },
            "bonus": self.bonus,
            "choice_serial": self.choice_serial,
            "waves": {
                "index": self.wave_index,
                "fired": self.fired,
                "spawned": self.spawned_so_far,
                "chose": self.chose,
            },
            "spells": spells,
            "progress": { "xp": self.xp, "level": self.level },
            "class": self.class,
        })
        .to_string()
    }

    pub fn parse(text: &str, name: &str) -> Result<Self, SaveError> {
        let v: Value = serde_json::from_str(text)
            .map_err(|err| e("-", format!("битый json в {name}: {err}")))?;
        let obj = v
            .as_object()
            .ok_or_else(|| e("-", format!("корень {name} должен быть объектом")))?;
        let schema = obj
            .get("schema")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| e("schema", "нет версии схемы"))? as u32;
        // Сейв из будущего не читаем: поля могли поменять смысл.
        if schema > SAVE_SCHEMA {
            return Err(e(
                "schema",
                format!("сейв версии {schema}, игра понимает до {SAVE_SCHEMA}"),
            ));
        }
        let mods_v = obj
            .get("mods")
            .and_then(|v| v.as_array())
            .ok_or_else(|| e("mods", "нет списка модов"))?;
        let mut mods = Vec::new();
        for (i, m) in mods_v.iter().enumerate() {
            let id = m
                .get("id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| e("mods", format!("мод #{i} без id")))?;
            let version = m.get("version").and_then(|v| v.as_str()).unwrap_or("");
            mods.push(ModRef { id: id.to_string(), version: version.to_string() });
        }
        let int = |key: &str| -> Result<i64, SaveError> {
            obj.get(key)
                .and_then(|v| v.as_i64())
                .ok_or_else(|| e(key, "нет числа"))
        };
        let hero = obj
            .get("hero")
            .and_then(|v| v.as_object())
            .ok_or_else(|| e("hero", "нет состояния героя"))?;
        let hind = |key: &str| -> Result<i64, SaveError> {
            hero.get(key)
                .and_then(|v| v.as_i64())
                .ok_or_else(|| e("hero", format!("нет поля {key}")))
        };
        // Прогресс волн и расписание заклинаний — поля схемы 2. Сейв схемы 1
        // их не содержит, и это не ошибка: он читается с началом забега,
        // потому что больше про него ничего не известно.
        let waves = obj.get("waves").and_then(|v| v.as_object());
        let wave_index = match waves.and_then(|w| w.get("index")) {
            None => 0,
            Some(v) => v
                .as_u64()
                .ok_or_else(|| e("waves.index", "номер волны — целое"))?
                as usize,
        };
        let fired: Vec<u32> = match waves.and_then(|w| w.get("fired")) {
            None => Vec::new(),
            Some(v) => v
                .as_array()
                .ok_or_else(|| e("waves.fired", "порции волн — массив"))?
                .iter()
                .map(|n| {
                    n.as_u64()
                        .map(|n| n as u32)
                        .ok_or_else(|| e("waves.fired", "порция — целое >= 0"))
                })
                .collect::<Result<_, _>>()?,
        };
        let spawned_so_far = waves
            .and_then(|w| w.get("spawned"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        let chose = waves
            .and_then(|w| w.get("chose"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let spells: Vec<(String, u32)> = match obj.get("spells") {
            None => Vec::new(),
            Some(v) => v
                .as_array()
                .ok_or_else(|| e("spells", "расписание заклинаний — массив"))?
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    let key = item
                        .get("key")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| e("spells", format!("заклинание #{i} без key")))?;
                    let next = item
                        .get("next")
                        .and_then(|v| v.as_u64())
                        .ok_or_else(|| e("spells", format!("заклинание {key} без next")))?;
                    Ok((key.to_string(), next as u32))
                })
                .collect::<Result<_, SaveError>>()?,
        };
        let progress = obj.get("progress");
        let xp = progress
            .and_then(|p| p.get("xp"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        if xp < 0 {
            return Err(e("progress.xp", "опыт не может быть отрицательным"));
        }
        let level = progress
            .and_then(|p| p.get("level"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        // Поле схемы 4. Не строка в JSON — отказ: молча играть другим классом
        // значит отдать игроку чужие статы без единого признака подмены.
        let class = match obj.get("class") {
            None | Some(Value::Null) => None,
            Some(Value::String(k)) => Some(k.clone()),
            Some(_) => return Err(e("class", "класс в сейве — строка mod:id")),
        };
        Ok(Self {
            schema,
            run_state: if schema<5 {Default::default()} else {
                serde_json::from_value(v["expedition"].clone())
                    .map_err(|why|e("expedition",format!("повреждён забег: {why}")))?
            },
            mods,
            tick: int("tick")? as u32,
            hero_hp: hind("hp")? as i32,
            hero_x: hind("x")? as i32,
            hero_y: hind("y")? as i32,
            bonus: int("bonus")? as i32,
            choice_serial: obj.get("choice_serial").and_then(|v| v.as_u64()).unwrap_or(0),
            wave_index,
            fired,
            spawned_so_far,
            chose,
            spells,
            xp,
            level,
            class,
        })
    }

    /// Сейв, записанный не с этим набором модов, не загружается.
    ///
    /// Молчаливый сброс запрещён: игрок теряет прогресс и не знает почему.
    pub fn check_mods(&self, content: &Content) -> Result<(), SaveError> {
        for m in &self.mods {
            match content.mods.iter().find(|c| c.id == m.id) {
                None => {
                    return Err(e(
                        "mods",
                        format!("нет мода {}, с которым записан сейв", m.id),
                    ));
                }
                Some(c) if c.version != m.version => {
                    return Err(e(
                        "mods",
                        format!(
                            "мод {} сменил версию: в сейве {:?}, сейчас {:?}",
                            m.id, m.version, c.version
                        ),
                    ));
                }
                Some(_) => {}
            }
        }
        Ok(())
    }

    /// Записать атомарно: временный файл рядом, `sync_all`, затем `rename`.
    ///
    /// Старый файл до `rename` не трогается вообще — если процесс умрёт
    /// посередине, на диске останется целый прошлый сейв.
    pub fn write_atomic(&self, path: &Path) -> Result<(), SaveError> {
        let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| e("path", format!("у {} нет имени файла", path.display())))?;
        let tmp: PathBuf = dir.join(format!(".{name}.tmp"));
        let text = self.to_json();

        let write_tmp = || -> std::io::Result<()> {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
            Ok(())
        };
        if let Err(err) = write_tmp() {
            // Не оставляем мусорный временный файл, старый сейв не трогаем.
            let _ = fs::remove_file(&tmp);
            return Err(e("path", format!("не записать {}: {err}", tmp.display())));
        }
        if let Err(err) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(e("path", format!("не переименовать в {}: {err}", path.display())));
        }
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self, SaveError> {
        let text = fs::read_to_string(path)
            .map_err(|err| e("path", format!("не прочитать {}: {err}", path.display())))?;
        Self::parse(&text, &path.display().to_string())
    }
}
