// Согласованность объявлений эффектов.
//
// При добавлении нового вида эффекта легко поправить разбор, но забыть
// обработчик (или наоборот) — и мод с новым эффектом молча ничего не сделает.
// Эти тесты закрывают расхождение.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use survivor::content::{effect_rule, EFFECT_KINDS, EFFECT_RULES};

fn dir() -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("surv-eff-{n}"));
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn every_rule_is_listed_in_effect_kinds() {
    for r in EFFECT_RULES {
        assert!(
            EFFECT_KINDS.contains(&r.kind),
            "вид {} есть в правилах, но не в EFFECT_KINDS",
            r.kind
        );
    }
    for k in EFFECT_KINDS {
        assert!(
            effect_rule(k).is_some(),
            "вид {k} есть в EFFECT_KINDS, но без правила"
        );
    }
    assert_eq!(
        EFFECT_RULES.len(),
        EFFECT_KINDS.len(),
        "списки видов разошлись по длине"
    );
}

#[test]
fn effect_rules_match_the_apply_registry() {
    // Реестр обработчиков живёт в sim; снаружи он виден через применение
    // каждого объявленного вида: эффект обязан приниматься загрузчиком
    // и не быть отвергнутым как неизвестный.
    for r in EFFECT_RULES {
        let d = dir();
        // Площадным магиям нужен ещё и radius, а grant_spell — ключ магии.
        // Без этого загрузчик их законно отвергает, и тест падал бы не из-за
        // отсутствия обработчика, а из-за неполного образца.
        let effects = match (r.needs_amount, r.needs_factor) {
            (true, _) if matches!(r.kind, "radial_freeze" | "drop_mine" | "chain_hit" | "blast" | "halo" | "cone" | "beam" | "cross") => {
                format!(r#"{{"kind":"{}","amount":1,"radius":50,"ticks":3}}"#, r.kind)
            }
            (true, _) => format!(r#"{{"kind":"{}","amount":1}}"#, r.kind),
            (false, true) => format!(r#"{{"kind":"{}","factor":0.5,"ticks":3}}"#, r.kind),
            (false, false) if r.kind == "grant_spell" => {
                // Ключ обязан существовать в контенте: загрузчик сверяет ссылку.
                format!(r#"{{"kind":"grant_spell","spell":"core:s2"}}"#)
            }
            (false, false) => format!(r#"{{"kind":"{}"}}"#, r.kind),
        };
        fs::write(
            d.join("c.json"),
            format!(
                r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                    "enemies":[{{"id":"slime","hp":10,"speed":0}}],
                    "spells":[{{"id":"s","trigger":{{"kind":"interval","every":1}},
                               "effects":[{effects}]}},
                              {{"id":"s2","dormant":true,
                               "trigger":{{"kind":"interval","every":1}},
                               "effects":[{{"kind":"damage","amount":1}}]}}],
                    "waves":[{{"id":"w","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
            ),
        )
        .unwrap();
        survivor::load_dir(&d)
            .unwrap_or_else(|e| panic!("вид {} не принят загрузчиком: {e:?}", r.kind));
    }
}

#[test]
fn unknown_effect_kind_is_rejected_with_its_name() {
    let d = dir();
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "enemies":[{"id":"slime","hp":10,"speed":0}],
            "spells":[{"id":"s","trigger":{"kind":"interval","every":1},
                       "effects":[{"kind":"телепорт","amount":1}]}],
            "waves":[{"id":"w","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    )
    .unwrap();
    let e = survivor::load_dir(&d).expect_err("неизвестный вид обязан отвергаться");
    let text = format!("{e:?}");
    assert!(
        text.contains("телепорт"),
        "ошибка обязана называть вид: {text}"
    );
}

#[test]
fn missing_amount_is_rejected_only_where_required() {
    // damage без amount — ошибка, slow без amount — норма.
    for r in EFFECT_RULES {
        let d = dir();
        let ef = if r.needs_factor {
            format!(r#"{{"kind":"{}","factor":0.5,"ticks":2}}"#, r.kind)
        } else {
            format!(r#"{{"kind":"{}"}}"#, r.kind)
        };
        fs::write(
            d.join("c.json"),
            format!(
                r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                    "enemies":[{{"id":"slime","hp":10,"speed":0}}],
                    "spells":[{{"id":"s","trigger":{{"kind":"interval","every":1}},
                               "effects":[{ef}]}}],
                    "waves":[{{"id":"w","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
            ),
        )
        .unwrap();
        let got = survivor::load_dir(&d);
        // grant_spell требует НЕ amount, а ключ магии — это его собственный
        // контракт, и пустой образец без spell обязан отвергаться. Тест про
        // amount, поэтому этот вид из проверки исключён явно, а не молча.
        if r.kind == "grant_spell" {
            assert!(got.is_err(), "grant_spell обязан требовать поле spell");
            continue;
        }
        if r.needs_amount {
            assert!(got.is_err(), "вид {} обязан требовать amount", r.kind);
        } else {
            assert!(got.is_ok(), "вид {} не должен требовать amount", r.kind);
        }
    }
}

#[test]
fn slow_requires_factor_and_ticks() {
    let d = dir();
    fs::write(
        d.join("c.json"),
        r#"{"mod":"core","hero":{"hp":100,"speed":0},
            "enemies":[{"id":"slime","hp":10,"speed":0}],
            "spells":[{"id":"s","trigger":{"kind":"interval","every":1},
                       "effects":[{"kind":"slow","factor":0.5}]}],
            "waves":[{"id":"w","spawns":[{"enemy":"core:slime","count":1}]}]}"#,
    )
    .unwrap();
    let e = survivor::load_dir(&d).expect_err("slow без ticks обязан падать");
    assert!(format!("{e:?}").contains("ticks"), "{e:?}");
}

#[test]
fn trigger_table_is_the_only_list_of_trigger_names() {
    use survivor::content::{trigger_kinds, trigger_rule, TRIGGER_RULES};
    let listed = trigger_kinds();
    assert_eq!(
        listed.len(),
        TRIGGER_RULES.len(),
        "имена триггеров обязаны выводиться из таблицы"
    );
    for r in TRIGGER_RULES {
        assert_eq!(
            trigger_rule(r.kind).map(|x| x.kind),
            Some(r.kind),
            "правило {} находится по имени",
            r.kind
        );
    }
    assert_eq!(trigger_rule("нет-такого"), None, "неизвестный триггер без правила");
}

#[test]
fn every_listed_trigger_is_accepted_by_the_loader() {
    use survivor::content::TRIGGER_RULES;
    for r in TRIGGER_RULES {
        let d = dir();
        let trg = if r.needs_every {
            format!(r#"{{"kind":"{}","every":2}}"#, r.kind)
        } else {
            format!(r#"{{"kind":"{}"}}"#, r.kind)
        };
        fs::write(
            d.join("c.json"),
            format!(
                r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                    "enemies":[{{"id":"slime","hp":10,"speed":0}}],
                    "spells":[{{"id":"s","trigger":{trg},
                               "effects":[{{"kind":"damage","amount":1}}]}}],
                    "waves":[{{"id":"w","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#
            ),
        )
        .unwrap();
        survivor::load_dir(&d)
            .unwrap_or_else(|e| panic!("триггер {} не принят: {e:?}", r.kind));
    }
}

#[test]
fn interval_trigger_without_every_is_rejected() {
    use survivor::content::TRIGGER_RULES;
    let r = TRIGGER_RULES.iter().find(|r| r.needs_every).unwrap();
    let d = dir();
    fs::write(
        d.join("c.json"),
        format!(
            r#"{{"mod":"core","hero":{{"hp":100,"speed":0}},
                "enemies":[{{"id":"slime","hp":10,"speed":0}}],
                "spells":[{{"id":"s","trigger":{{"kind":"{}"}},
                           "effects":[{{"kind":"damage","amount":1}}]}}],
                "waves":[{{"id":"w","spawns":[{{"enemy":"core:slime","count":1}}]}}]}}"#,
            r.kind
        ),
    )
    .unwrap();
    let e = survivor::load_dir(&d).expect_err("interval без every обязан падать");
    assert!(format!("{e:?}").contains("every"), "{e:?}");
}
