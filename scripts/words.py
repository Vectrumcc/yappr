#!/usr/bin/env python3
"""Writes the phone keyboard's word lists and its emoji.

    scripts/words.py

The words are those of Android's own keyboard (LatinIME, Apache 2.0), with how
common each is, from 0 to 255 on a logarithmic scale. The emoji and their order
are from Unicode. Each line of a list has a word, a tab and how common it is. An
exclamation mark at the end means that it's never suggested.
"""

import base64
import gzip
import re
import unicodedata
import urllib.request
from pathlib import Path

root = Path(__file__).resolve().parent.parent / "crates/yappr-phone/words"
LATIN = (
    "https://android.googlesource.com/platform/packages/inputmethods/LatinIME"
    "/+/refs/heads/main/dictionaries/{}_wordlist.combined.gz?format=TEXT"
)
EMOJI = "https://unicode.org/Public/17.0.0/emoji/emoji-test.txt"
ALLOWED = re.compile(r"[^\W\d_]+(?:['’-][^\W\d_]+)*['’]?")

# Android's lists know only one spelling of the same letters, so German nouns
# such as Essen and the polite Sie are missing. These are put in by hand, as are
# everyday words that are newer than the lists.
MORE = {
    "de": """morgen 130 Sie 185 Ihnen 130 Ihr 130 Ihre 125 Ihren 120 Abend 135 Morgen 125 Mittag 110
        Mama 110 Papa 115 Oma 105 Essen 110 Trinken 85 Hallo 135 Danke 135 Bitte 120
        Tschüss 105 ok 110 Laptop 100 App 115 Uni 110 Auto 130 Bus 115 Pizza 100
        Preis 130 Regen 115 schreibst 95 Liebe 120 Lieben 95 Grüße 120 Schritt 125
        Leben 140 Arbeiten 105 Treffen 115 Gute 105 Guten 110 WLAN 95 Selfie 85""",
    "en": "ok 120 lol 100 wifi 95 selfie 95 emoji 95",
}
# Marked as offensive there, though hardly anyone could do without them.
HARMLESS = "kommen gekommen extrem weißer dreier böse eindringen reif ausgezogen schmutzig".split()


def get(address):
    with urllib.request.urlopen(address) as answer:
        return answer.read()


def words(name):
    text = gzip.decompress(base64.b64decode(get(LATIN.format(name)))).decode()
    best = {}
    for line in text.splitlines():
        if not line.startswith(" word="):
            continue
        fields = dict(f.split("=", 1) for f in line.strip().split(",") if "=" in f)
        word = unicodedata.normalize("NFC", fields["word"]).replace("’", "'")
        if fields.get("not_a_word") == "true" or not ALLOWED.fullmatch(word):
            continue
        if len(word) > 40 or len(word.lower()) != len(word) or max(word) > "\uffff":
            continue
        common = int(fields["f"])
        rude = fields.get("possibly_offensive") == "true" and word not in HARMLESS
        rude = rude or common == 0
        if word not in best or best[word][0] < common:
            best[word] = (common, rude)
    more = MORE[name[:2]].split()
    for word, common in zip(more[::2], more[1::2]):
        # Where both are words, the one in small letters stays the likelier.
        small = best.get(word.lower(), (256,))[0] if word != word.lower() else 256
        best[word] = (min(int(common), small - 1), False)
    # The more common spelling of the same letters comes first.
    order = sorted(best, key=lambda w: (w.lower(), -best[w][0], w))
    return "".join(f"{w}\t{best[w][0]}{'!' if best[w][1] else ''}\n" for w in order)


def emoji():
    lines, known = [], set()
    for line in get(EMOJI).decode().splitlines():
        if line.startswith("# group: "):
            lines.append("# " + line.removeprefix("# group: "))
        elif "; fully-qualified" in line:
            codes = [int(c, 16) for c in line.split(";")[0].split()]
            # The same ones in other colours of skin would be five times as many.
            if any(0x1F3FB <= c <= 0x1F3FF for c in codes):
                continue
            sign = "".join(map(chr, codes))
            if sign not in known:
                known.add(sign)
                lines.append(sign)
    # The parts emoji are made of are a group too, without any of its own.
    full = [a for a, b in zip(lines, lines[1:] + ["# "]) if a[:2] != "# " or b[:2] != "# "]
    return "\n".join(full) + "\n"


for name, file in (("en_US", "en.txt"), ("de", "de.txt")):
    (root / file).write_text(words(name))
(root / "emoji.txt").write_text(emoji())
for file in (root / name for name in ("en.txt", "de.txt", "emoji.txt")):
    print(file.name, len(file.read_text().splitlines()), "lines")
