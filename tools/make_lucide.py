"""Сборка подмножества иконочного шрифта Lucide (`assets/fonts/Lucide.ttf`).

Полный Lucide — около 1 МБ и 2400 глифов. В приложение попадают только иконки,
которые перечислены в `Icon::glyph()` (`src/ui/icons.rs`), поэтому файл весит
~30 КБ. Список кодовых точек не дублируется: скрипт читает его из исходника.

Запуск:
    python tools/make_lucide.py <путь-к-lucide.ttf> [выходной-файл]

Скачать исходник: https://unpkg.com/lucide-static@latest/font/lucide.ttf
Лицензия Lucide (ISC) лежит рядом — `assets/fonts/LICENSE-Lucide.txt`.
"""

from __future__ import annotations

import pathlib
import re
import sys

from fontTools import subset
from fontTools.ttLib import TTFont

sys.stdout.reconfigure(encoding="utf-8", errors="replace")

ROOT = pathlib.Path(__file__).resolve().parent.parent
ICONS_RS = ROOT / "src" / "ui" / "icons.rs"
DEFAULT_OUT = ROOT / "assets" / "fonts" / "Lucide.ttf"


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__)
        return 2
    src = pathlib.Path(sys.argv[1])
    out = pathlib.Path(sys.argv[2]) if len(sys.argv) > 2 else DEFAULT_OUT
    if not src.exists():
        print(f"нет файла: {src}")
        return 1

    source = ICONS_RS.read_text(encoding="utf-8")
    codes = sorted({int(code, 16) for code in re.findall(r"cp\(0x([0-9A-Fa-f]+)\)", source)})
    if not codes:
        print("в icons.rs не найдено ни одного cp(0x…): проверьте Icon::glyph()")
        return 1

    font = TTFont(src)
    # У Lucide есть GSUB/GPOS, на которых fontTools.subset падает.
    for tag in ("GSUB", "GPOS", "GDEF", "SVG ", "COLR", "CPAL"):
        if tag in font:
            del font[tag]

    options = subset.Options()
    options.no_hinting = True
    options.name_IDs = ["*"]
    options.drop_tables += ["GSUB", "GPOS", "GDEF", "SVG ", "COLR", "CPAL"]
    subsetter = subset.Subsetter(options=options)
    subsetter.populate(unicodes=codes)
    subsetter.subset(font)
    font.save(out)

    print(f"{out}: {len(codes)} глифов, {out.stat().st_size} байт")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
