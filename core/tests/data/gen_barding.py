"""Writes the barding, armor for animals, into `assets/registries/items/barding/`.

Usage (standard library only, isolated mode), from the fork's root:

    python3 -I core/tests/data/gen_barding.py

"Barding is armor built for an animal. When purchasing barding, refer to Table:
Armor but multiply the cost of the armor by 4 and the weight by 2" (A5E System
Reference Document by EN Publishing, CC-BY-4.0). One for each suit of core's
equipment seed (`srd-5.2.1-equipment.json`), with the numbers of its own registry
file. Corrosion leaves barding alone: it has no worn versions.

`a5e_equipment_seed.rs` fails when a barding no longer agrees with its armor: run
this again after a suit changes.
"""

import json
import re
from pathlib import Path

ROOT = Path.cwd()
ITEMS = ROOT / "assets/registries/items"
OUT = ITEMS / "barding"
SEED = ROOT / "core/tests/data/srd-5.2.1-equipment.json"


def item_id(name):
    """A seed name as core's id, as the equipment seed test makes it."""
    return re.sub(r"[^a-z0-9]+", "_", name.lower().replace("'", "")).strip("_")


def times(amount, factor):
    number, unit = amount.split(" ", 1)
    return f"{int(number) * factor} {unit}"


def barding(stem):
    suit = json.loads((ITEMS / f"{stem}.json").read_text(encoding="utf-8"))
    suit.pop("_comment", None)
    own = suit.pop("item")
    name = own["name"]
    item = {
        "id": f"nat20_core::item.barding_{stem}",
        "name": f"Barding ({name})",
        "description": f"{name} cut for a mount.",
        "weight": times(own["weight"], 2),
        "value": times(own["value"], 4),
        "rarity": "common",
    }
    comment = (
        "A5E System Reference Document (CC-BY-4.0, see NOTICE.md), Equipment, Mounts and "
        f"Vehicles: Barding, made from {name} (SRD 5.2.1, CC-BY-4.0). Written by "
        "core/tests/data/gen_barding.py; edit the script, not this file."
    )
    return {"_comment": comment, "item": item, **suit, "barding": True}


def main():
    seed = json.loads(SEED.read_text(encoding="utf-8"))
    OUT.mkdir(exist_ok=True)
    for old in OUT.glob("*.json"):
        old.unlink()
    for row in seed["armor"]:
        if row["category"] == "shield":
            continue
        stem = item_id(row["name"])
        (OUT / f"barding_{stem}.json").write_text(
            json.dumps(barding(stem), indent=4, ensure_ascii=False) + "\n",
            encoding="utf-8",
        )


if __name__ == "__main__":
    main()
