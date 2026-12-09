"""Иконка приложения `assets/blokirovka.ico` (для exe, панели задач и поиска).

Рисует тот же знак, что и окно: акцентный скруглённый квадрат с разомкнутым
замком. Знак минимальный — корпус, дужка с разрывом и точка скважины, —
поэтому читается и в 16 px.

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

# Глубокий лавандово-синий (акцент светлой темы): белый знак на нём даёт
# контраст ~5.5:1 и читается на светлой и на тёмной панели задач.
ACCENT = (0x4B, 0x5B, 0xD6)
WHITE = (255, 255, 255, 255)
SIZES = [16, 24, 32, 48, 64, 128, 256]


def render(size: int) -> Image.Image:
    scale = 4  # рисуем крупнее и уменьшаем — так края гладкие
    n = size * scale
    img = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)

    # Подложка.
    draw.rounded_rectangle(
        (0, 0, n - 1, n - 1), radius=round(n * 0.24), fill=ACCENT + (255,)
    )

    def px(v: float) -> float:
        return v * n

    # Дужка: дуга 180…320° (PIL считает по часовой от 3 часов) — разрыв
    # справа сверху, замок открыт.
    cx, cy = px(0.5), px(0.52)
    r = px(0.17)
    draw.arc(
        (cx - r, cy - r, cx + r, cy + r),
        start=180,
        end=320,
        fill=WHITE,
        width=max(1, round(n * 0.085)),
    )

    # Корпус.
    draw.rounded_rectangle(
        (px(0.24), px(0.52), px(0.76), px(0.82)),
        radius=round(n * 0.09),
        fill=WHITE,
    )

    # Скважина.
    kr = n * 0.035
    kx, ky = px(0.5), px(0.655)
    draw.ellipse((kx - kr, ky - kr, kx + kr, ky + kr), fill=ACCENT + (255,))

    return img.resize((size, size), Image.LANCZOS)


def main() -> None:
    images = [render(size) for size in SIZES]
    images[-1].save(TARGET, sizes=[(s, s) for s in SIZES])
    print(f"{TARGET.name}: {TARGET.stat().st_size // 1024} КБ")


if __name__ == "__main__":
    main()
