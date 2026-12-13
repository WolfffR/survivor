#!/usr/bin/env python3
"""Вырезает `extern "C"` функции из `src/ffi.rs` в отдельный модуль.

Границы считаются балансом скобок и атрибутами `#[no_mangle]`, поэтому
перенос не зависит от номеров строк.

    python3 tools/split_ffi.py --out src/ffi/render_api.rs \
        --doc "Рендер: кадр в разные форматы пикселей." \
        --fns survivor_draw survivor_render_rgb survivor_draw_argb \
              survivor_frame_ptr survivor_render_frame survivor_draw_rgb565 \
              survivor_rgb565_len
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

FFI = Path("src/ffi.rs")


def block_for(lines: list[str], name: str) -> tuple[int, int] | None:
    pattern = re.compile(rf"^pub extern \"C\" fn {re.escape(name)}\b")
    for i, line in enumerate(lines):
        if not pattern.match(line):
            continue
        start = i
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
    ap.add_argument("--fns", nargs="+", required=True)
    args = ap.parse_args()

    lines = FFI.read_text().split("\n")
    chunks: list[str] = []
    drop: set[int] = set()
    for name in args.fns:
        found = block_for(lines, name)
        if found is None:
            print(f"функция не найдена: {name}", file=sys.stderr)
            return 1
        a, b = found
        chunks.append("\n".join(lines[a:b]))
        drop.update(range(a, b))

    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    header = (
        "//! " + args.doc + "\n"
        "//!\n"
        "//! Вынесено из `ffi.rs`. Точки входа остаются точками входа:\n"
        "//! `#[no_mangle] pub extern \"C\"`, просто лежат в своём файле.\n"
        "\n"
        "use super::*;\n"
        "\n"
    )
    out.write_text(header + "\n\n".join(chunks) + "\n")

    kept = [l for i, l in enumerate(lines) if i not in drop]
    text = "\n".join(kept)
    module_name = out.name.removesuffix(".rs")
    anchor = 'pub extern "C" fn survivor_version()'
    idx = text.find(anchor)
    if idx > 0:
        line_start = text.rfind("\n#", 0, idx)
        line_start = line_start if line_start > 0 else idx
        text = text[:line_start] + f"\nmod {module_name};\n" + text[line_start:]
    FFI.write_text(text)

    print(f"{args.out}: {len(chunks)} функций")
    print(f"ffi.rs: {len(lines)} → {text.count(chr(10)) + 1} строк")
    return 0


if __name__ == "__main__":
    sys.exit(main())
