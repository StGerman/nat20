"""Writes the Spell Scroll family into `assets/registries/items/scrolls/`.

Usage (standard library only, isolated mode), from the fork's root:

    python3 -I core/tests/data/gen_spell_scrolls.py

A Spell Scroll bears one spell (SRD 5.2.1, Magic Items, Spell Scroll). Core
holds one scroll for each spell in `assets/registries/spells/` of a level the
family covers here, the cantrips and the spells of levels 1 to 3, except the spells in
`NOT_A_SPELL`, which are steps of another spell. A scroll is a plain item whose
one `spells` entry casts its spell at the spell's own level with the scroll's
save DC and attack bonus (the SRD's Spell Scroll table: 13 and +5 up to level 2,
15 and +7 at level 3), only for a creature that has the spell on a class's spell
list, and is used up by the cast; core makes the reading check for a spell above
what the reader can cast. A cantrip or level 1 scroll is Common and costs the
SRD's Adventuring Gear row (30 GP, 50 GP; no weight); a level 2 or 3 scroll is
Uncommon and is worth double its scribing cost (Magic Item Rarity, note; Scribing
Spell Scrolls: 100 GP and 150 GP), 200 GP and 300 GP.

`srd_magic_item_seed.rs` fails when a spell of these levels has no scroll or a
scroll no longer agrees with this script: run it again after a spell is added.
"""

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SPELLS = ROOT / "assets/registries/spells"
OUT = ROOT / "assets/registries/items/scrolls"

# Spell files that are a step of another spell, not a spell a scroll can bear
NOT_A_SPELL = {
    "nat20_core::spell.armor_of_shadows",
    "nat20_core::spell.chromatic_orb_leap",
    "nat20_core::spell.dragons_breath_acid",
    "nat20_core::spell.dragons_breath_cold",
    "nat20_core::spell.dragons_breath_fire",
    "nat20_core::spell.dragons_breath_lightning",
    "nat20_core::spell.dragons_breath_poison",
    "nat20_core::spell.find_steed_fell_glare",
    "nat20_core::spell.find_steed_fey_step",
    "nat20_core::spell.find_steed_healing_touch",
    "nat20_core::spell.flame_blade_strike",
    "nat20_core::spell.heat_metal_again",
    "nat20_core::spell.alter_self_change",
    "nat20_core::spell.detect_thoughts_probe",
    "nat20_core::spell.fiendish_vigor",
    "nat20_core::spell.hex_reapply",
    "nat20_core::spell.hunters_mark_move",
    "nat20_core::spell.produce_flame_hurl",
    "nat20_core::spell.flaming_sphere_roll",
    "nat20_core::spell.spiritual_weapon_strike",
}

# Level: (cost, save DC, attack bonus, rarity), from the SRD's Spell Scroll
# table, Adventuring Gear and Scribing Spell Scrolls
LEVELS = {
    0: ("30 GP", 13, 5, "common"),
    1: ("50 GP", 13, 5, "common"),
    2: ("200 GP", 13, 5, "uncommon"),
    3: ("300 GP", 15, 7, "uncommon"),
}

LEVEL_WORDS = {
    0: "a cantrip",
    1: "a level 1 spell",
    2: "a level 2 spell",
    3: "a level 3 spell",
}

COMMENT = (
    "SRD 5.2.1 (CC-BY-4.0), Magic Items, Spell Scroll; Equipment, Adventuring "
    "Gear and Scribing Spell Scrolls (cost, weight). Written by core/tests/data/gen_spell_scrolls.py from "
    "the spell registry: run it again after a spell is added."
)


def spell_name(spell_id):
    return spell_id.split(".", 1)[1].replace("_", " ").title()


def scroll(spell):
    level = spell["base_level"]
    cost, save_dc, attack_bonus, rarity = LEVELS[level]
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
            + (
                " A reader who cannot yet cast spells of its level may fail to "
                "read it, and the spell is lost."
                if level >= 2
                else ""
            )
        ),
        "weight": "0 oz",
        "value": cost,
        "rarity": rarity,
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
