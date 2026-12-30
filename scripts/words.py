#!/usr/bin/env python3
"""Writes the phone keyboard's word lists and its emoji.

    scripts/words.py

The words are those of Android's own keyboard (LatinIME, Apache 2.0), with how
common each is, from 0 to 255 on a logarithmic scale. Each line of a list has a
word, a tab and how common it is. An exclamation mark at the end means that it's
never suggested.

The emoji, their order and what they are called are from Unicode. Where skin can
have a colour, a tab and the lightest one follow in emoji.txt. In emoji-en.txt
and emoji-de.txt each has a tab, its name and other words for it, separated by |.
A line that begins with = has a word and the emoji to suggest for it.
"""

import base64
import gzip
import re
import unicodedata
import urllib.request
import xml.etree.ElementTree as ElementTree
from pathlib import Path

root = Path(__file__).resolve().parent.parent / "crates/yappr-phone/words"
LATIN = (
    "https://android.googlesource.com/platform/packages/inputmethods/LatinIME"
    "/+/refs/heads/main/dictionaries/{}_wordlist.combined.gz?format=TEXT"
)
EMOJI = "https://unicode.org/Public/17.0.0/emoji/emoji-test.txt"
NAMES = "https://raw.githubusercontent.com/unicode-org/cldr/release-48/common/{}/{}.xml"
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

# A word that is an emoji's name suggests it. These do as well, or suggest
# another one than that.
SUGGESTED = {
    "en": """love ❤️ heart ❤️ lol 😂 haha 😂 hahaha 😂 lmao 🤣 rofl 🤣 yes 👍 ok 👌 okay 👌 thanks 🙏
        please 🙏 sorry 😔 congrats 🎉 congratulations 🎉 party 🎉 birthday 🎂 happy 😊 sad 😢
        angry 😡 tired 😴 sleep 😴 kiss 😘 hug 🤗 wow 😮 cool 😎 fire 🔥 lit 🔥 wink 😉 cry 😭 crying 😭
        hello 👋 hi 👋 hey 👋 bye 👋 goodbye 👋 coffee ☕ tea 🍵 beer 🍺 beers 🍻 cheers 🍻 wine 🍷
        burger 🍔 fries 🍟 lunch 🍽️ dinner 🍽️ breakfast 🥐 cake 🍰 dog 🐶 cat 🐱 mouse 🐭 cow 🐮
        pig 🐷 sun ☀️ sunny ☀️ rain 🌧️ raining 🌧️ snow ❄️ snowing ❄️ hot 🥵 cold 🥶 sick 🤒 money 💰
        car 🚗 bus 🚌 train 🚆 plane ✈️ flight ✈️ bike 🚲 home 🏠 house 🏠 work 💼 phone 📱 call 📞
        music 🎵 song 🎵 movie 🎬 football ⚽ soccer ⚽ basketball 🏀 tennis 🎾 gym 💪 strong 💪
        running 🏃 swimming 🏊 beach 🏖️ vacation 🏖️ holiday 🏖️ christmas 🎄 easter 🐣 halloween 🎃
        gift 🎁 present 🎁 idea 💡 time ⏰ late ⏰ star ⭐ night 🌙 morning 🌅 flowers 💐 flower 🌸
        think 🤔 hmm 🤔 shrug 🤷 facepalm 🤦 luck 🍀 pray 🙏 clap 👏 bravo 👏 perfect 👌 poop 💩
        shit 💩 ghost 👻 hungry 😋 yummy 😋 delicious 😋 eyes 👀 look 👀 rocket 🚀 baby 👶 king 👑
        queen 👑 book 📖 school 🏫 doctor 🧑‍⚕️ warning ⚠️ done ✅ check ✅ wrong ❌ no 👎""",
    "de": """liebe ❤️ herz ❤️ lol 😂 haha 😂 hahaha 😂 hihi 😂 ja 👍 ok 👌 okay 👌 danke 🙏 bitte 🙏 sorry 😔
        entschuldigung 😔 glückwunsch 🎉 party 🎉 feier 🎉 feiern 🎉 geburtstag 🎂 glücklich 😊 traurig 😢
        wütend 😡 sauer 😡 müde 😴 schlafen 😴 kuss 😘 küsschen 😘 umarmung 🤗 wow 😮 cool 😎 feuer 🔥
        weinen 😭 hallo 👋 hi 👋 hey 👋 tschüss 👋 moin 👋 servus 👋 kaffee ☕ tee 🍵 bier 🍺 biere 🍻
        prost 🍻 wein 🍷 burger 🍔 pommes 🍟 mittagessen 🍽️ abendessen 🍽️ essen 🍽️ frühstück 🥐 kuchen 🍰
        hund 🐶 katze 🐱 maus 🐭 kuh 🐮 schwein 🐷 sonne ☀️ sonnig ☀️ regen 🌧️ regnet 🌧️ schnee ❄️
        schneit ❄️ heiß 🥵 kalt 🥶 krank 🤒 geld 💰 auto 🚗 bus 🚌 zug 🚆 bahn 🚆 flugzeug ✈️ flug ✈️
        fahrrad 🚲 rad 🚲 zuhause 🏠 haus 🏠 arbeit 💼 handy 📱 telefon 📞 musik 🎵 lied 🎵 film 🎬 kino 🎬
        fußball ⚽ basketball 🏀 tennis 🎾 sport 💪 stark 💪 laufen 🏃 joggen 🏃 schwimmen 🏊 strand 🏖️
        urlaub 🏖️ ferien 🏖️ weihnachten 🎄 ostern 🐣 halloween 🎃 geschenk 🎁 idee 💡 uhr ⏰ stern ⭐
        nacht 🌙 blumen 💐 blume 🌸 hm 🤔 hmm 🤔 keine 🚫 glück 🍀 bravo 👏 perfekt 👌 kacke 💩 scheiße 💩
        gespenst 👻 hunger 😋 lecker 😋 augen 👀 rakete 🚀 baby 👶 könig 👑 königin 👑 buch 📖 schule 🏫
        arzt 🧑‍⚕️ achtung ⚠️ fertig ✅ erledigt ✅ falsch ❌ nein 👎""",
}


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


TONES = range(0x1F3FB, 0x1F400)


def plain(sign):
    """Without colours and without what only says that it's to be an emoji."""
    return "".join(c for c in sign if ord(c) not in TONES and c != "\ufe0f")


def emoji():
    lines, light = [], {}
    for line in get(EMOJI).decode().splitlines():
        if line.startswith("# group: "):
            lines.append("# " + line.removeprefix("# group: "))
        elif "; fully-qualified" in line:
            codes = [int(c, 16) for c in line.split(";")[0].split()]
            sign = "".join(map(chr, codes))
            tones = {c for c in codes if c in TONES}
            # The others only differ in this one letter.
            if tones == {TONES[0]}:
                light.setdefault(plain(sign), sign)
            if not tones and sign not in lines:
                lines.append(sign)
    # The parts emoji are made of are a group too, without any of its own.
    full = [a for a, b in zip(lines, lines[1:] + ["# "]) if a[:2] != "# " or b[:2] != "# "]
    signs = [line for line in full if not line.startswith("# ")]
    with_light = [f"{s}\t{light[plain(s)]}" if plain(s) in light else s for s in full]
    return "\n".join(with_light) + "\n", signs


def names(language, signs):
    called, others = {}, {}
    for kind in ("annotations", "annotationsDerived"):
        tree = ElementTree.fromstring(get(NAMES.format(kind, language)))
        for entry in tree.iter("annotation"):
            sign = plain(entry.get("cp"))
            if entry.get("type") == "tts":
                called[sign] = entry.text.strip()
            else:
                others[sign] = [w.strip() for w in entry.text.split("|")]
    lines, suggested = [], {}
    for sign in signs:
        name = called.get(plain(sign))
        if not name:
            continue
        # Flags are called "flag: Germany".
        own = name.split(": ")[-1].lower()
        words = [name] + [w for w in others.get(plain(sign), []) if w != name]
        lines.append(f"{sign}\t{'|'.join(words)}")
        if ALLOWED.fullmatch(own) and len(own) > 2:
            suggested.setdefault(own, sign)
    chosen = SUGGESTED[language].split()
    for word, sign in zip(chosen[::2], chosen[1::2], strict=True):
        assert sign in signs, f"{word}: {sign}"
        suggested[word] = sign
    lines += [f"={word}\t{sign}" for word, sign in sorted(suggested.items())]
    return "\n".join(lines) + "\n"


for name, file in (("en_US", "en.txt"), ("de", "de.txt")):
    (root / file).write_text(words(name))
text, signs = emoji()
(root / "emoji.txt").write_text(text)
for language in ("en", "de"):
    (root / f"emoji-{language}.txt").write_text(names(language, signs))
for file in sorted(root.glob("*.txt")):
    if file.name.startswith("LICENSE"):
        continue
    print(file.name, len(file.read_text().splitlines()), "lines")
