"""Rewrites the spell choices of the feats that offer spells from a class's list.

Usage (standard library only, isolated mode), from the fork's root:

    python3 -I core/tests/data/gen_spell_choices.py

A feat such as Magic Initiate (SRD 5.2.1) lets its holder choose "from the Wizard
spell list". In the registry such a choice names every spell it offers, so a spell
that joins a class's `spell_list` must join these choices too. This script writes
the options of each choice in `CHOICES` from the class files; the rest of a feat's
file stays as it is.

`srd_trades_seed.rs` fails when a choice and its class's list differ: run this
script again after a spell is added.
"""

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
REGISTRIES = ROOT / "assets/registries"

# Feat file: {choice id: (class whose list it offers or None for any class's, spell
# level, only Rituals)}
CHOICES = {
    "divine_order_thaumaturge": {
        "choice.divine_order.thaumaturge.cantrip": ("cleric", 0, False),
    },
    "fighting_style_blessed_warrior": {
        "choice.blessed_warrior.cantrips": ("cleric", 0, False),
    },
    "fighting_style_druidic_warrior": {
        "choice.druidic_warrior.cantrips": ("druid", 0, False),
    },
    "magic_initiate_cleric": {
        "choice.magic_initiate.cleric.cantrips": ("cleric", 0, False),
        "choice.magic_initiate.cleric.spell": ("cleric", 1, False),
    },
    "magic_initiate_druid": {
        "choice.magic_initiate.druid.cantrips": ("druid", 0, False),
        "choice.magic_initiate.druid.spell": ("druid", 1, False),
    },
    "magic_initiate_wizard": {
        "choice.magic_initiate.wizard.cantrips": ("wizard", 0, False),
        "choice.magic_initiate.wizard.spell": ("wizard", 1, False),
    },
    "primal_order_magician": {
        "choice.primal_order.magician.cantrip": ("druid", 0, False),
    },
    "warlock/pact_of_the_tome": {
        "choice.warlock.pact_of_the_tome.cantrips": (None, 0, False),
        "choice.warlock.pact_of_the_tome.rituals": (None, 1, True),
    },
}


def load(path):
    return json.loads(path.read_text())


def offered(classes, spells, choice):
    of_class, level, ritual = choice
    listed = {
        spell
        for name, spell_list in classes.items()
        if of_class in (None, name)
        for spell in spell_list
    }
    return sorted(
        spell
        for spell in listed
        if spells[spell]["base_level"] == level
        and (not ritual or "ritual" in spells[spell]["flags"])
    )


def main():
    spells = {}
    for path in (REGISTRIES / "spells").glob("*.json"):
        spell = load(path)
        spells[spell["id"]] = spell
    classes = {}
    for path in (REGISTRIES / "classes").glob("*.json"):
        spellcasting = load(path).get("spellcasting") or {}
        classes[path.stem] = spellcasting.get("spell_list", [])
    for file, choices in CHOICES.items():
        path = REGISTRIES / f"feats/{file}.json"
        feat = load(path)
        written = set()
        for prompt in feat["prompts"]:
            choice = prompt.get("choice", {})
            if choice.get("id") not in choices:
                continue
            level = choices[choice["id"]][1]
            granted = {"Granted": {"source": {"Feat": feat["id"]}, "level": level}}
            choice["options"] = [
                {"spell": [spell, granted]}
                for spell in offered(classes, spells, choices[choice["id"]])
            ]
            written.add(choice["id"])
        assert written == set(choices), f"{file}: {set(choices) - written} not found"
        path.write_text(json.dumps(feat, indent=4, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    main()
