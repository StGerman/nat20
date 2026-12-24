"""Writes the Spell Scroll family into `assets/registries/items/scrolls/`.

Usage (standard library only, isolated mode), from the fork's root:

    python3 -I core/tests/data/gen_spell_scrolls.py

A Spell Scroll bears one spell (SRD 5.2.1, Magic Items, Spell Scroll). Core
holds one scroll for each spell in `assets/registries/spells/` of a level the
family covers here, the cantrips and the level 1 spells, except the spells in
`NOT_A_SPELL`, which are steps of another spell. A scroll is a plain item whose
one `spells` entry casts its spell at the spell's own level with the scroll's
save DC and attack bonus (13 and +5 for a cantrip or a level 1 spell), only for
a creature that has the spell on a class's spell list, and is used up by the
cast. Its cost and weight are the SRD's Adventuring Gear row (Spell Scroll
(Cantrip) 30 GP, Spell Scroll (Level 1) 50 GP; no weight), and it is Common.

`srd_magic_item_seed.rs` fails when a spell of these levels has no scroll or a
scroll no longer agrees with this script: run it again after a spell is added.
"""

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SPELLS = ROOT / "assets/registries/spells"
OUT = ROOT / "assets/registries/items/scrolls"

# Spell files that are a step of another spell, not a spell a scroll can bear
NOT_A_SPELL = {"nat20_core::spell.hex_reapply"}

# Level: (cost, save DC, attack bonus), from the SRD's Spell Scroll table and
# Adventuring Gear
LEVELS = {
    0: ("30 GP", 13, 5),
    1: ("50 GP", 13, 5),
}

LEVEL_WORDS = {0: "a cantrip", 1: "a level 1 spell"}

COMMENT = (
    "SRD 5.2.1 (CC-BY-4.0), Magic Items, Spell Scroll; Equipment, Adventuring "
    "Gear (cost, weight). Written by core/tests/data/gen_spell_scrolls.py from "
    "the spell registry: run it again after a spell is added."
)


def spell_name(spell_id):
    return spell_id.split(".", 1)[1].replace("_", " ").title()


def scroll(spell):
    level = spell["base_level"]
    cost, save_dc, attack_bonus = LEVELS[level]
    name = spell_name(spell["id"])
    key = spell["id"].split(".", 1)[1]
    return key, {
        "_comment": COMMENT,
        "id": f"nat20_core::item.spell_scroll_{key}",
        "name": f"Spell Scroll ({name})",
        "description": (
            f"A sheet of fine paper bearing the words of {name}, {LEVEL_WORDS[level]}, "
            "in a mystical cipher. A creature that has the spell on its spell list can "
            "read it to cast the spell, and the scroll crumbles to dust; to anyone "
            "else it is unintelligible."
        ),
        "weight": "0 oz",
        "value": cost,
        "rarity": "common",
        "spells": [
            {
                "spell": spell["id"],
                "level": level,
                "save_dc": save_dc,
                "attack_bonus": attack_bonus,
                "spell_list_only": True,
                "used_up": True,
            }
        ],
    }


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    wanted = {}
    for path in sorted(SPELLS.glob("*.json")):
        spell = json.loads(path.read_text())
        if spell["id"] in NOT_A_SPELL or spell["base_level"] not in LEVELS:
            continue
        key, data = scroll(spell)
        wanted[f"spell_scroll_{key}.json"] = data
    for stale in OUT.glob("*.json"):
        if stale.name not in wanted:
            stale.unlink()
    for name, data in wanted.items():
        (OUT / name).write_text(json.dumps(data, indent=4, ensure_ascii=False) + "\n")
    print(f"{len(wanted)} scrolls in {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
