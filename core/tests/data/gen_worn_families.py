"""Writes the worn weapons and armor into `assets/registries/items/worn/`.

Usage (standard library only, isolated mode), from the fork's root:

    python3 -I core/tests/data/gen_worn_families.py

Corrosion takes a step at a time from a nonmagical weapon or suit of armor (SRD
5.2.1, the Gray Ooze and the Rust Monster): -1 to the weapon's attack rolls,
which is destroyed at -5; -1 to the armor's Armor Class, which is destroyed when
it offers 10. Core knows an item by its kind, so each step is an item of its own:
`longsword_worn_2` is a Longsword at -2.

The bases are the weapons and armor of core's equipment seed
(`srd-5.2.1-equipment.json`), with the numbers of their own registry files. A
worn one restates its base's numbers, names it under `item.base` and its steps
under `item.worn`; armor states the Armor Class it has left. A weapon has four
steps, armor as many as leave it an AC above 10: Leather and Padded Armor (AC 11)
have none, and the first step destroys them (`core/src/systems/wear.rs`). A
Shield doesn't wear: it has no Armor Class of its own.

`worn_gear.rs` fails when a worn one no longer agrees with its base: run this
again after a base changes.
"""

import json
import re
from pathlib import Path

ROOT = Path.cwd()
ITEMS = ROOT / "assets/registries/items"
OUT = ITEMS / "worn"
SEED = ROOT / "core/tests/data/srd-5.2.1-equipment.json"

WEAPON_STEPS = 4
DESTROYED_AT_AC = 10


def item_id(name):
    """A seed name as core's id, as the equipment seed test makes it."""
    words = name.split(", ")
    name = " ".join(reversed(words)).lower().replace("'", "")
    return re.sub(r"[^a-z0-9]+", "_", name).strip("_")


def worn(stem, step, told):
    base = json.loads((ITEMS / f"{stem}.json").read_text(encoding="utf-8"))
    base.pop("_comment", None)
    own = base["item"]
    name = own["name"]
    own["base"] = own["id"]
    own["worn"] = step
    own["id"] = f"{own['id']}_worn_{step}"
    own["name"] = f"Worn {name}"
    own["description"] = f"{name}, eaten away: {told} until it is mended."
    comment = (
        f"SRD 5.2.1 (CC-BY-4.0): {name} after corrosion took {step} from it. Written by "
        "core/tests/data/gen_worn_families.py; edit the script, not this file."
    )
    return {"_comment": comment, **base}


def families():
    seed = json.loads(SEED.read_text(encoding="utf-8"))
    out = {}
    for row in seed["weapons"]:
        stem = item_id(row["name"])
        for step in range(1, WEAPON_STEPS + 1):
            told = f"-{step} to attack rolls made with it"
            out[f"{stem}_worn_{step}"] = worn(stem, step, told)
    for row in seed["armor"]:
        if row["category"] == "shield":
            continue
        stem = item_id(row["name"])
        for step in range(1, row["armor_class"] - DESTROYED_AT_AC):
            data = worn(stem, step, f"its Armor Class is {step} lower")
            data["armor_class"] -= step
            out[f"{stem}_worn_{step}"] = data
    return out


def main():
    OUT.mkdir(exist_ok=True)
    for old in OUT.glob("*.json"):
        old.unlink()
    for worn_id, data in sorted(families().items()):
        (OUT / f"{worn_id}.json").write_text(
            json.dumps(data, indent=4, ensure_ascii=False) + "\n", encoding="utf-8"
        )


if __name__ == "__main__":
    main()
