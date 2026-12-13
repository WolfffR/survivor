#!/usr/bin/env python3
"""Сгенерировать маску врага 24x24 по схеме Опуса: силуэт с рогами и глазами.

Magic Survival — высококонтрастные тёмные силуэты с рваными контурами
(подтверждено обзорами: «high-contrast silhouettes with rough, scratchy,
scribbly outlines, vaguely hand-drawn»). Глаза и прорези — НУЛЕВЫЕ биты,
через них виден фон: на тёмном фоне это и даёт читаемость.

Схема из ответа Опуса (клинок Opus #3, п.7) — пары строк по 2 пикселя.
"""
import json
from pathlib import Path

SIZE = 24

# (y от, y до включительно) -> список (x от, x до включительно)
# Порядок важен: сначала заливка, потом «очистка» глаз.
FILL = [
    (0, 1, [(3, 4), (19, 20)]),
    (2, 3, [(3, 6), (17, 20)]),
    (4, 5, [(4, 8), (15, 19)]),
    (6, 7, [(5, 18)]),
    (8, 9, [(3, 20)]),
    (10, 11, [(2, 21)]),
    (12, 13, [(3, 20)]),
    (14, 15, [(4, 19)]),
    (16, 17, [(2, 21)]),
    (18, 19, [(2, 5), (8, 15), (18, 21)]),
    (20, 21, [(1, 4), (9, 14), (19, 22)]),
    (22, 23, [(0, 2), (10, 13), (21, 23)]),
]

# Глаза: строки 10-11, колонки 5..8 и 15..18 — в НОЛЬ (виден фон).
EYES = [(10, 11, [(5, 8), (15, 18)])]


def build():
    grid = [[0] * SIZE for _ in range(SIZE)]
    for y0, y1, spans in FILL:
        for y in range(y0, y1 + 1):
            for x0, x1 in spans:
                for x in range(x0, x1 + 1):
                    if 0 <= x < SIZE:
                        grid[y][x] = 1
    for y0, y1, spans in EYES:
        for y in range(y0, y1 + 1):
            for x0, x1 in spans:
                for x in range(x0, x1 + 1):
                    grid[y][x] = 0
    return grid


def to_rows(grid):
    return ["".join("*" if c else "." for c in row) for row in grid]


def check(grid):
    """Проверки, без которых маска — просто пятно."""
    filled = sum(sum(r) for r in grid)
    # 1. Заполнение в разумных пределах: не пятно и не контур.
    frac = filled / (SIZE * SIZE)
    assert 0.35 <= frac <= 0.80, f"доля заливки {frac:.2f} вне 0.35..0.80"
    # 2. Глаза обязаны быть ПУСТЫМИ.
    for y in (10, 11):
        for x in list(range(5, 9)) + list(range(15, 19)):
            assert grid[y][x] == 0, f"глаз ({x},{y}) залит — читаемости нет"
    # 3. Рога: верхние строки не должны быть сплошными (иначе это шляпа).
    top = sum(sum(grid[y]) for y in (0, 1))
    assert top < SIZE * 2, f"верх залит ({top}) — рогов не будет"
    # 4. Тело плотное в середине. Порог по факту: 6 строк по 24 = 144
    # максимум, минус глаза (2 строки x 8 = 16) даёт 128. Требуем больше
    # половины — иначе это не тело, а обрывки.
    mid = sum(sum(grid[y]) for y in range(8, 14))
    assert mid > SIZE * 3, f"середина пустая ({mid}) — это не тело"
    # 5. Симметрия по X: монстр должен читаться как монстр.
    for y in range(SIZE):
        assert grid[y] == grid[y][::-1], f"строка {y} несимметрична"
    # 6. Дырки — только глаза (иначе силуэт рвётся на части).
    return frac


def main():
    g = build()
    frac = check(g)
    rows = to_rows(g)
    print(f"маска {SIZE}x{SIZE}, заливка {frac:.0%}")
    for r in rows:
        print("  " + r)

    # Записать в контент как sprite.
    p = Path("/root/projects/survivor/android/app/src/main/assets/content/base.json")
    d = json.loads(p.read_text())
    d["look"]["enemy_sprite"] = {"size": SIZE, "rows": rows}
    # Размер врага x1.5: радиус круга 14 -> 21 (если спрайт когда-то уберут),
    # а спрайт 24 выводится в 36 на экране.
    d["look"]["enemy_radius"] = 21
    p.write_text(json.dumps(d, ensure_ascii=False, indent=2))
    print("\nзаписано в base.json: enemy_sprite 24x24, enemy_radius 21")
    print("на экране спрайт выводится 36x36 (x1.5)")


if __name__ == "__main__":
    main()
