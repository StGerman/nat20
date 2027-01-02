"""Writes the forms of a familiar from the monster registry.

Usage (standard library only, isolated mode), from the fork's root:

    python3 -I core/tests/data/gen_familiar_forms.py

SRD 5.2.1, Find Familiar: a familiar takes "an animal form you choose: Bat, Cat, Frog, Hawk,
Lizard, Octopus, Owl, Rat, Raven, Spider, Weasel, or another Beast that has a Challenge Rating of
0". The Warlock's Pact of the Chain adds the special forms in CHAIN. For each Beast of that rating
in `assets/registries/monsters/` the script writes two files:

- `action_variants/familiar/<beast>.json`: the variant of Find Familiar, and of Pact of the
  Chain's action, that calls it;
- `action_variants/wild_companion/<beast>.json`: the Druid's, which goes at a Long Rest.

It also writes the lists of variants in `spells/find_familiar.json`,
`actions/warlock/pact_of_the_chain.json` and the two `actions/druid/wild_companion*.json`.

A swarm is no form, and neither is a Beast that only swims. `familiars.rs` fails when an eligible Beast has no form: run this again after a
Beast is added.
"""

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3] / "assets/registries"
COMMENT = "Written by core/tests/data/gen_familiar_forms.py from the monster registry."
CHAIN = [
    "imp",
    "pseudodragon",
    "quasit",
    "skeleton",
    "sphinx_of_wonder",
    "sprite",
    "venomous_snake",
]
# What only swims: its Speed on land is 5 feet or less
LEAST_SPEED = 10


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    text = json.dumps(value, indent=4, ensure_ascii=False)
    path.write_text(text + "\n", encoding="utf-8")


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def beasts():
    found = []
    for path in sorted((ROOT / "monsters").glob("*.json")):
        block = read(path)
        if block["creature_type"] != "beast" or str(block["challenge_rating"]) != "0":
            continue
        if path.stem.startswith("swarm_of_"):
            continue
        if "fly_speed" not in block and int(block["speed"].split()[0]) < LEAST_SPEED:
            continue
        found.append((path.stem, block["name"]))
    return found


def write_form(folder, key, name, lasts=None):
    article = "an" if name[0] in "AEIOU" else "a"
    terms = {
        "initiative": "own",
        "idle": "guard",
        "order_within_feet": 100.0,
        "attacks": False,
        "dismissal": {"cost": {"nat20_core::resource.action": 1}},
        "familiar": True,
    }
    if lasts:
        terms["lasts"] = lasts
    summon = {
        "monster": f"nat20_core::monster.{key}",
        "within_feet": 10,
        "terms": terms,
    }
    write(
        ROOT / f"action_variants/{folder}/{key}.json",
        {
            "id": f"nat20_core::variant.{folder}.{key}",
            "description": f"Your familiar takes the form of {article} {name}.",
            "_comment": COMMENT,
            "phases": [
                {
                    "payload": {
                        "components": [{"summon": summon}],
                        "delivery": "immediate",
                    }
                }
            ],
        },
    )


def write_list(path, folder, keys):
    action = read(ROOT / path)
    action["kind"]["variant"]["variants"] = [
        f"nat20_core::variant.{folder}.{key}" for key in keys
    ]
    write(ROOT / path, action)


def main():
    forms = beasts()
    for key, name in forms:
        write_form("familiar", key, name)
        write_form("wild_companion", key, name, lasts="until_long_rest")
    for key in CHAIN:
        write_form("familiar", key, read(ROOT / f"monsters/{key}.json")["name"])

    keys = [key for key, _ in forms]
    write_list("spells/find_familiar.json", "familiar", keys)
    write_list("actions/warlock/pact_of_the_chain.json", "familiar", keys + CHAIN)
    write_list("actions/druid/wild_companion.json", "wild_companion", keys)
    write_list("actions/druid/wild_companion_slot.json", "wild_companion", keys)
    print(f"wrote {len(forms)} forms and {len(CHAIN)} of the Chain's")


if __name__ == "__main__":
    main()
