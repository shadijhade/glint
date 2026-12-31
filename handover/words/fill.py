"""Fills the catalogs' empty entries, after `node scripts/i18n.mjs update`.

    python handover/words/fill.py handover/words/studio.json          fills locales/<code>.po from that file
    python handover/words/fill.py handover/words/studio.json --dry    only says what it would fill, and what stays empty
    python handover/words/fill.py --left de                           lists what a catalog has no words for

The file has {"de": {"English text": "deutscher Text"}, "ar": {…}, …}: studio.json is what studio.mjs writes from the
studio's own word maps, and one written by hand looks the same. Run `node scripts/i18n.mjs update` again afterwards.
Only an entry that is empty is filled. One that i18n.mjs filled with the words of a text that is nearly the same is
marked `#, fuzzy` and is to be read: "Swan" got the words of "Swap" once.
"""
import json
import os
import sys

LOCALES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "locales")
# The sentence for a count of one, and the sentence of the script that it is a form of.
ONE = {
    "1 more": "{n} more",
    "One thing is hard to read": "{n} things are hard to read",
    "There is room for one sticker": "There is room for {n} stickers",
}
# The form that an entry without a context has, where it is not "other".
PLAIN = {"ru": "many", "pl": "many"}
DRY = "--dry" in sys.argv


def text_of(lines):
    """The text that the quoted lines of an entry spell."""
    return "".join(json.loads(line) for line in lines)


def entries(lines):
    """Every entry of a catalog: whether it is marked fuzzy, its context, its id, its text, and the lines that the text
    is on, from the first up to the one behind the last."""
    at, fuzzy, context = 0, False, None
    while at < len(lines):
        line = lines[at]
        if line == "":
            fuzzy, context = False, None
        elif line.startswith("#,"):
            fuzzy = "fuzzy" in line
        elif line.startswith("msgctxt "):
            context = json.loads(line[len("msgctxt "):])
        elif line.startswith("msgid "):
            ids = [line[len("msgid "):]]
            at += 1
            while lines[at].startswith('"'):
                ids.append(lines[at])
                at += 1
            assert lines[at].startswith("msgstr "), (at, lines[at])
            start, texts = at, [lines[at][len("msgstr "):]]
            at += 1
            while at < len(lines) and lines[at].startswith('"'):
                texts.append(lines[at])
                at += 1
            yield fuzzy, context, text_of(ids), text_of(texts), start, at
            continue
        at += 1


def said(code, words, context, msgid):
    """The words for a sentence, in the form that the entry is for."""
    if msgid in ONE:
        forms = words.get(ONE[msgid])
        text = (forms.get("one") or forms.get("other")) if isinstance(forms, dict) else None
        # The English of a count of one names no number, and what it doesn't name a translation can't either.
        return text and text.replace("{n}", "1")
    found = words.get(msgid)
    if isinstance(found, dict):
        plain = found.get(PLAIN.get(code, "other")) or found.get("other")
        return found.get(context, plain) if context else plain
    return None if context else found


def read(code):
    path = os.path.join(LOCALES, f"{code}.po")
    with open(path, "rb") as file:
        data = file.read()
    newline = "\r\n" if b"\r\n" in data else "\n"
    return path, newline, data.decode("utf-8").split(newline)


if "--left" in sys.argv:
    for fuzzy, context, msgid, text, _, _ in entries(read(sys.argv[sys.argv.index("--left") + 1])[2]):
        if msgid and (fuzzy or not text):
            print(("FUZZY " if fuzzy else "") + (f"[{context}] " if context else "") + json.dumps(msgid, ensure_ascii=False))
    sys.exit()

with open([arg for arg in sys.argv[1:] if not arg.startswith("--")][0], encoding="utf-8") as file:
    WORDS = json.load(file)
for code, words in WORDS.items():
    path, newline, lines = read(code)
    out, kept, filled, left = [], 0, 0, []
    for _, context, msgid, text, start, end in entries(lines):
        if not msgid or text:
            continue
        put = said(code, words, context, msgid)
        if not put:
            left.append((context, msgid))
            continue
        out += [*lines[kept:start], "msgstr " + json.dumps(put, ensure_ascii=False)]
        kept, filled = end, filled + 1
    if filled and not DRY:
        with open(path, "wb") as file:
            file.write(newline.join(out + lines[kept:]).encode("utf-8"))
    print(f"{code}: {filled} filled, {len(left)} still empty")
    if code == "de":
        for context, msgid in left:
            print("   ", f"[{context}] " if context else "", msgid[:110], sep="")
