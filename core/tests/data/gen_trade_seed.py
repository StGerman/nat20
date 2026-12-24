"""Builds `srd-5.2.1-classes.json` and `srd-5.2.1-spells.json`, the SRD side of
core's class and spell tests (nat20-table's New trades design, rules K1 and S1).

Usage (standard library only, isolated mode):

    python3 -I core/tests/data/gen_trade_seed.py classes <wiki/classes dir> \
        > core/tests/data/srd-5.2.1-classes.json
    python3 -I core/tests/data/gen_trade_seed.py spells <srd-5.2.1-spells.json export> \
        > core/tests/data/srd-5.2.1-spells.json

The inputs are the project wiki's SRD 5.2.1 export (CC-BY-4.0): its class pages
and its spell list. The seeds take only numbers and names from them, never
rules text: for a class, its hit die, saves, training, skill choice, the columns
of its table at levels 1 to 4 and the names of its features of those levels and
of its subclass's; for a spell of levels 0 to 2, its level, school, classes,
casting time, range, duration, Concentration, Ritual, the save's ability and the
dice of its base level. A field this script cannot read stops it; nothing is
guessed.
"""

import html
import json
import os
import re
import sys

CLASSES = [
    "barbarian", "bard", "cleric", "druid", "fighter", "monk",
    "paladin", "ranger", "rogue", "sorcerer", "warlock", "wizard",
]
ABILITIES = ["strength", "dexterity", "constitution", "intelligence", "wisdom", "charisma"]
TOP_LEVEL = 4


def snake(name):
    name = name.lower().replace("'", "").replace("\u2019", "")
    return re.sub(r"[^a-z0-9]+", "_", name).strip("_")


def text(cell):
    return html.unescape(re.sub(r"<[^>]+>", "", cell)).strip()


def rows(table):
    return [
        [text(c) for c in re.findall(r"<t[hd][^>]*>(.*?)</t[hd]>", r, re.S)]
        for r in re.findall(r"<tr>(.*?)</tr>", table, re.S)
    ]


def fail(what):
    sys.exit(f"gen_trade_seed: {what}")


def trait(page, name):
    found = re.findall(rf"<td>{re.escape(name)}</td>\s*<td>(.*?)</td>", page, re.S)
    if len(found) != 1:
        fail(f"no single '{name}' trait")
    return text(found[0])


def names_list(value):
    """'A, B, and C' or 'A and B' -> ['A', 'B', 'C']"""
    value = re.sub(r",?\s+(?:and|or)\s+", ", ", value)
    return [v.strip() for v in value.split(",") if v.strip()]


def armor(value):
    if value == "None":
        return []
    out = []
    for part in names_list(value.replace(" armor", "")):
        part = part.lower()
        if part in ("light", "medium", "heavy"):
            out.append(part)
        elif part == "shields":
            out.append("shield")
        else:
            fail(f"armor '{value}'")
    return out


def weapons(value):
    m = re.fullmatch(r"Simple (?:weapons )?and Martial weapons", value)
    if m:
        return {"categories": ["simple", "martial"]}
    if value == "Simple weapons":
        return {"categories": ["simple"]}
    m = re.fullmatch(r"Simple weapons and Martial weapons that have the (.+) property", value)
    if m:
        return {
            "categories": ["simple"],
            "martial_with_property": [snake(p) for p in names_list(m.group(1))],
        }
    fail(f"weapons '{value}'")


def skills(value):
    m = re.fullmatch(r"Choose any (\d) skills .*", value)
    if m:
        return {"choose": int(m.group(1)), "from": "any"}
    m = re.fullmatch(r"Choose (\d): (.+)", value)
    if not m:
        fail(f"skills '{value}'")
    return {"choose": int(m.group(1)), "from": [snake(s) for s in names_list(m.group(2))]}


def features(page, heading):
    out = {}
    for level, name in re.findall(rf"^{heading} Level (\d+): (.+?)\s*$", page, re.M):
        if int(level) <= TOP_LEVEL:
            out.setdefault(level, []).append(name)
    return out


def class_table(page, cls):
    tables = re.findall(r"<table>.*?</table>", page, re.S)
    table = rows(tables[1])
    head = table[0]
    body = table[1:]
    columns = []
    for h in head:
        if "Spell Slots per Spell Level" in h:
            sub = body.pop(0)
            columns += [f"Spell Slots {n}" for n in sub if n]
        else:
            columns.append(h)
    levels = []
    for row in body[:TOP_LEVEL]:
        row = row[: len(columns)]
        if len(row) != len(columns):
            fail(f"{cls}: a row of {len(row)} cells under {len(columns)} columns")
        cells = dict(zip(columns, row))
        level = int(cells.pop("Level"))
        bonus = int(cells.pop("Proficiency Bonus"))
        cells.pop("Class Features")
        # Only slots a level 4 character can have: levels 1 and 2
        for key in [k for k in cells if k.startswith("Spell Slots ") and int(k.split()[-1]) > 2]:
            if cells[key] not in ("—", ""):
                fail(f"{cls}: a level {level} slot of level {key}")
            del cells[key]
        levels.append({"level": level, "proficiency_bonus": bonus, "columns": cells})
    if [l["level"] for l in levels] != list(range(1, TOP_LEVEL + 1)):
        fail(f"{cls}: levels {[l['level'] for l in levels]}")
    return levels


def classes(folder):
    out = []
    for cls in CLASSES:
        page = open(os.path.join(folder, f"{cls}.md"), encoding="utf-8").read()
        sub_files = [
            f for f in os.listdir(folder)
            if f.startswith(cls + "-") and not f.endswith("-spell-list.md")
        ]
        if len(sub_files) != 1:
            fail(f"{cls}: subclass pages {sub_files}")
        sub_page = open(os.path.join(folder, sub_files[0]), encoding="utf-8").read()
        sub_title = re.search(r'^title: "(.+?)"', sub_page, re.M).group(1)
        sub_name = sub_title.split(": ", 1)[1]
        levels = class_table(page, cls)
        named = features(page, "###")
        for row in levels:
            row["features"] = named.get(str(row["level"]), [])
        weapon = weapons(trait(page, "Weapon Proficiencies"))
        out.append({
            "id": cls,
            "name": cls.capitalize(),
            "hit_die": int(re.fullmatch(r"D(\d+) per \w+ level", trait(page, "Hit Point Die")).group(1)),
            "saving_throws": [snake(a) for a in names_list(trait(page, "Saving Throw Proficiencies"))],
            "armor_training": armor(trait(page, "Armor Training")),
            "weapon_proficiencies": weapon,
            "skills": skills(trait(page, "Skill Proficiencies")),
            "levels": levels,
            "subclass": {
                "id": snake(sub_name),
                "name": sub_name,
                "features": features(sub_page, "##"),
            },
        })
    return {
        "_comment": "Numbers and names only, from the SRD 5.2.1 class pages (CC-BY-4.0, see ATTRIBUTION.md) via the project wiki's SRD export, written by gen_trade_seed.py. Levels 1 to 4, and the subclass's features of those levels. No rules text.",
        "source": "srd-5.2.1",
        "classes": out,
    }


SAVE = re.compile(r"\b(" + "|".join(a.capitalize() for a in ABILITIES) + r") saving throw")
DICE = re.compile(r"\b(\d+d\d+)\b")


def base_text(spell):
    body = spell["text"]
    # Drop the header lines and the higher-level and cantrip-upgrade paragraphs
    body = re.split(r"\n_(?:Using a Higher-Level Spell Slot|Cantrip Upgrade)\._", body)[0]
    return "\n".join(l for l in body.split("\n") if not l.startswith(("_Level", "_", "**")))


def casting_time(value):
    first = value.split(",")[0].strip().removesuffix(" or Ritual")
    if first in ("Action", "Bonus Action", "Reaction") or re.fullmatch(r"\d+ (minute|minutes|hour|hours)", first):
        return first
    fail(f"casting time '{value}'")


def spells(path):
    data = json.load(open(path, encoding="utf-8"))
    out = []
    for spell in sorted(data["items"], key=lambda s: s["name"]):
        if spell["level"] > 2:
            continue
        body = base_text(spell)
        saves = sorted({m.lower() for m in SAVE.findall(body)})
        out.append({
            "id": snake(spell["name"]),
            "name": spell["name"],
            "level": spell["level"],
            "school": spell["school"].lower(),
            "classes": sorted(c.lower() for c in spell["classes"]),
            "casting_time": casting_time(spell["casting_time"]),
            "range": spell["range"],
            "duration": spell["duration"],
            "concentration": spell["concentration"],
            "ritual": spell["ritual"],
            "saving_throws": saves,
            "dice": DICE.findall(body),
        })
    if len(out) != 141:
        fail(f"{len(out)} spells of levels 0 to 2, not 141")
    return {
        "_comment": "Numbers and names only, from the SRD 5.2.1 spell descriptions of levels 0 to 2 (CC-BY-4.0, see ATTRIBUTION.md) via the project wiki's SRD export, written by gen_trade_seed.py. `saving_throws` and `dice` are read from the base-level text. No rules text.",
        "source": "srd-5.2.1",
        "spells": out,
    }


def main():
    if len(sys.argv) != 3 or sys.argv[1] not in ("classes", "spells"):
        sys.exit(__doc__)
    document = classes(sys.argv[2]) if sys.argv[1] == "classes" else spells(sys.argv[2])
    json.dump(document, sys.stdout, indent=4, ensure_ascii=False)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
