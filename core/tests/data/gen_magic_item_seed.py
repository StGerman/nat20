"""Builds `srd-5.2.1-magic-items.json`, the SRD side of core's magic-item tests.

Usage (standard library only, isolated mode):

    python3 -I core/tests/data/gen_magic_item_seed.py <wiki srd-5.2.1-magic-items.json> \
        > core/tests/data/srd-5.2.1-magic-items.json

The input is the project wiki's SRD 5.2.1 Magic Items data (CC-BY-4.0), one
record per magic item with its type line and text. The seed keeps every Common
and Uncommon item, the levels 1 to 4 a hero plays: for a family whose rarity
grows with its bonus (+1, +2 or +3) only its Uncommon member, and for an item
whose rarity varies each Common or Uncommon kind, from its table (Potions of
Healing, Spell Scroll) or its headed paragraphs (Feather Token, Figurine of
Wondrous Power).

It takes only names and numbers, never rules text: the type line, the rarity,
whether the item needs attunement and by whom, how many charges it has, what
it regains at dawn, and the d20 roll on spending its last charge. Each item that
waits on another milestone box carries `held` with that box's name (Things
scope §3, 2026-12-24); `held` changes only in a PR of its own. A field this
script cannot read stops it.
"""

import json
import re
import sys

RARITIES = ("Common", "Uncommon")

# The 23 items that land with another box's rule (Things scope §3)
HELD = {
    "Boots of Striding and Springing": "jump and climb",
    "Gloves of Swimming and Climbing": "jump and climb",
    "Potion of Climbing": "jump and climb",
    "Ring of Jumping": "jump and climb",
    "Slippers of Spider Climbing": "jump and climb",
    "Bag of Tricks": "Summons",
    "Elemental Gem": "Summons",
    "Pipes of the Sewers": "Summons",
    "Staff of the Python": "Summons",
    "Cloak of the Manta Ray": "Water",
    "Ring of Swimming": "Water",
    "Ring of Water Walking": "Water",
    "Trident of Fish Command": "Water",
    "Eversmoking Bottle": "Wings (zones)",
    "Wand of Web": "Wings (zones)",
    "Wind Fan": "Wings (zones)",
    "Broom of Flying": "Wings (flight)",
    "Winged Boots": "Wings (flight)",
    "Dust of Disappearance": "Invisible",
    "Helm of Telepathy": "the Godmother (forced action)",
    "Potion of Growth": "size change",
    "Deck of Illusions": "illusion",
    "Robe of Useful Items": "create item",
    # Rows of a Rarity Varies item the scope's recount did not count
    "Feather Token (Anchor)": "Water",
    "Feather Token (Fan)": "Water",
    "Figurine of Wondrous Power (Silver Raven)": "Summons",
}


def table_rows(text):
    """The body rows of the item's first table, as lists of cell texts."""
    body = text.split("<tbody>", 1)[1].split("</tbody>", 1)[0]
    return [
        [" ".join(cell.split()) for cell in re.findall(r"<td>(.*?)</td>", row, re.S)]
        for row in re.findall(r"<tr>(.*?)</tr>", body, re.S)
    ]


def charges(text):
    found = re.findall(r"(?:has|have) (\d+) charges", text)
    if len(set(found)) > 1:
        sys.exit(f"two charge counts in: {text[:80]}")
    return int(found[0]) if found else None


def regains(text):
    found = re.search(r"regains? (\d+d\d+(?: \+ \d+)?|all) expended charges daily at dawn", text)
    return found.group(1) if found else None


def last_charge(text):
    found = re.search(r"last charge, roll 1d20\.\s*On a (\d+)", text)
    return int(found.group(1)) if found else None


def attunement(record):
    if not record["attunement"]:
        return False
    found = re.search(r"\(Requires Attunement( by [^)]+)?\)", record["line"])
    if not found:
        sys.exit(f"{record['name']}: attunement with no line")
    return found.group(1)[1:] if found.group(1) else True


def row(record, name, rarity, text=None):
    text = text or record["text"]
    entry = {
        "name": name,
        "type": record["item_type"],
        "rarity": rarity.lower(),
        "attunement": attunement(record),
        "charges": charges(text),
        "regains_at_dawn": regains(text),
        "last_charge_destroyed_on": last_charge(text),
    }
    if name in HELD:
        entry["held"] = HELD[name]
    return entry


def varied(record):
    """The (name, rarity, text) kinds of a Rarity Varies item: its headed
    paragraphs, each with its own text, or else the rows of its table."""
    text = record["text"]
    heads = list(re.finditer(r"(?:\*\*|_)([^*_]{2,40}?) \(([A-Za-z ]+)\)\.(?:\*\*|_)", text))
    if heads:
        ends = [head.start() for head in heads[1:]] + [len(text)]
        return [
            (f"{record['name']} ({head.group(1)})", head.group(2), text[head.end() : end])
            for head, end in zip(heads, ends)
        ]
    if record["name"] == "Spell Scroll":
        return [
            (
                "Spell Scroll (Cantrip)" if cells[0] == "Cantrip" else f"Spell Scroll (Level {cells[0]})",
                cells[1],
                text,
            )
            for cells in table_rows(text)
        ]
    columns = re.findall(r"<th>(.*?)</th>", text.split("<tbody>", 1)[0])
    if "Rarity" not in columns:
        sys.exit(f"{record['name']}: no kinds with a rarity")
    rarity_at = columns.index("Rarity")
    return [(cells[0], cells[rarity_at], text) for cells in table_rows(text)]


def rows(records):
    out = []
    for record in records:
        rarity = record["rarity"]
        if rarity == ["Varies"]:
            for name, kind_rarity, kind_text in varied(record):
                if kind_rarity in RARITIES:
                    out.append(row(record, name, kind_rarity, kind_text))
            continue
        lowest = [r for r in rarity if r in RARITIES]
        if lowest:
            out.append(row(record, record["name"], lowest[0]))
    names = [entry["name"] for entry in out]
    missing = sorted(set(HELD) - set(names))
    if missing:
        sys.exit(f"held items not in the SRD rows: {missing}")
    return sorted(out, key=lambda entry: entry["name"])


def main():
    with open(sys.argv[1], encoding="utf-8") as source:
        records = json.load(source)["items"]
    seed = {
        "source": "System Reference Document 5.2.1, Magic Items (CC-BY-4.0); see ATTRIBUTION.md",
        "rarities": [r.lower() for r in RARITIES],
        "items": rows(records),
    }
    json.dump(seed, sys.stdout, indent=2, ensure_ascii=False)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
