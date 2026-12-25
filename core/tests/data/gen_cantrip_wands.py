"""Writes the A5E Cantrip Wand family into `assets/registries/items/a5e/`.

Usage (standard library only, isolated mode), from the fork's root:

    python3 -I core/tests/data/gen_cantrip_wands.py

A Cantrip Wand (A5E System Reference Document, CC-BY-4.0, see NOTICE.md;
Enchanted Items) holds one cantrip, which its holder can cast as if they knew
it, as long as it is on their spell list, and is known by its cantrip's name.
Core holds one wand for each cantrip in `assets/registries/spells/`, except a
step of another cantrip (`NOT_A_CANTRIP`): a plain item whose one `spells` entry casts the cantrip at will (no charges) for a
creature with the cantrip on a class's spell list. A wand works while held: core
has no hand for it, so it works carried. It costs the A5ESRD's 500 GP; its
weight, 1 lb, is ours. Using it as a spellcasting focus is not in core.

`a5e_magic_item_seed.rs` fails when a cantrip has no wand or a wand no longer
agrees with this script: run it again after a cantrip is added.
"""

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SPELLS = ROOT / "assets/registries/spells"
OUT = ROOT / "assets/registries/items/a5e"

# Spell files that are a step of another cantrip, not one a wand can hold
NOT_A_CANTRIP = {"nat20_core::spell.produce_flame_hurl"}

COMMENT = (
    "A5E System Reference Document (CC-BY-4.0, see NOTICE.md), Enchanted Items: "
    "Cantrip Wand. Written by core/tests/data/gen_cantrip_wands.py from the spell "
    "registry: run it again after a cantrip is added."
)


def spell_name(spell_id):
    return spell_id.split(".", 1)[1].replace("_", " ").title()


def wand(spell):
    name = spell_name(spell["id"])
    key = spell["id"].split(".", 1)[1]
    return key, {
        "_comment": COMMENT,
        "id": f"nat20_core::item.cantrip_wand_{key}",
        "name": f"Cantrip Wand ({name})",
        "description": (
            f"A wand imbued with the cantrip {name}, and known by its name. A "
            "creature that has the cantrip on its spell list can cast it from the "
            "wand as if it knew it."
        ),
        "weight": "1 lb",
        "value": "500 GP",
        "rarity": "uncommon",
        "spells": [
            {
                "spell": spell["id"],
                "level": 0,
                "spell_list_only": True,
            }
        ],
    }


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for old in OUT.glob("cantrip_wand_*.json"):
        old.unlink()
    for path in sorted(SPELLS.glob("*.json")):
        spell = json.loads(path.read_text())
        if spell.get("base_level") != 0 or spell["id"] in NOT_A_CANTRIP:
            continue
        key, data = wand(spell)
        (OUT / f"cantrip_wand_{key}.json").write_text(
            json.dumps(data, indent=4, ensure_ascii=False) + "\n"
        )


if __name__ == "__main__":
    main()
