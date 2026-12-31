#!/usr/bin/env python3
"""Makes the files in assets/fonts from the fonts' own releases.

Only needed to add an icon or change a weight:

    pip install fonttools
    scripts/fonts.py DIR

DIR holds nunito.ttf, fredoka.ttf and material.ttf, the variable fonts from
github.com/google/fonts and github.com/google/material-design-icons, and
material.codepoints. IBM Plex Mono is used exactly as released.
"""

import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

ICONS = """
mic history deployed_code computer desktop_windows monitor tune
power_settings_new chevron_right expand_more keyboard_arrow_down content_copy
more_horiz play_arrow stop delete search close check schedule laptop_mac
laptop keyboard touch_app download translate cancel add undo refresh group
groups devices bolt bedtime hourglass_top nightlight notes chat dns
smartphone qr_code_scanner chat_bubble arrow_back
mic_off touch_long arrow_forward back_hand pan_tool_alt replay star memory pause hub lan cast
dictionary
""".split()

source = Path(sys.argv[1])
target = Path(__file__).parent.parent / "assets/fonts"

for name, axes in [
    ("Nunito", [{"wght": w} for w in (500, 600, 700, 800)]),
    ("Fredoka", [{"wght": w, "wdth": 100} for w in (500, 600)]),
]:
    for axis in axes:
        font = TTFont(source / f"{name.lower()}.ttf")
        font = instantiateVariableFont(font, axis, updateFontNames=True)
        font["OS/2"].usWeightClass = axis["wght"]
        font.save(target / f"{name}-{axis['wght']}.ttf")

points = dict(l.split() for l in (source / "material.codepoints").read_text().splitlines())
options = subset.Options()
options.layout_features = []
options.name_IDs = ["*"]
options.notdef_outline = True
font = subset.load_font(source / "material.ttf", options)
subsetter = subset.Subsetter(options)
# GPUI skips fonts that have no letter m.
subsetter.populate(unicodes=[ord("m"), *(int(points[i], 16) for i in ICONS)])
subsetter.subset(font)
font = instantiateVariableFont(font, {"FILL": 1, "wght": 500, "GRAD": 0, "opsz": 24})
for record in list(font["name"].names):
    if record.nameID in (1, 16):
        font["name"].setName(
            "Yappr Icons", record.nameID, record.platformID, record.platEncID, record.langID
        )
font.save(target / "MaterialSymbolsRounded-subset.ttf")
