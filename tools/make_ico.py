"""Иконка приложения `assets/blokirovka.ico` (для exe, панели задач и поиска).

Рисует тот же знак, что и окно: акцентный скруглённый квадрат с буквой «B».
Запуск:
    python tools/make_ico.py
"""

from __future__ import annotations

import pathlib
import sys

from PIL import Image, ImageDraw, ImageFont

sys.stdout.reconfigure(encoding="utf-8", errors="replace")

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = ROOT / "assets/blokirovka.ico"

# Стандартный акцент приложения (тема «Стандартная», тёмная сторона).
ACCENT = (0x4C, 0x9A, 0xE0)
SIZES = [16, 24, 32, 48, 64, 128, 256]


def render(size: int) -> Image.Image:
    scale = 4  # рисуем крупнее и уменьшаем — так края гладкие
    n = size * scale
    img = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    radius = round(n * 0.26)
    draw.rounded_rectangle((0, 0, n - 1, n - 1), radius=radius, fill=ACCENT + (255,))
    try:
        font = ImageFont.truetype(
            r"C:\Windows\Fonts\seguisb.ttf", round(n * 0.72)
        )
    except OSError:
        font = ImageFont.truetype(r"C:\Windows\Fonts\segoeui.ttf", round(n * 0.72))
    box = draw.textbbox((0, 0), "B", font=font)
    x = (n - (box[2] - box[0])) / 2 - box[0]
    y = (n - (box[3] - box[1])) / 2 - box[1]
    draw.text((x, y), "B", font=font, fill=(255, 255, 255, 255))
    return img.resize((size, size), Image.LANCZOS)


def main() -> None:
    images = [render(size) for size in SIZES]
    images[-1].save(TARGET, sizes=[(s, s) for s in SIZES])
    print(f"{TARGET.name}: {TARGET.stat().st_size // 1024} КБ")


if __name__ == "__main__":
    main()
