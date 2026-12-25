"""Writes the members of the magic-item families into `assets/registries/items/magic/`.

Usage (standard library only, isolated mode), from the fork's root:

    python3 -I core/tests/data/gen_magic_families.py

A family is one magic item made from any of several base items (SRD 5.2.1,
Magic Items): "Weapon, +1, +2, or +3" is made from any Simple or Martial weapon,
"Armor (Any Medium or Heavy, Except Hide Armor)" from those suits. Its members
here are the Uncommon ones a hero of levels 1 to 4 meets: the +1 weapon, the +1
shield, a piece of +1 ammunition, Adamantine and Mithral Armor, and the Weapon of
Warning.

The bases come from core's equipment seed (`srd-5.2.1-equipment.json`) and
their own registry files. A member restates its base's numbers as they are and
names it under `item.base`; it changes only what the magic changes:

- +1 weapon: `Enchantment +1` among its properties;
- +1 shield: its Armor Class bonus one higher;
- +1 ammunition: one piece of the base's bundle, its cost the bundle's divided
  by the count, rounded down to a copper piece, and its weight the bundle's
  divided by the count, rounded up to a whole ounce (core weighs in whole
  numbers); the +1 to the shot waits for ammunition to be spent (arrows are not
  counted, Stas 2026-12-24);
- Adamantine Armor: the effect that makes a Critical Hit against the wearer a
  normal hit;
- Mithral Armor: no Disadvantage on Stealth (core has no Strength requirement
  to drop);
- Weapon of Warning: attunement by anyone, and the effect that gives its
  wielder and allies within 30 feet Advantage on Initiative.

Every member is Uncommon and its value is an Uncommon item's, 400 GP, plus its
base's cost (SRD 5.2.1, Magic Item Rarity). `srd_magic_item_seed.rs` fails when
a base has no member or a member no longer agrees with its base: run this again
after a base changes.
"""

import json
import math
import re
from fractions import Fraction
from pathlib import Path

ROOT = Path.cwd()
ITEMS = ROOT / "assets/registries/items"
OUT = ITEMS / "magic"
SEED = ROOT / "core/tests/data/srd-5.2.1-equipment.json"

UNCOMMON_CP = 400 * 100
STEALTH = "nat20_core::effect.item.armor_stealth_disadvantage"
ADAMANTINE = "nat20_core::effect.item.adamantine_armor"
WARNING = "nat20_core::effect.item.weapon_of_warning"

# One piece of a bundle, by its seed name
PIECES = {
    "Arrows": "Arrow",
    "Bolts": "Bolt",
    "Bullets, Firearm": "Firearm Bullet",
    "Bullets, Sling": "Sling Bullet",
    "Needles": "Needle",
}


def item_id(name):
    """A seed name as core's id, as the equipment seed test makes it."""
    words = name.split(", ")
    name = " ".join(reversed(words)).lower().replace("'", "")
    return re.sub(r"[^a-z0-9]+", "_", name).strip("_")


def base_file(name):
    path = ITEMS / f"{item_id(name)}.json"
    return json.loads(path.read_text(encoding="utf-8"))


def block(data):
    return data.get("item", data)


def value(cp):
    """Copper pieces as core's value, gold first."""
    gp, rest = divmod(cp, 100)
    sp, cp = divmod(rest, 10)
    parts = [f"{n} {coin}" for n, coin in ((gp, "GP"), (sp, "SP"), (cp, "CP")) if n]
    return ", ".join(parts)


def member(base_name, base, member_id, name, description, cost_cp):
    data = json.loads(json.dumps(base))
    data.pop("_comment", None)
    own = block(data)
    base_id = own["id"]
    own["id"] = f"nat20_core::item.{member_id}"
    own["name"] = name
    own["description"] = description
    own["value"] = value(UNCOMMON_CP + cost_cp)
    own["rarity"] = "uncommon"
    own["base"] = base_id
    data["_comment"] = (
        f"SRD 5.2.1 (CC-BY-4.0), Magic Items, made from {base_name}. Written by "
        "core/tests/data/gen_magic_families.py; edit the script, not this file."
    )
    return {"_comment": data.pop("_comment"), **data}


def families():
    seed = json.loads(SEED.read_text(encoding="utf-8"))
    out = {}
    for row in seed["weapons"]:
        base = base_file(row["name"])
        stem = item_id(row["name"])
        data = member(
            row["name"],
            base,
            f"{stem}_plus_1",
            f"+1 {row['name']}",
            f"A magic {row['name'].lower()}: +1 to attack rolls and damage rolls made with it.",
            row["cost_cp"],
        )
        data["properties"] = sorted(set(data["properties"]) | {"Enchantment +1"})
        out[f"{stem}_plus_1"] = data
        data = member(
            row["name"],
            base,
            f"{stem}_of_warning",
            f"{row['name']} of Warning",
            f"A {row['name'].lower()} that keeps watch: while it is in your hand and you are attuned to it, you and your allies near you are never caught slow when a fight begins.",
            row["cost_cp"],
        )
        block(data)["attunement"] = "any"
        data["effects"] = data.get("effects", []) + [WARNING]
        out[f"{stem}_of_warning"] = data
    for row in seed["armor"]:
        stem = item_id(row["name"])
        if row["category"] == "shield":
            data = member(
                row["name"],
                base_file(row["name"]),
                f"{stem}_plus_1",
                "+1 Shield",
                "A magic shield: +1 to Armor Class on top of the shield's own bonus.",
                row["cost_cp"],
            )
            data["armor_class_bonus"] += 1
            out[f"{stem}_plus_1"] = data
            continue
        if row["category"] not in ("medium", "heavy") or row["name"] == "Hide Armor":
            continue
        suit = row["name"].removesuffix(" Armor")
        data = member(
            row["name"],
            base_file(row["name"]),
            f"adamantine_{stem}",
            f"Adamantine {suit}",
            f"{row['name']} reinforced with adamantine: any Critical Hit against the wearer becomes a normal hit.",
            row["cost_cp"],
        )
        data["effects"] = data["effects"] + [ADAMANTINE]
        out[f"adamantine_{stem}"] = data
        data = member(
            row["name"],
            base_file(row["name"]),
            f"mithral_{stem}",
            f"Mithral {suit}",
            f"{row['name']} of mithral, light and flexible: it imposes no Disadvantage on Stealth.",
            row["cost_cp"],
        )
        data["effects"] = [effect for effect in data["effects"] if effect != STEALTH]
        out[f"mithral_{stem}"] = data
    for row in seed["ammunition"]:
        piece = PIECES[row["name"]]
        stem = re.sub(r"[^a-z0-9]+", "_", piece.lower())
        data = member(
            row["name"],
            base_file(row["name"]),
            f"{stem}_plus_1",
            f"+1 {piece}",
            f"A magic {piece.lower()}: +1 to the attack roll and damage roll of the shot made with it.",
            int(Fraction(row["cost_cp"], row["amount"])),
        )
        block(data)["weight"] = f"{math.ceil(Fraction(row['weight_oz'], row['amount']))} oz"
        out[f"{stem}_plus_1"] = data
    return out


def main():
    OUT.mkdir(exist_ok=True)
    for old in OUT.glob("*.json"):
        old.unlink()
    for member_id, data in sorted(families().items()):
        (OUT / f"{member_id}.json").write_text(
            json.dumps(data, indent=4, ensure_ascii=False) + "\n", encoding="utf-8"
        )


if __name__ == "__main__":
    main()
