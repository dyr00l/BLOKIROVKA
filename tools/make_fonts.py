"""Сборка встроенных начертаний Inter (OFL) для интерфейса.

Почему Inter: это свободный шрифт в духе Google Sans — нейтральные формы,
кириллица, хорошая читаемость в мелких подписях. Полный файл ~900 КБ, поэтому
из него вырезаются только нужные диапазоны и три начертания: 400, 500, 600.

Запуск:
    python tools/make_fonts.py <путь-к-InterVariable.ttf>
"""

from __future__ import annotations

import pathlib
import sys

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

sys.stdout.reconfigure(encoding="utf-8", errors="replace")

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "assets/fonts"

# Латиница, кириллица, типографика и знак рубля. Иконки — отдельным шрифтом.
UNICODES = (
    "U+0020-007E,U+00A0-00FF,U+0100-017F,U+0400-045F,U+0490-0491,"
    "U+2010-2015,U+2018-201F,U+2022,U+2026,U+2030,U+20AC,U+20BD,U+2116,"
    "U+2190-2193,U+2212,U+00AB,U+00BB,U+2122"
)

WEIGHTS = [
    ("Inter-Regular", 400),
    ("Inter-Medium", 500),
    ("Inter-SemiBold", 600),
]


def main() -> None:
    if len(sys.argv) < 2:
        raise SystemExit(__doc__)
    src = pathlib.Path(sys.argv[1])
    OUT.mkdir(parents=True, exist_ok=True)

    for name, weight in WEIGHTS:
        font = TTFont(src)
        axes = {
            axis.axisTag: axis.defaultValue
            for axis in font["fvar"].axes
        } if "fvar" in font else {}
        if axes:
            axes["wght"] = weight
            font = instantiateVariableFont(font, axes, inplace=False, updateFontNames=False)

        options = subset.Options()
        options.name_IDs = ["*"]
        options.name_legacy = True
        options.name_languages = ["*"]
        options.notdef_outline = True
        options.recalc_bounds = True
        options.drop_tables += ["DSIG"]
        subsetter = subset.Subsetter(options)
        subsetter.populate(unicodes=subset.parse_unicodes(UNICODES))
        subsetter.subset(font)

        target = OUT / f"{name}.ttf"
        font.save(target)
        print(f"{target.name}: {target.stat().st_size // 1024} КБ")


if __name__ == "__main__":
    main()
