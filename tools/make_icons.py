"""Сборка подмножества иконочного шрифта `assets/fonts/icons.ttf`.

Берёт статический экземпляр Material Symbols Rounded (Apache 2.0), оставляет
только глифы, перечисленные в `src/ui/icons.rs`, и добавляет пустой глиф для
'◻' — его epaint ищет как символ-замену и без него пишет предупреждение в журнал.

Запуск:
    python tools/make_icons.py <путь-к-MaterialSymbolsRounded-статическому.ttf>
"""

from __future__ import annotations

import pathlib
import re
import shutil
import sys

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.ttLib.tables._g_l_y_f import Glyph

sys.stdout.reconfigure(encoding="utf-8", errors="replace")

ROOT = pathlib.Path(__file__).resolve().parent.parent
ICONS_RS = ROOT / "src/ui/icons.rs"
TARGET = ROOT / "assets/fonts/icons.ttf"

# epaint ищет '◻' как символ-замену (epaint/src/text/font.rs).
REPLACEMENT = 0x25FB


def icon_codes() -> list[int]:
    text = ICONS_RS.read_text(encoding="utf-8")
    return sorted({int(m, 16) for m in re.findall(r"\\u\{([0-9a-fA-F]+)\}", text)})


def subset_font(source: pathlib.Path, codes: list[int]) -> None:
    subset.main(
        [
            str(source),
            "--unicodes=" + ",".join(f"U+{c:04X}" for c in codes),
            f"--output-file={TARGET}",
            "--layout-features=*",
            "--name-IDs=*",
            "--name-legacy",
            "--name-languages=*",
            "--glyph-names",
            "--symbol-cmap",
            "--legacy-cmap",
            "--notdef-glyph",
            "--notdef-outline",
            "--recommended-glyphs",
        ]
    )


def add_replacement() -> None:
    font = TTFont(TARGET)
    order = font.getGlyphOrder()
    name = "uni25FB"
    if name not in order:
        font["glyf"].glyphs[name] = Glyph()
        font["hmtx"].metrics[name] = (0, 0)
        order = order + [name]
        font.setGlyphOrder(order)
        font["glyf"].glyphOrder = order
        font["maxp"].numGlyphs = len(order)
    for table in font["cmap"].tables:
        if table.isUnicode():
            table.cmap[REPLACEMENT] = name
    font.save(TARGET)


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    source = pathlib.Path(sys.argv[1])
    if not source.exists():
        print(f"нет файла: {source}")
        return 1

    codes = icon_codes()
    backup = TARGET.with_suffix(".ttf.bak")
    if TARGET.exists():
        shutil.copy2(TARGET, backup)
    subset_font(source, codes)
    add_replacement()

    font = TTFont(TARGET)
    cmap = font.getBestCmap()
    missing = [f"U+{c:04X}" for c in codes if c not in cmap]
    if missing:
        print("потеряны глифы:", ", ".join(missing))
        if backup.exists():
            shutil.copy2(backup, TARGET)
        return 1
    if backup.exists():
        backup.unlink()
    print(
        f"icons.ttf: {TARGET.stat().st_size} байт, "
        f"глифов {len(font.getGlyphOrder())}, кодов {len(codes)}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
