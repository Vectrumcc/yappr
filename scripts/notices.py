#!/usr/bin/env python3
"""Writes THIRD_PARTY_NOTICES.md from the licences of everything inside Yappr.

    scripts/notices.py

Needs only cargo. Run it after changing a dependency. It stops if something
has no licence text, or one that doesn't fit a program under the MIT licence.
"""

import json
import re
import subprocess
import sys
import textwrap
from collections import defaultdict
from pathlib import Path

root = Path(__file__).resolve().parent.parent
assets = root / "assets"

command = ["cargo", "metadata", "--format-version=1", "--locked"]
command += ["--filter-platform=x86_64-unknown-linux-gnu"]
metadata = json.loads(subprocess.check_output(command, cwd=root))
packages = {p["id"]: p for p in metadata["packages"]}
nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}

# What ends up in the program: no development or build dependencies.
wanted, todo = set(), list(metadata["workspace_members"])
while todo:
    this = todo.pop()
    if this in wanted:
        continue
    wanted.add(this)
    for dependency in nodes[this]["deps"]:
        if any(kind["kind"] is None for kind in dependency["dep_kinds"]):
            todo.append(dependency["pkg"])
wanted -= set(metadata["workspace_members"])


def clean(text):
    lines = [line.rstrip() for line in text.replace("\r", "").strip().split("\n")]
    return re.sub(r"\n{3,}", "\n\n", "\n".join(lines))


def texts(package):
    """The licence files of a crate. MIT is enough where there is a choice."""
    folder = Path(package["manifest_path"]).parent
    names = ("license", "licence", "copying", "notice", "unlicense", "copyright")
    files = [f for f in sorted(folder.iterdir()) if f.is_file()]
    files = [f for f in files if f.name.lower().startswith(names)]
    choice = re.split(r"\s+OR\s+|/", package["license"])
    mit = [f for f in files if "mit" in f.name.lower()]
    if mit and "MIT" in [c.strip() for c in choice] and "AND" not in package["license"]:
        files = mit
    return [clean(f.read_text(errors="replace")) for f in files]


STANDARD = {
    "MIT": """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.""",
}

users = defaultdict(list)
problems = []
for identity in wanted:
    package = packages[identity]
    licence = package["license"] or ""
    if "GPL" in licence and " OR " not in licence:
        problems.append(f"{package['name']}: {licence}")
    found = texts(package)
    if not found:
        # Some crates name a licence without including its text.
        choice = [c.strip(" ()") for c in re.split(r"\s+OR\s+|/", licence)]
        known = next((c for c in ("MIT", "Apache-2.0") if c in choice), None)
        who = ", ".join(re.sub(r"\s*<.*?>", "", a) for a in package["authors"])
        who = who or f"the authors of {package['name']}"
        if known == "MIT":
            found = [f"MIT License\n\nCopyright (c) {who}\n\n{STANDARD['MIT']}"]
        elif known == "Apache-2.0":
            found = ["apache"]
        else:
            problems.append(f"{package['name']}: no text for {licence}")
    for text in found:
        users[text].append(f"{package['name']} {package['version']}")

apache = next(t for t in users if "Version 2.0, January 2004" in t and "APPENDIX" in t)
users[apache] += users.pop("apache", [])
# The same Apache licence comes with a dozen different line breaks.
same = defaultdict(list)
for text in list(users):
    start = " ".join(text.split())[:600]
    if "Apache License" in start[:60] and "Version 2.0, January 2004" in start:
        ending = " ".join(text.split("END OF TERMS AND CONDITIONS")[-1].split())
        if "Copyright" not in ending or "[yyyy]" in ending or "{yyyy}" in ending:
            if text != apache:
                users[apache] += users.pop(text)

native = Path(
    next(p for p in packages.values() if p["name"] == "transcribe-cpp-sys")["manifest_path"]
).parent
while not (native / "ggml").is_dir():
    native = native.parent
mit = clean((native / "LICENSE").read_text())

parts = [
    "# Licences",
    """Yappr itself is under the MIT licence, see LICENSE. It contains the work of
many others. `scripts/notices.py` puts this list together.""",
    "## Handy",
    """The list of speech models is `catalog.json` from `@handy-computer/models`
0.5.0. How models are ranked and graded follows Handy as well. https://handy.computer""",
    "MIT License\n\nCopyright (c) 2025 CJ Pais\n\n" + STANDARD["MIT"],
    "## transcribe.cpp",
    mit,
    "## Parts of transcribe.cpp, ggml among them",
    re.sub(r"^(#+)", r"##\1", clean((native / "THIRD-PARTY-LICENSES.md").read_text()), flags=re.M),
    clean((native / "ggml/LICENSE").read_text()),
    "## Silero VAD",
    "The model that finds the pauses, `silero-vad-v6.2`.",
    clean((native / "src/third_party/silero_vad/LICENSE").read_text()),
    "## Fonts",
]
for name, file in (
    ("Nunito", "OFL-Nunito.txt"),
    ("Fredoka", "OFL-Fredoka.txt"),
    ("IBM Plex Mono", "OFL-IBMPlexMono.txt"),
    ("Material Symbols Rounded, reduced to the icons in use, two of them in the tray icon", "LICENSE-MaterialSymbols.txt"),
):
    text = clean((assets / "fonts" / file).read_text())
    if "Version 2.0, January 2004" in text[:400]:
        text = "Under the Apache licence 2.0, which is further down."
    parts += [f"### {name}", text]
words = root / "crates/yappr-phone/words"
parts += [
    "## The phone's keyboard",
    """The words and how common they are come from Android's keyboard, LatinIME,
Copyright (c) 2008, The Android Open Source Project. They are under the Apache licence 2.0, which is
further down. Includes dictionaries © Lexiteria LLC, used by permission. `scripts/words.py` changes them.""",
    """How common words are and which follow each other was also counted in sentences of Tatoeba
(https://tatoeba.org), by its contributors, under CC BY 2.0 (https://creativecommons.org/licenses/by/2.0/),
and in those of Mozilla's Common Voice, which are in the public domain (CC0). The sentences
themselves aren't part of the app.""",
    "The emoji, their order and their names are from Unicode.",
    clean((words / "LICENSE-emoji.txt").read_text()),
    "## Test recording",
    """`assets/speech/jfk.wav` is from John F. Kennedy's inaugural address of 1961.
It is in the public domain. It isn't part of the installed app.""",
    "## Rust libraries",
]
for text, names in sorted(users.items(), key=lambda u: (-len(u[1]), u[1][0].lower())):
    names = sorted(set(names), key=str.lower)
    more = f" and {len(names) - 1} more" if len(names) > 1 else ""
    parts += [f"### {names[0]}{more}"]
    parts += [", ".join(names)] if more else []
    parts += [text]

if problems:
    sys.exit("\n".join(problems))
# The app shows this list without wrapping lines.
lines = []
for line in "\n\n".join(parts).split("\n"):
    indent = " " * (len(line) - len(line.lstrip()))
    wrapped = textwrap.wrap(line, 100, subsequent_indent=indent, break_long_words=False, break_on_hyphens=False)
    lines += wrapped if len(line) > 100 else [line]
(root / "THIRD_PARTY_NOTICES.md").write_text("\n".join(lines) + "\n")
print(f"{len(wanted)} crates, {len(users)} different texts")
