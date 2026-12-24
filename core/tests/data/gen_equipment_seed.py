"""Builds `srd-5.2.1-equipment.json`, the SRD side of core's equipment tests.

Usage (standard library only, isolated mode):

    python3 -I core/tests/data/gen_equipment_seed.py <wiki equipment folder> \
        [<5e-bits srd-5.2/equipment.json>] > core/tests/data/srd-5.2.1-equipment.json

The first input is the project wiki's SRD 5.2.1 Equipment pages (CC-BY-4.0):
`weapons.md`, `armor.md`, `adventuring-gear.md` and `tools.md`. The seed takes
only names, numbers and the contents of packs from their tables and entries,
never rules text. Weights are in ounces and costs in copper pieces, so that
every SRD number is a whole one ("1/4 lb." is 4 oz, "1½ lb." is 24 oz).

The optional second input is 5e-bits' SRD 5.2 equipment, read once as a
cross-check and never as a source: each name whose cost or weight differs is
listed on stderr, for a person to read on the official page. Nothing is
guessed: a field this script cannot parse stops it.
"""

import html.parser
import json
import re
import sys
from fractions import Fraction
from pathlib import Path


class Tables(html.parser.HTMLParser):
    """Every <table> of a page as rows of cell texts; a heading row is one cell."""

    def __init__(self):
        super().__init__()
        self.tables, self.row, self.cell = [], None, None

    def handle_starttag(self, tag, attrs):
        if tag == "table":
            self.tables.append([])
        elif tag == "tr":
            self.row = []
        elif tag in ("td", "th"):
            self.cell = ""

    def handle_endtag(self, tag):
        if tag in ("td", "th") and self.cell is not None:
            self.row.append(" ".join(self.cell.split()))
            self.cell = None
        elif tag == "tr" and self.row is not None:
            self.tables[-1].append(self.row)
            self.row = None

    def handle_data(self, data):
        if self.cell is not None:
            self.cell += data


def tables(page):
    parser = Tables()
    parser.feed(page)
    return parser.tables


def table_after(page, title):
    """The first table after the bold line `**<title>**`."""
    start = page.index(f"**{title}**")
    return tables(page[start:])[0]


def ounces(text):
    # "5 lb. (full)": a Waterskin's weight with its water.
    text = re.sub(r"\s*\(full\)$", "", text.strip()).rstrip(".")
    if text in ("—", "-", ""):
        return 0
    match = re.fullmatch(r"(\d+)?\s*(½|1/4|1/2)?\s*lb", text)
    if not match or not (match.group(1) or match.group(2)):
        raise ValueError(f"weight {text!r}")
    pounds = Fraction(int(match.group(1) or 0))
    pounds += {"½": Fraction(1, 2), "1/2": Fraction(1, 2), "1/4": Fraction(1, 4), None: 0}[
        match.group(2)
    ]
    value = pounds * 16
    assert value.denominator == 1, text
    return int(value)


COPPER = {"CP": 1, "SP": 10, "EP": 50, "GP": 100, "PP": 1000}


def copper(text):
    match = re.fullmatch(r"([\d,]+) (CP|SP|EP|GP|PP)", text.strip())
    if not match:
        raise ValueError(f"cost {text!r}")
    return int(match.group(1).replace(",", "")) * COPPER[match.group(2)]


def weapons(page):
    rows, group = [], None
    for row in tables(page)[0][1:]:
        if len(row) == 1:
            group = row[0]
            continue
        name, damage, properties, mastery, weight, cost = row
        dice, damage_type = damage.split(" ")
        category, kind = group.split(" ")[:2]
        props = [] if properties == "—" else [p.strip() for p in re.split(r",\s*(?![^()]*\))", properties)]
        rows.append({
            "name": name,
            "category": category.lower(),
            "kind": kind.lower(),
            "damage": [dice, damage_type.lower()],
            "properties": props,
            "mastery": mastery,
            "weight_oz": ounces(weight),
            "cost_cp": copper(cost),
        })
    return rows


def armor(page):
    rows, group = [], None
    for row in table_after(page, "Armor")[1:]:
        if len(row) == 1:
            group = row[0].split(" ")[0].lower()
            continue
        name, ac, strength, stealth, weight, cost = row
        entry = {"name": name, "category": group, "weight_oz": ounces(weight), "cost_cp": copper(cost)}
        if group == "shield":
            entry["armor_class_bonus"] = int(ac.lstrip("+"))
        else:
            match = re.fullmatch(r"(\d+)( \+ Dex modifier)?( \(max (\d+)\))?", ac)
            entry["armor_class"] = int(match.group(1))
            entry["dexterity"] = (
                "none" if not match.group(2) else int(match.group(4)) if match.group(3) else "unlimited"
            )
            entry["strength"] = None if strength == "—" else int(strength.removeprefix("Str "))
            entry["stealth_disadvantage"] = stealth == "Disadvantage"
        rows.append(entry)
    return rows


# "10 days of Rations", "7 flasks of Oil", "5 sheets of Paper", "2 Map or Scroll Cases".
COUNTED = re.compile(r"(\d+) (?:days of |flasks of |sheets of )?(.+)")
PLURALS = {
    "Candles": "Candle", "Torches": "Torch", "Costumes": "Costume", "Ink Pens": "Ink Pen",
    "Map or Scroll Cases": "Case, Map or Scroll",
}
# A pack names gear as it reads in a sentence; the table names it by its entry.
ENTRY_NAMES = {
    "Hooded Lantern": "Lantern, Hooded", "Bullseye Lantern": "Lantern, Bullseye",
    "Fine Clothes": "Clothes, Fine", "Map or Scroll Case": "Case, Map or Scroll",
}


def gear(page):
    rows = []
    for name, weight, cost in table_after(page, "Adventuring Gear")[1:]:
        entry = {"name": name}
        if weight != "Varies":
            entry["weight_oz"] = ounces(weight)
        if cost != "Varies":
            entry["cost_cp"] = copper(cost)
        rows.append(entry)

    packs = []
    for match in re.finditer(r"### (.+?'s Pack) \(([\d,]+ GP)\)\n\n.+? contains the following items: (.+?)\.\n", page):
        contents = []
        for part in re.split(r",\s*(?:and\s+)?", match.group(3)):
            part = part.strip().removeprefix("and ")
            counted = COUNTED.fullmatch(part)
            count, item = (int(counted.group(1)), counted.group(2)) if counted else (1, part)
            item = PLURALS.get(item, item)
            contents.append([count, ENTRY_NAMES.get(item, item)])
        packs.append({"name": match.group(1), "cost_cp": copper(match.group(2)), "contents": contents})
    assert len(packs) == 7, [p["name"] for p in packs]

    ammunition = [
        {"name": t, "amount": int(n), "storage": s, "weight_oz": ounces(w), "cost_cp": copper(c)}
        for t, n, s, w, c in table_after(page, "Ammunition")[1:]
    ]

    focuses = []
    for title, kind in (("Arcane Focuses", "arcane"), ("Druidic Focuses", "druidic"), ("Holy Symbols", "holy")):
        for name, weight, cost in table_after(page, title)[1:]:
            note = re.search(r"\((.+)\)", name)
            focuses.append({
                "name": re.sub(r"\s*\(.+\)", "", name),
                "kind": kind,
                "note": note.group(1) if note else None,
                "weight_oz": ounces(weight),
                "cost_cp": copper(cost),
            })
    return rows, packs, ammunition, focuses


TOOL = re.compile(
    r"\*\*(?P<name>[^*]+?) \((?P<cost>[^)]+)\)\*\*\n+"
    r"\*\*Ability:\*\* (?P<ability>\w+) \*\*Weight:\*\* (?P<weight>[^\n]+)\n"
    r"\*\*Utilize:\*\* (?P<utilize>[^\n]+)\n"
    r"(?:\*\*Craft:\*\* (?P<craft>[^\n]+)\n)?"
    r"(?:\*\*Variants:\*\* (?P<variants>[^\n]+)\n)?"
)


def tools(page):
    rows = []
    artisans_end = page.index("### Other Tools")
    for match in TOOL.finditer(page):
        utilize = []
        for part in match["utilize"].split(", or "):
            use = re.fullmatch(r"(.+) \(DC (\d+)\)", part.strip())
            if not use:
                raise ValueError(f"{match['name']}: utilize {part!r}")
            utilize.append({"use": use.group(1), "dc": int(use.group(2))})
        entry = {
            "name": match["name"],
            "group": "artisans_tools" if match.start() < artisans_end else None,
            "ability": match["ability"].lower(),
            "utilize": utilize,
        }
        if match["variants"]:
            entry["group"] = {"Gaming Set": "gaming_set", "Musical Instrument": "musical_instrument"}[match["name"]]
            entry["variants"] = []
            for variant in re.split(r",\s*(?![^()]*\))", match["variants"]):
                vmatch = re.fullmatch(r"(.+?) \(([^,)]+)(?:, ([^)]+))?\)", variant.strip())
                weight = vmatch.group(3) or match["weight"]
                entry["variants"].append({
                    "name": vmatch.group(1)[0].upper() + vmatch.group(1)[1:],
                    "cost_cp": copper(vmatch.group(2)),
                    "weight_oz": ounces(weight),
                })
        else:
            entry["cost_cp"] = copper(match["cost"])
            entry["weight_oz"] = ounces(match["weight"])
        rows.append(entry)
    assert len(rows) == 25, len(rows)
    return rows


def cross_check(seed, bits_path):
    bits = {}
    for row in json.loads(Path(bits_path).read_text()):
        cost = row.get("cost") or {}
        unit = (cost.get("unit") or "").upper()
        bits[row["name"].lower()] = (
            cost.get("quantity", 0) * COPPER.get(unit, 0) if unit else None,
            round(row["weight"] * 16) if isinstance(row.get("weight"), (int, float)) else None,
        )
    rows = seed["weapons"] + seed["armor"] + seed["gear"] + seed["ammunition"]
    for tool in seed["tools"]:
        rows.extend(tool.get("variants", [tool]))
    for row in rows:
        other = bits.get(row["name"].lower())
        if other is None:
            continue
        cost, weight = other
        ours = (row.get("cost_cp"), row.get("weight_oz"))
        if cost is not None and ours[0] is not None and cost != ours[0]:
            print(f"5e-bits differs on cost: {row['name']}: {ours[0]} cp vs {cost} cp", file=sys.stderr)
        if weight is not None and ours[1] is not None and weight != ours[1]:
            print(f"5e-bits differs on weight: {row['name']}: {ours[1]} oz vs {weight} oz", file=sys.stderr)


def main():
    folder = Path(sys.argv[1])
    gear_rows, packs, ammunition, focuses = gear((folder / "adventuring-gear.md").read_text())
    seed = {
        "source": "System Reference Document 5.2.1, Equipment (CC-BY-4.0); see ATTRIBUTION.md",
        "units": {"weight_oz": "ounces", "cost_cp": "copper pieces"},
        "weapons": weapons((folder / "weapons.md").read_text()),
        "armor": armor((folder / "armor.md").read_text()),
        "gear": gear_rows,
        "packs": packs,
        "ammunition": ammunition,
        "focuses": focuses,
        "tools": tools((folder / "tools.md").read_text()),
    }
    names = {row["name"] for row in seed["gear"]}
    for pack in packs:
        for _, item in pack["contents"]:
            assert item in names, (pack["name"], item)
    if len(sys.argv) > 2:
        cross_check(seed, sys.argv[2])
    json.dump(seed, sys.stdout, indent=2, ensure_ascii=False)
    print()


if __name__ == "__main__":
    main()
