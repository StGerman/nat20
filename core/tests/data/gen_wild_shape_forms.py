"""Writes the Druid's Wild Shape forms from the monster registry.

Usage (standard library only, isolated mode), from the fork's root:

    python3 -I core/tests/data/gen_wild_shape_forms.py

SRD 5.2.1, Druid, Wild Shape: the known forms are "chosen from among Beast stat
blocks that have a maximum Challenge Rating of 1/4 and that lack a Fly Speed",
1/2 from Druid level 4. For each such Beast in `assets/registries/monsters/` the
script writes three files:

- `effects/druid/wild_shape_<beast>.json`: the form itself (`form`);
- `action_variants/wild_shape/<beast>.json`: the variant of the Wild Shape action
  that takes it, for a creature that has learned it;
- `feats/wild_shape/<beast>.json`: the form as a choice, a feat with no kind, so
  that only the Druid's Known Forms choice offers it.

It also writes the list of variants in `actions/druid/wild_shape.json` and the
options of the two Known Forms choices in `classes/druid.json`, the SRD's four
recommended forms first.

A swarm is left out: its block is many Beasts, not a form. `class_druid.rs`
fails when an eligible Beast has no form: run this again after a Beast is added.
"""

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3] / "assets/registries"
RATINGS = {"0": 2, "1/8": 2, "1/4": 2, "1/2": 4}  # Challenge Rating: Druid level
RECOMMENDED = ["rat", "riding_horse", "spider", "wolf"]
COMMENT = "Written by core/tests/data/gen_wild_shape_forms.py from the monster registry."


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    text = json.dumps(value, indent=4, ensure_ascii=False)
    path.write_text(text + "\n", encoding="utf-8")


def beasts():
    found = []
    for path in sorted((ROOT / "monsters").glob("*.json")):
        block = json.loads(path.read_text(encoding="utf-8"))
        rating = str(block["challenge_rating"])
        if block["creature_type"] != "beast" or rating not in RATINGS:
            continue
        if path.stem.startswith("swarm_of_") or "fly_speed" in block:
            continue
        found.append((path.stem, block["name"], RATINGS[rating]))
    order = {name: i for i, name in enumerate(RECOMMENDED)}
    return sorted(found, key=lambda b: (order.get(b[0], len(order)), b[0]))


def write_form(key, name, level):
    article = "an" if name[0] in "AEIOU" else "a"
    feat = f"nat20_core::feat.wild_shape.{key}"
    effect = f"nat20_core::effect.druid.wild_shape_{key}"
    write(
        ROOT / f"effects/druid/wild_shape_{key}.json",
        {
            "id": effect,
            "kind": "buff",
            "description": f"You are in the form of {article} {name}: your game statistics are "
            f"the {name}'s, but you keep your creature type, Hit Points, Hit Point Dice, "
            "Intelligence, Wisdom and Charisma, class features, languages and feats.",
            "_comment": COMMENT,
            "form": f"nat20_core::monster.{key}",
            "children": ["nat20_core::effect.druid.wild_shape"],
            "requires_children": True,
        },
    )
    lifetime = {
        "turn_boundary": {
            "entity": "applier",
            "boundary": "start",
            "duration": {"time": "1 hour"},
        }
    }
    write(
        ROOT / f"action_variants/wild_shape/{key}.json",
        {
            "id": f"nat20_core::variant.wild_shape.{key}",
            "description": f"You shape-shift into {article} {name}.",
            "_comment": COMMENT,
            "usability": {"feat": feat},
            "phases": [
                {
                    "payload": {
                        "components": [
                            {"effect": {"effect_id": effect, "lifetime": lifetime}}
                        ],
                        "delivery": "immediate",
                    }
                }
            ],
        },
    )
    write(
        ROOT / f"feats/wild_shape/{key}.json",
        {
            "id": feat,
            "description": f"You know the form of {article} {name} for your Wild Shape.",
            "_comment": COMMENT,
            "prerequisite": {"class": "nat20_core::class.druid", "class_level": level},
        },
    )


def main():
    forms = beasts()
    for form in forms:
        write_form(*form)

    path = ROOT / "actions/druid/wild_shape.json"
    action = json.loads(path.read_text(encoding="utf-8"))
    action["kind"]["variant"]["variants"] = [
        f"nat20_core::variant.wild_shape.{key}" for key, _, _ in forms
    ]
    write(path, action)

    path = ROOT / "classes/druid.json"
    druid = json.loads(path.read_text(encoding="utf-8"))
    for level, prompts in druid["prompts_by_level"].items():
        for prompt in prompts:
            choice = prompt.get("choice", {})
            if choice.get("id", "").startswith("choice.druid.known_forms"):
                choice["options"] = [
                    {"feat": f"nat20_core::feat.wild_shape.{key}"}
                    for key, _, form_level in forms
                    if form_level <= int(level)
                ]
    write(path, druid)
    print(f"wrote {len(forms)} forms")


if __name__ == "__main__":
    main()
