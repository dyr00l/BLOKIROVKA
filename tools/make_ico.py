"""Иконка приложения `assets/blokirovka.ico` (для exe, панели задач и поиска).

Рисует тот же знак, что и окно: акцентный скруглённый квадрат с разомкнутым
замком. Замок расколот — блокировки сняты.
Запуск:
    python tools/make_ico.py
"""

from __future__ import annotations

import pathlib
import sys

from PIL import Image, ImageDraw

sys.stdout.reconfigure(encoding="utf-8", errors="replace")

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = ROOT / "assets/blokirovka.ico"

# Стандартный акцент приложения (тёмная сторона).
ACCENT = (0x4C, 0x9A, 0xE0)
WHITE = (255, 255, 255, 255)
SIZES = [16, 24, 32, 48, 64, 128, 256]


def render(size: int) -> Image.Image:
    scale = 4  # рисуем крупнее и уменьшаем — так края гладкие
    n = size * scale
    img = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)

    # Подложка.
    radius = round(n * 0.24)
    draw.rounded_rectangle((0, 0, n - 1, n - 1), radius=radius, fill=ACCENT + (255,))

    def px(v: float) -> float:
        return v * n

    # Корпус замка.
    body = (px(0.255), px(0.525), px(0.745), px(0.845))
    draw.rounded_rectangle(body, radius=round(n * 0.075), fill=WHITE)

    # Скважина.
    key_r = n * 0.052
    kx, ky = px(0.5), px(0.635)
    draw.ellipse((kx - key_r, ky - key_r, kx + key_r, ky + key_r), fill=ACCENT + (255,))
    draw.rounded_rectangle(
        (px(0.482), ky, px(0.518), px(0.745)),
        radius=round(n * 0.012),
        fill=ACCENT + (255,),
    )

    # Трещина: замок расколот сверху вниз.
    draw.line(
        [(px(0.552), px(0.525)), (px(0.617), px(0.845))],
        fill=ACCENT + (255,),
        width=max(1, round(n * 0.022)),
    )

    # Дужка: верхняя дуга с разрывом справа сверху + левая ножка.
    stroke = max(1, round(n * 0.078))
    outer = 0.212
    draw.arc(
        (px(0.5 - outer), px(0.5 - outer), px(0.5 + outer), px(0.5 + outer)),
        start=180,
        end=300,
        fill=WHITE,
        width=stroke,
    )
    draw.line(
        [(px(0.5 - outer + 0.039), px(0.5)), (px(0.5 - outer + 0.039), px(0.558))],
        fill=WHITE,
        width=stroke,
    )

    return img.resize((size, size), Image.LANCZOS)


def main() -> None:
    images = [render(size) for size in SIZES]
    images[-1].save(TARGET, sizes=[(s, s) for s in SIZES])
    print(f"{TARGET.name}: {TARGET.stat().st_size // 1024} КБ")


if __name__ == "__main__":
    main()
