#!/usr/bin/env python3
"""Writes the phone keyboard's word lists, its pairs of words and its emoji.

    scripts/words.py [--cache folder] [--sentences folder]

The words are those of Android's own keyboard (LatinIME, Apache 2.0), with how
common each is, from 0 to 255 on a logarithmic scale. Each line of a list has a
word, a tab and how common it is. An exclamation mark at the end means that it's
never suggested.

How common they are is corrected with sentences that people wrote: those of
Tatoeba (CC BY 2.0) and of Mozilla's Common Voice (CC0). Words that Android's
lists lack come from there too, and which word follows which. A line of pairs-en.txt
has a word in small letters, how much rarer than usual any other word is after it,
and then the words that follow, each with how common it is there. "." stands for
the beginning of a sentence and "," for any comma. Two words before mean the same,
compared with the last of them alone.

--cache keeps what was downloaded. --sentences writes the ones that were left out
of all this to a folder, to measure the keyboard with (`examples/how_well.rs`).

The emoji, their order and what they are called are from Unicode. Where skin can
have a colour, a tab and the lightest one follow in emoji.txt. In emoji-en.txt
and emoji-de.txt each has a tab, its name and other words for it, separated by |.
A line that begins with = has a word and the emoji to suggest for it.
"""

import argparse
import base64
import bz2
import collections
import concurrent.futures
import gzip
import hashlib
import math
import random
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
TATOEBA = "https://downloads.tatoeba.org/exports/per_language/{0}/{0}_sentences.tsv.bz2"
# Newer ones are left out, so that the lists come out the same another time.
LAST_TATOEBA = 14_168_008
COMMON_VOICE = (
    "https://raw.githubusercontent.com/common-voice/common-voice"
    "/a7cf2c2e7a922fe53f5150bbe49d5939f99aedf3/server/data/{}/{}.txt"
)
EMOJI = "https://unicode.org/Public/17.0.0/emoji/emoji-test.txt"
NAMES = "https://raw.githubusercontent.com/unicode-org/cldr/release-48/common/{}/{}.xml"
ALLOWED = re.compile(r"[^\W\d_]+(?:['’-][^\W\d_]+)*['’]?")

# Android's lists know only one spelling of the same letters, so German nouns
# such as Essen and the polite Sie are missing. These are put in by hand, as are
# everyday words that are newer than the lists.
MORE = {
    "de": """morgen 165 Sie 185 Ihnen 130 Ihr 130 Ihre 125 Ihren 120 Abend 135 Morgen 125 Mittag 110
        Mama 110 Papa 115 Oma 105 Essen 110 Trinken 85 Hallo 135 Danke 135 Bitte 120
        Tschüss 105 ok 110 Laptop 100 App 115 Uni 110 Auto 130 Pizza 100
        Preis 130 Regen 115 schreibst 95 Liebe 120 Lieben 95 Grüße 120 Schritt 125
        Leben 140 Arbeiten 105 Treffen 115 Gute 105 Guten 110 WLAN 95 Selfie 85
        okay 110 hey 105 sorry 110""",
    "en": "ok 120 lol 100 wifi 95 selfie 95 emoji 95",
}
# Android's German list has these only as the English word in small letters. The
# noun takes its place.
NOUNS = """Bus 115 System 120 Information 115 Plan 115 Radio 110 Design 105 Service 110
    Management 100 Star 100 Level 95 Status 105 Standard 105 Code 100 Box 100 Link 100
    Element 100 Ball 110 Bass 95 Job 110 Nation 100 Manager 105 Maximum 95 Minimum 95
    Formation 90 Administration 85 Training 105 Event 100 Events 95 Feature 85
    Features 85 Cover 90 Meeting 100 Meetings 90 Budget 95 Marketing 95 Boss 90 Bonus 90
    Ranking 85 Review 80 Reviews 80 Support 95 Update 95 Updates 90 Download 90
    Downloads 85 Backup 85 Display 90 Desktop 85 Layout 85 Monitor 90 Filter 90
    Signal 100 Reserve 90 Transfer 90 Trend 95 Trends 90 Limit 90 Patent 90
    Potential 100 Evolution 90 Transformation 85 Navigation 85 Radar 80 Laser 80 Tank 90
    Pool 90 Stress 100 Fitness 90 Shop 95 Shopping 85 Taxi 90 Ticket 95 Trailer 85
    Trick 90 Trauma 85 Tool 90 Tools 90 Blog 90 Poster 85 Puzzle 80 Container 85
    Client 80 Chip 80 Chips 85 Clip 85 Clips 80 Champion 80 Horror 80 Rock 100 Pop 95
    Punk 80 Single 90 Show 105 Story 95 Sound 95 Sounds 80 Performance 90 Statement 85
    Script 80 Session 80 Score 80 Spot 85 Camp 90 Test 115 Fan 100 Post 115
    Investment 80 Import 85"""
# Marked as offensive there, though hardly anyone could do without them.
HARMLESS = """kommen gekommen extrem weißer dreier böse eindringen reif ausgezogen schmutzig
    dumm Dummkopf nackt rasiert dreckig besoffen jüdisch lecken sinnlich verdammt US AI Sri Mt
    Ed Danny co re em et ha supremacy placenta uterus urinary morphine codeine virgin serials
    studs penthouse condom condoms""".split()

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


WORD = re.compile(r"[^\W\d_]+(?:'[^\W\d_]+)*")
# A word after one of these may have its capital only because of that.
BEGINS = re.compile(r"[.!?:…„“”\"»«()\[\]–—]|(?:^|\s)'|- ")
# Where the sentences are from, and how much each counts. Those of Tatoeba are the
# most like what people write to each other.
SOURCES = {"tatoeba": 0.55, "sentence-collector": 0.2, "wiki": 0.25}
# They're in every other sentence of Tatoeba.
EXAMPLES = set("Tom Toms Tom's Mary Marys Mary's Maria Marias".split())
# Never suggested, though Android's lists don't know them.
RUDE = set(
    "fotze fotzen hure huren hurensohn nigger neger schwuchtel schwuchteln kanake kanaken"
    " wichser arschloch arschlöcher fick ficken fickt gefickt".split()
)
OLD = re.compile(r"(?i)\b(daß|muß|mußt|mußte\w*|müßt\w*|laß|laßt|läßt|wußt\w*|gewußt|bißchen|wißt|ißt|vergiß|paßt|schloß|fluß|naß|kuß|haßt|häßlich)\b")
MOST_PAIRS = 300_000
MOST_THREES = 300_000

options = argparse.ArgumentParser()
options.add_argument("--cache", type=Path)
options.add_argument("--sentences", type=Path)
options = options.parse_args()


def get(address):
    kept = options.cache and options.cache / hashlib.sha256(address.encode()).hexdigest()[:16]
    if kept and kept.exists():
        return kept.read_bytes()
    with urllib.request.urlopen(address) as answer:
        found = answer.read()
    if kept:
        options.cache.mkdir(parents=True, exist_ok=True)
        kept.write_bytes(found)
    return found


# The scale of Android's lists: the logarithm of how likely a word is, and back.
def chance(common):
    return math.exp(0.085 * (common - 82) - 15.2)


def scale(chance):
    return max(1, min(255, round(82 + (math.log(chance) + 15.2) / 0.085)))


def android(name):
    text = gzip.decompress(base64.b64decode(get(LATIN.format(name)))).decode()
    best = {}
    for line in text.splitlines():
        if not line.startswith(" word="):
            continue
        fields = dict(f.split("=", 1) for f in line.strip().split(",") if "=" in f)
        word = unicodedata.normalize("NFC", fields["word"]).replace("’", "'")
        if fields.get("not_a_word") == "true" or not fits(word):
            continue
        common = int(fields["f"])
        rude = fields.get("possibly_offensive") == "true" and word not in HARMLESS
        rude = rude or common == 0
        if word not in best or best[word][0] < common:
            best[word] = (common, rude)
    return best


def fits(word):
    same = len(word) <= 40 and len(word.lower()) == len(word) and max(word) <= "\uffff"
    return same and ALLOWED.fullmatch(word)


def read_sentences(language):
    """Each sentence with where it's from and what it's for: to count, or to measure
    with. The same one is always for the same."""
    three = {"en": "eng", "de": "deu"}[language]
    texts = []
    for line in bz2.decompress(get(TATOEBA.format(three))).decode().splitlines():
        number, _, text = line.split("\t")
        if int(number) <= LAST_TATOEBA:
            texts.append(("tatoeba", text))
    for source, file in (("sentence-collector", "sentence-collector"), ("wiki", f"wiki.{language}")):
        text = get(COMMON_VOICE.format(language, file)).decode()
        texts += [(source, line) for line in text.splitlines()]
    seen = set()
    for source, text in texts:
        text = unicodedata.normalize("NFC", text).replace("’", "'")
        key = " ".join(WORD.findall(text.lower()))
        digest = hashlib.md5(key.encode()).digest()
        if not key or digest[:8] in seen:
            continue
        seen.add(digest[:8])
        number = int.from_bytes(digest[8:12], "big") % 100
        part = "count" if number > 1 or source == "wiki" else ("tune", "test")[number]
        yield source, part, text


def count(language):
    """How often each word is there and which follow each other. A word that begins
    a sentence is looked at later, since its capital may mean nothing."""
    alone = {source: collections.Counter() for source in SOURCES}
    begins = {source: collections.Counter() for source in SOURCES}
    pairs = collections.Counter()
    # The encyclopedia's would take too much memory and are little like a chat.
    threes = collections.Counter()
    kept = {"tune": [], "test": []}
    for source, part, text in read_sentences(language):
        if part != "count":
            kept[part].append(text)
            continue
        before, end = ".", 0
        first = None
        for found in WORD.finditer(text):
            word, between = found[0], text[end : found.start()]
            begin = end == 0 or BEGINS.search(between) is not None
            context = "." if begin else "," if between == ", " else before if between == " " else None
            end = found.end()
            if word in EXAMPLES:
                before = first = None
                continue
            (begins if begin else alone)[source][word] += 1
            if context:
                # Many of the encyclopedia's don't come up between people.
                pairs[context, word, begin] += {"tatoeba": 1, "wiki": 0.25}.get(source, 2)
                # Then this is no beginning, so it's written as it is.
                if first and context == before and source != "wiki":
                    threes[f"{first} {context} {word}"] += 1 if source == "tatoeba" else 2
            first = context
            before = word.lower()
    return alone, begins, pairs, threes, kept


def settle(listed, alone, begins):
    """The words at the beginning of sentences the way they're written elsewhere."""
    spelled = {}
    total = sum(alone.values(), collections.Counter())
    for word in set().union(*begins.values()):
        ways = {word, word.lower(), word[0].lower() + word[1:]}
        known = [w for w in sorted(ways) if total[w] > 0 or w in listed]
        # A noun rarely begins a sentence, for it has an article.
        often = lambda w: total[w] * (1 if w != w.lower() else 5)
        spelled[word] = max(known, key=lambda w: (often(w), listed.get(w, (0,))[0]), default=None)
    for source, words in begins.items():
        for word, times in words.items():
            if spelled[word]:
                alone[source][spelled[word]] += times
    return spelled


def words(language, listed, counted, other):
    """The list of a language. `other` are the words of the other one."""
    alone, chances = counted
    best = {}
    total = sum(alone.values(), collections.Counter())
    small = collections.Counter()
    for word, times in total.items():
        small[word.lower()] += times
    foreign = lambda word: other.get(word, 0) > 8 * chances.get(word, 1e-9)
    for word, (common, rude) in listed.items():
        times, here = total[word], chances.get(word, 0)
        if times >= 5:
            # A word of the other language is only as common as it's really here.
            mine = 0 if foreign(word) else 0.3
            common = scale(chance(common) ** mine * here ** (1 - mine))
        elif times:
            common = scale(math.sqrt(chance(common) * here))
        elif "-" not in word and word not in EXAMPLES:
            # Nobody writes it, though it may be an abbreviation.
            common = min(common, 85 if word.isupper() else 58)
        best[word] = (common, rude)
    for word, times in total.items():
        if word in best or not fits(word) or len(word) < 2 or word.isupper():
            continue
        low = word.lower()
        capital = word != low
        if times < (3 if language == "de" else 5) or foreign(word) or "'" in word and capital:
            continue
        if capital and sum(1 for a in alone.values() if a[word]) < 2 and language == "en":
            continue
        if capital:
            # Names are the same in both, and those in English are all that has one.
            shared = other.get(word, 0) > 0.3 * chances[word]
            enough = 20 if language == "en" or shared else 3
            if times < enough or times < 0.03 * small[low] or word[1:] != word[1:].lower():
                continue
            if language == "en" and small[low] > 1.5 * times:
                continue
        elif times < 0.05 * small[low]:
            # Someone forgot the capital.
            continue
        # From before 1996.
        new = word.replace("ß", "ss")
        if "ß" in word and total[new] >= times:
            continue
        best[word] = (scale(chances[word]), low in RUDE)
    more = MORE[language].split()
    for word, common in zip(more[::2], more[1::2]):
        best[word] = (max(int(common), best.get(word, (0,))[0]), False)
    if language == "de":
        nouns = NOUNS.split()
        for word, common in zip(nouns[::2], nouns[1::2]):
            best[word] = (max(int(common), best.get(word, (0,))[0]), False)
            if total[word.lower()] < 0.2 * total[word] or foreign(word.lower()):
                best.pop(word.lower(), None)
    return best


def write_words(best):
    # The more common spelling of the same letters comes first.
    order = sorted(best, key=lambda w: (w.lower(), -best[w][0], w))
    return "".join(f"{w}\t{best[w][0]}{'!' if best[w][1] else ''}\n" for w in order)


def write_pairs(best, pairs, threes, spelled, repeated):
    after = collections.defaultdict(collections.Counter)
    for (before, word, begin), times in pairs.items():
        word = spelled[word] if begin else word
        if word and word not in repeated:
            after[before][word] += times
    usual = {word: chance(common) for word, (common, _) in best.items()}
    lines, rest = follow(best, after, lambda before, word: usual[word], MOST_PAIRS)

    def with_one(before, word):
        """How likely it is after the last word alone, as the keyboard will know it."""
        last = before.split(" ")[1]
        found = lines.get(last, {}).get(word)
        return chance(found) if found else usual[word] * math.exp(-0.085 * rest.get(last, 0))

    after = collections.defaultdict(collections.Counter)
    for key, times in threes.items():
        if times > 1:
            before, _, word = key.rpartition(" ")
            if word not in repeated:
                after[before][word] += times
    more, more_rest = follow(best, after, with_one, MOST_THREES)
    text = ""
    for all_lines, all_rest in ((lines, rest), (more, more_rest)):
        for before in sorted(all_lines):
            words = sorted(all_lines[before].items(), key=lambda f: (-f[1], f[0]))
            text += f"{before}\t{all_rest[before]}\t{' '.join(f'{w} {c}' for w, c in words)}\n"
    return text


def follow(best, after, usually, most):
    """The words that are likelier after others than `usually`, and how much less
    likely all the others are."""
    found, rest = [], {}
    for before, words in after.items():
        every = sum(words.values())
        if every < 5:
            continue
        # Those seen once say how likely one is that never was.
        left = min(0.95, (0.6 * len(words) + 2) / (every + 2))
        rest[before] = round(-math.log(left) / 0.085)
        for word, times in words.items():
            if times < 2 or word not in best or best[word][1]:
                continue
            before_that = usually(before, word)
            here = scale(max(times - 0.6, 0) / every + left * before_that)
            gain = here - scale(before_that)
            if gain >= 8:
                found.append((times * gain, before, word, here))
    found.sort(key=lambda f: (-f[0], f[1:]))
    lines = collections.defaultdict(dict)
    for _, before, word, here in found[:most]:
        lines[before][word] = here
    return lines, rest


def write_sentences(folder, kept, chances, repeated):
    folder.mkdir(parents=True, exist_ok=True)
    odd = re.compile(r"\b(Tom|Mary|Maria)\b|[^\w\s.,!?']|\d")
    for language, parts in kept.items():
        for part, texts in parts.items():
            texts = [t for t in texts if not repeated[language] & set(WORD.findall(t))]
            # From before 1996 it isn't right any more.
            texts = [t for t in texts if not OLD.search(t)]
            texts = [t for t in texts if 3 <= len(WORD.findall(t)) <= 16 and not odd.search(t)]
            random.Random(1).shuffle(texts)
            (folder / f"{part}.{language}.txt").write_text("\n".join(texts) + "\n")
    for language, other in (("en", "de"), ("de", "en")):
        low = {l: collections.Counter() for l in chances}
        for l, words in chances.items():
            for word, c in words.items():
                low[l][word.lower()] += c
        only = [w for w, c in low[language].items() if c > 3e-7 and c > 30 * (low[other][w] + 3e-8)]
        (folder / f"only.{language}.txt").write_text("\n".join(sorted(only)) + "\n")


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


def one_language(language):
    listed = android({"en": "en_US"}.get(language, language))
    alone, begins, pairs, threes, kept = count(language)
    spelled = settle(listed, alone, begins)
    every = {source: sum(words.values()) for source, words in alone.items()}
    chances = collections.Counter()
    for source, words in alone.items():
        for word, times in words.items():
            chances[word] += SOURCES[source] * times / every[source]
    # The names in Tatoeba's sentences are always the same few.
    repeated = set()
    for word in list(chances):
        if word != word.lower():
            others = [s for s in SOURCES if s != "tatoeba"]
            share = sum(SOURCES[s] for s in others)
            there = sum(SOURCES[s] * alone[s][word] / every[s] for s in others) / share
            if chances[word] > 5 * max(there, 2e-7) and (language == "en" or word not in listed):
                chances[word] = max(there, 1e-8)
                repeated.add(word)
    return listed, alone, chances, (pairs, threes), spelled, repeated, kept


if __name__ == "__main__":
    LANGUAGES = ("en", "de")
    with concurrent.futures.ProcessPoolExecutor() as pool:
        found = dict(zip(LANGUAGES, pool.map(one_language, LANGUAGES)))
    for language, other in (("en", "de"), ("de", "en")):
        listed, alone, chances, pairs, spelled, repeated, _ = found[language]
        best = words(language, listed, (alone, chances), found[other][2])
        (root / f"{language}.txt").write_text(write_words(best))
        (root / f"pairs-{language}.txt").write_text(write_pairs(best, *pairs, spelled, repeated))
    if options.sentences:
        kept = {language: found[language][6] for language in LANGUAGES}
        chances, repeated = ({l: found[l][n] for l in LANGUAGES} for n in (2, 5))
        write_sentences(options.sentences, kept, chances, repeated)
    text, signs = emoji()
    (root / "emoji.txt").write_text(text)
    for language in ("en", "de"):
        (root / f"emoji-{language}.txt").write_text(names(language, signs))
    for file in sorted(root.glob("*.txt")):
        if file.name.startswith("LICENSE"):
            continue
        print(file.name, len(file.read_text().splitlines()), "lines")
