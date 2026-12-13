#!/usr/bin/env python3
"""Вырезает методы из `impl Battle` по именам и кладёт в отдельный модуль.

Зачем инструмент: у `Battle` 93 метода в одном `impl`-блоке на 2000 строк.
Резать по номерам строк — гарантированная ошибка (уже обжёгся на геометрии).
Здесь границы методов считаются балансом скобок, поэтому вынос не зависит
от того, как сдвинулись строки.

Использование:
    python3 tools/split_impl.py --out src/sim/projectiles.rs \
        --doc "Снаряды и стрельба." \
        --methods spawn_projectile spawn_projectile_fan fly_projectiles

Скрипт:
  1. находит `impl Battle {` в src/sim.rs;
  2. для каждого имени берёт метод с doc-комментарием и телом по балансу скобок;
  3. удаляет их из sim.rs;
  4. пишет новый файл с шапкой и `impl Battle { ... }`;
  5. добавляет `mod <имя>;` в sim.rs.

После запуска — обязательный `cargo check` и `cargo test`.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

SIM = Path("src/sim.rs")


def block_for(lines: list[str], name: str) -> tuple[int, int] | None:
    """Границы метода: от doc-комментариев до закрывающей скобки."""
    pattern = re.compile(rf"^    (pub(\(crate\))? )?fn {re.escape(name)}\b")
    for i, line in enumerate(lines):
        if not pattern.match(line):
            continue
        start = i
        # поднимаемся по doc-комментариям и атрибутам
        while start > 0 and (
            lines[start - 1].strip().startswith("///")
            or lines[start - 1].strip().startswith("#[")
        ):
            start -= 1
        depth = 0
        opened = False
        j = i
        while j < len(lines):
            for ch in lines[j]:
                if ch == "{":
                    depth += 1
                    opened = True
                elif ch == "}":
                    depth -= 1
            if opened and depth == 0:
                return start, j + 1
            j += 1
    return None


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--doc", required=True)
    ap.add_argument("--methods", nargs="+", required=True)
    ap.add_argument("--no-mod", action="store_true", help="не добавлять mod в sim.rs")
    args = ap.parse_args()

    lines = SIM.read_text().split("\n")
    impl_at = next((i for i, l in enumerate(lines) if l.startswith("impl Battle {")), None)
    if impl_at is None:
        print("не найден impl Battle", file=sys.stderr)
        return 1

    chunks: list[str] = []
    drop: set[int] = set()
    for name in args.methods:
        found = block_for(lines, name)
        if found is None:
            print(f"метод не найден: {name}", file=sys.stderr)
            return 1
        a, b = found
        chunk = "\n".join(lines[a:b])
        # Метод в дочернем модуле должен быть виден родителю: `fn` → `pub(super) fn`.
        # Уже публичные (`pub fn`) не трогаем.
        chunk = re.sub(r"^    fn ", "    pub(super) fn ", chunk, flags=re.M)
        chunks.append(chunk)
        drop.update(range(a, b))

    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    module_name = out_path.stem
    header = (
        "//! " + args.doc + "\n"
        "//!\n"
        "//! Вынесено из `sim.rs`. Методы остаются частью `impl Battle`:\n"
        "//! несколько `impl`-блоков для одного типа в одном крейте законны,\n"
        "//! а дочерний модуль видит приватные поля родителя — поэтому перенос\n"
        "//! не потребовал ни одного изменения в вызовах.\n"
        "\n"
        "use hecs::{Entity, World};\n"
        "\n"
        "use super::*;\n"
        "\n"
        "impl Battle {\n"
    )
    out_path.write_text(header + "\n\n".join(chunks) + "\n}\n")

    kept = [l for i, l in enumerate(lines) if i not in drop]
    text = "\n".join(kept)
    if not args.no_mod:
        anchor = "mod effects;"
        text = text.replace(anchor, f"{anchor}\nmod {module_name};", 1)
    SIM.write_text(text)

    print(f"{args.out}: {len(chunks)} методов, " f"{sum(c.count(chr(10)) for c in chunks)} строк")
    print(f"sim.rs: {len(lines)} → {text.count(chr(10)) + 1} строк")
    return 0


if __name__ == "__main__":
    sys.exit(main())
