"""Builds `srd-5.2.1-monsters.json`, the SRD side of core's stat block tests.

Usage (standard library only, isolated mode):

    python3 -I core/tests/data/gen_seed.py \
        <srd-5.2.1-monsters.json export> <5e-bits srd-5.2/monsters.json> \
        > core/tests/data/srd-5.2.1-monsters.json

The first input is the project wiki's SRD 5.2.1 export (CC-BY-4.0, 330 stat
blocks); the seed takes only numbers and entry names from it, never rules text.
The second is 5e-bits' SRD 5.2 monsters, read once as a cross-check and never
as a source: a row where the two disagree on a number is written `held`, with
the disagreement as its reason, until someone reads the official page. A field
this script cannot parse also holds its row; nothing is guessed.
"""

import json
import re
import sys
from fractions import Fraction

# The SRD bestiary box (nat20-table design srd-bestiary-design.md): the 120
# monsters of the tier 1 classification of 2026-12-11 whose bucket starts with
# "monster" and whose verdict is "data" (88), or "needs rule" with rules only
# among Grappled, Restrained, Frightened, Charmed, swarms and Recharge (31),
# plus the Basilisk (held), and the 11 SRD blocks core tested before the seed
# (Bandit, Commoner, Draft Horse, Giant Rat, Goblin Boss, Goblin Warrior,
# Guard, Guard Captain, Mastiff, Noble, Wolf).
BOX = [
    "Allosaurus", "Animated Armor", "Animated Rug of Smothering", "Ankheg",
    "Ankylosaurus", "Ape", "Archelon", "Awakened Shrub", "Awakened Tree",
    "Axe Beak", "Baboon", "Badger", "Bandit Captain", "Basilisk",
    "Bearded Devil", "Berserker", "Black Bear", "Blink Dog", "Boar",
    "Brown Bear", "Bugbear Stalker", "Bugbear Warrior", "Camel", "Cat",
    "Centaur Trooper", "Chuul", "Constrictor Snake", "Crab", "Crocodile",
    "Cultist", "Death Dog", "Deer", "Dire Wolf", "Doppelganger", "Dretch",
    "Elephant", "Elk", "Ettercap", "Ettin", "Frog", "Ghoul", "Giant Badger",
    "Giant Boar", "Giant Centipede", "Giant Constrictor Snake", "Giant Crab",
    "Giant Elk", "Giant Fire Beetle", "Giant Frog", "Giant Goat",
    "Giant Hyena", "Giant Lizard", "Giant Scorpion", "Giant Spider",
    "Giant Toad", "Giant Venomous Snake", "Giant Weasel", "Giant Wolf Spider",
    "Gnoll Warrior", "Goat", "Goblin Minion", "Grick", "Grimlock",
    "Hell Hound", "Hippopotamus", "Hobgoblin Warrior", "Hyena", "Jackal",
    "Knight", "Kobold Warrior", "Lemure", "Lion", "Lizard", "Magmin",
    "Mimic", "Minotaur Skeleton", "Minotaur of Baphomet", "Mule", "Mummy",
    "Ogre", "Ogre Zombie", "Owlbear", "Panther", "Pirate", "Plesiosaurus",
    "Polar Bear", "Pony", "Quasit", "Rat", "Rhinoceros", "Riding Horse",
    "Saber-Toothed Tiger", "Sahuagin Warrior", "Satyr", "Scorpion", "Scout",
    "Sea Hag", "Shadow", "Shrieker Fungus", "Skeleton", "Spider", "Spy",
    "Swarm of Crawling Claws", "Swarm of Rats", "Swarm of Venomous Snakes",
    "Tiger", "Tough", "Tough Boss", "Vampire Familiar", "Venomous Snake",
    "Violet Fungus", "Warhorse", "Warhorse Skeleton", "Warrior Infantry",
    "Warrior Veteran", "Weasel", "Wight", "Winter Wolf", "Worg", "Zombie",
    # The Godmother's (nat20-table).
    "Cultist Fanatic",
    # New trades' (nat20-table): the lycanthropes of tier 1; the Werebear is CR 5.
    "Wereboar", "Wererat", "Weretiger", "Werewolf",
    # Tier 1 in the world's (nat20-table, DAT-15).
    "Druid", "Dryad", "Green Hag", "Lamia", "Priest", "Priest Acolyte",
    # The long tail's (nat20-table).
    "Black Pudding", "Gelatinous Cube", "Gray Ooze", "Ochre Jelly", "Phase Spider",
    "Rust Monster",
    # Summons' (nat20-table): what flies as a familiar.
    "Bat", "Hawk", "Owl", "Raven",
    # Tested in core before the seed.
    "Bandit", "Commoner", "Draft Horse", "Giant Rat", "Goblin Boss",
    "Goblin Warrior", "Guard", "Guard Captain", "Mastiff", "Noble", "Wolf",
]

# Held by decision, whatever the numbers say.
# The Basilisk was held here with Petrified until Stas landed it (2026-12-18).
HELD_BY_DECISION = {
    "Black Pudding": "waits on a rule core lacks: Split, and the damage whoever hits it in melee takes",
    "Gelatinous Cube": "waits on rules core lacks: Engulf and suffocating",
    "Phase Spider": "waits on a rule core lacks: the Ethereal Plane",
}

# Blocks 5e-bits SRD 5.2 doesn't have, cross-checked once by hand against
# another reading of the same document, Open5e's `srd-2024` (2026-12-26): every
# number below agreed.
CHECKED_ELSEWHERE = {"Wereboar", "Wererat", "Weretiger", "Werewolf"}

ABILITIES = {
    "str": "strength", "dex": "dexterity", "con": "constitution",
    "int": "intelligence", "wis": "wisdom", "cha": "charisma",
}
ABILITY_NAMES = {v.capitalize(): v for v in ABILITIES.values()}
DAMAGE_TYPES = {
    "acid", "bludgeoning", "cold", "fire", "force", "lightning", "necrotic",
    "piercing", "poison", "psychic", "radiant", "slashing", "thunder",
}
SECTIONS = {
    "Traits": "traits", "Actions": "actions", "Bonus Actions": "bonus_actions",
    "Reactions": "reactions", "Legendary Actions": "legendary_actions",
}


class Unparsed(Exception):
    pass


def number(text):
    """A signed integer as the SRD prints it, with a Unicode minus or not."""
    return int(text.replace("−", "-").replace("+", "").strip())


def dice(text):
    """Hit or damage dice in one spelling: `2d8 + 2`, `4d8 - 4`, `1`."""
    text = text.replace("−", "-").replace(" ", "")
    text = re.sub(r"([+-])", r" \1 ", text)
    return text.strip()


def snake(text):
    return text.strip().lower().replace(" ", "_").replace("-", "_")


def label(text, name):
    """The value after a bold label in the stat block header, or None."""
    found = re.search(r"^\*\*" + re.escape(name) + r"\*\* (.*?)(?:<br>)?\s*$", text, re.M)
    return found.group(1).strip() if found else None


def distances(text, first_is_walk):
    """`30 ft., Swim 30 ft.` -> walk 30, {swim: 30} and the names that carry a
    qualifier in parentheses (`Fly 30 ft. (hover)`). A walking speed of one form
    (`40 ft. (wolf form only)`) goes by the form's name: {wolf_form: 40}."""
    walk, other, qualified = None, {}, []
    for index, part in enumerate(p.strip() for p in text.split(",")):
        found = re.fullmatch(r"(?:([A-Za-z ]+?) )?(\d+) ft\.(?: \((.*)\))?", part)
        if not found:
            raise Unparsed(f"speed or sense {part!r}")
        name, feet, note = found.groups()
        if index == 0 and first_is_walk and name is None:
            walk = int(feet)
        elif name is None and note and note.endswith(" form only"):
            other[snake(note.removesuffix(" only"))] = int(feet)
        elif name is None:
            raise Unparsed(f"unnamed distance {part!r}")
        else:
            other[snake(name)] = int(feet)
            if note:
                qualified.append(snake(name))
    return walk, other, qualified


def entries(text):
    """Entry names by section, and each entry's body."""
    out = {key: [] for key in SECTIONS.values()}
    bodies = []
    uses = {}
    for part in re.split(r"^## ", text, flags=re.M)[1:]:
        header, _, body = part.partition("\n")
        key = SECTIONS.get(header.strip())
        if key is None:
            raise Unparsed(f"section {header.strip()!r}")
        pieces = re.split(r"^\*\*_(.+?)\._\*\*", body, flags=re.M)
        for title, entry_body in zip(pieces[1::2], pieces[2::2]):
            found = re.fullmatch(r"(.*?)(?: \(([^()]*)\))?", title.strip())
            name, use = found.group(1), found.group(2)
            out[key].append(name)
            if use:
                uses[name] = use.replace("–", "-")
            bodies.append((name, entry_body))
    return out, bodies, uses


DAMAGE = re.compile(r"(?:(plus|or) )?(\d+)(?: \(([^)]+)\))? (\w+) damage")


def attacks_and_dcs(bodies):
    attacks, saves, escapes, checks, spell_dcs = [], [], [], [], []
    for name, body in bodies:
        # The Wereboar's page sets the first words outside the italics
        body = body.replace("Melee or _Ranged Attack Roll:_", "_Melee or Ranged Attack Roll:_")
        dcs_found = 0
        for found in re.finditer(r"_(Melee|Ranged|Melee or Ranged) Attack Roll:_ ([+−-]\d+)", body):
            hit = re.search(r"_Hit:_ (.*?)(?:\.(?: |$)|\n)", body[found.end():], re.S)
            if not hit:
                raise Unparsed(f"{name}: attack with no Hit clause")
            damage, alternative = [], []
            for part in DAMAGE.finditer(hit.group(1)):
                link, flat, roll, kind = part.groups()
                if kind.lower() not in DAMAGE_TYPES:
                    raise Unparsed(f"{name}: damage type {kind!r}")
                entry = {"dice": dice(roll or flat), "type": kind.lower()}
                (alternative if link == "or" else damage).append(entry)
            if not damage:
                raise Unparsed(f"{name}: attack damage")
            attack = {
                "entry": name,
                "kind": found.group(1).lower().replace(" or ", "_or_"),
                "bonus": number(found.group(2)),
                "damage": damage,
            }
            if alternative:
                attack["alternative_damage"] = alternative
            extra = [
                {"dice": dice(e.group(2)), "type": e.group(3).lower()}
                for e in re.finditer(r"takes an extra (\d+) \(([^)]+)\) (\w+) damage", body[found.end():])
            ]
            if extra:
                attack["extra_damage"] = extra
            attacks.append(attack)
        for found in re.finditer(r"_(\w+) Saving Throw:_ DC (\d+)", body):
            save = {"entry": name, "ability": ABILITY_NAMES[found.group(1)], "dc": int(found.group(2))}
            # A save action's own damage: what its Failure clause deals, and
            # whether its Success clause halves it (no Success clause: none).
            rest = body[found.end():]
            following = re.search(r"_\w+ Saving Throw:_", rest)
            rest = rest[:following.start()] if following else rest
            failure = re.search(r"_Failure:_ (.*?)(?=_Success:_|\n|$)", rest, re.S)
            if failure:
                damage = []
                for part in DAMAGE.finditer(failure.group(1)):
                    _, flat, roll, kind = part.groups()
                    if kind.lower() not in DAMAGE_TYPES:
                        raise Unparsed(f"{name}: damage type {kind!r}")
                    damage.append({"dice": dice(roll or flat), "type": kind.lower()})
                save["damage"] = damage
                save["half_on_success"] = bool(re.search(r"_Success:_ Half damage", rest))
            saves.append(save)
            dcs_found += 1
        for found in re.finditer(r"DC (\d+) (\w+) saving throw", body):
            saves.append({"entry": name, "ability": ABILITY_NAMES[found.group(2)], "dc": int(found.group(1))})
            dcs_found += 1
        for found in re.finditer(r"(\w+) saving throw \(DC (\d+) plus the damage taken\)", body):
            saves.append({"entry": name, "ability": ABILITY_NAMES[found.group(1)], "dc": int(found.group(2)), "plus_damage_taken": True})
            dcs_found += 1
        for found in re.finditer(r"escape DC (\d+)", body):
            escapes.append({"entry": name, "dc": int(found.group(1))})
            dcs_found += 1
        for found in re.finditer(r"DC (\d+) (\w+) \((\w+(?: \w+)?)\) check", body):
            checks.append({"entry": name, "ability": ABILITY_NAMES[found.group(2)], "skill": snake(found.group(3)), "dc": int(found.group(1))})
            dcs_found += 1
        for found in re.finditer(r"spell save DC (\d+)", body):
            spell_dcs.append({"entry": name, "dc": int(found.group(1))})
            dcs_found += 1
        if dcs_found != len(re.findall(r"\bDC \d+", body)):
            raise Unparsed(f"{name}: a DC in a form the script does not read")
    return attacks, saves, escapes, checks, spell_dcs


def row(monster):
    text = monster["text"]
    first = re.match(r"_(.+?), [^,_]+_", text)
    if not first:
        raise Unparsed("size and type line")
    kind_line = first.group(1)
    sizes = re.match(r"((?:Tiny|Small|Medium|Large|Huge|Gargantuan)(?: or (?:Tiny|Small|Medium|Large|Huge|Gargantuan))*) (.*)", kind_line)
    if not sizes:
        raise Unparsed("size")
    size = [s.lower() for s in sizes.group(1).split(" or ")]
    swarm = re.fullmatch(r"Swarm of (\w+) (\w+?)s?", sizes.group(2))
    creature_type = re.sub(r" \(.*\)$", "", sizes.group(2)).lower()
    out = {
        "id": monster["id"].split("/", 1)[1],
        "name": monster["name"],
        "size": size,
        "creature_type": swarm.group(2).lower() if swarm else creature_type,
    }
    if swarm:
        out["swarm_of"] = swarm.group(1).lower()

    cr = re.search(r"^\*\*CR\*\* (\S+) \(XP ([\d,]+)(?:, or [\d,]+ in lair)?; PB \+(\d+)\)", text, re.M)
    if not cr:
        raise Unparsed("CR line")
    out["challenge_rating"] = cr.group(1)
    out["experience"] = int(cr.group(2).replace(",", ""))
    out["proficiency_bonus"] = int(cr.group(3))
    if out["challenge_rating"] != monster["cr"] or out["experience"] != monster["xp"]:
        raise Unparsed("CR or XP differs between the export's fields and its text")

    ac = re.search(r"^\*\*AC\*\* (\d+) \*\*Initiative\*\* ([+−-]\d+)", text, re.M)
    hp = re.search(r"^\*\*HP\*\* (\d+) \(([^)]+)\)", text, re.M)
    if not ac or not hp:
        raise Unparsed("AC, Initiative or HP line")
    out["armor_class"] = int(ac.group(1))
    out["initiative"] = number(ac.group(2))
    out["hit_points"] = int(hp.group(1))
    out["hit_dice"] = dice(hp.group(2))
    if out["armor_class"] != monster["ac"] or out["hit_points"] != monster["hp"]:
        raise Unparsed("AC or HP differs between the export's fields and its text")

    walk, other_speeds, qualified_speeds = distances(label(text, "Speed"), True)
    if walk is None:
        raise Unparsed("walking speed")
    out["speed_ft"] = walk
    out["other_speeds"] = other_speeds
    if qualified_speeds:
        out["qualified_speeds"] = qualified_speeds

    out["abilities"] = {}
    out["saving_throws"] = {}
    for short, ability in ABILITIES.items():
        scores = monster["abilities"][short]
        out["abilities"][ability] = scores["score"]
        modifier, save = number(scores["mod"]), number(scores["save"])
        if modifier != (scores["score"] - 10) // 2:
            raise Unparsed(f"{ability} modifier")
        if save != modifier:
            out["saving_throws"][ability] = save

    out["skills"] = {}
    skills = label(text, "Skills")
    if skills:
        for part in skills.split(","):
            found = re.fullmatch(r"\s*([A-Za-z ]+?) ([+−-]\d+)\s*", part)
            if not found:
                raise Unparsed(f"skill {part!r}")
            out["skills"][snake(found.group(1))] = number(found.group(2))

    senses = label(text, "Senses")
    sense_parts = [p.strip() for p in senses.split(";")]
    passive = re.fullmatch(r"Passive Perception (\d+)", sense_parts[-1])
    if not passive:
        raise Unparsed("Passive Perception")
    out["passive_perception"] = int(passive.group(1))
    out["senses"] = {}
    if len(sense_parts) > 1:
        _, out["senses"], qualified_senses = distances(sense_parts[0], False)
        if qualified_senses:
            out["qualified_senses"] = qualified_senses

    def words(value):
        return [w.strip().lower() for w in value.split(",")] if value else []

    out["damage_vulnerabilities"] = words(label(text, "Vulnerabilities"))
    out["damage_resistances"] = words(label(text, "Resistances"))
    immunities = label(text, "Immunities")
    out["damage_immunities"], out["condition_immunities"] = [], []
    if immunities:
        for word in words(immunities.replace(";", ",")):
            qualified = re.fullmatch(r"(\w+) \(.*\)", word)
            if qualified and qualified.group(1) not in DAMAGE_TYPES:
                word = qualified.group(1)
                out.setdefault("qualified_condition_immunities", []).append(word)
            (out["damage_immunities"] if word in DAMAGE_TYPES else out["condition_immunities"]).append(word)
    for word in out["damage_vulnerabilities"] + out["damage_resistances"]:
        if word not in DAMAGE_TYPES:
            raise Unparsed(f"damage modifier {word!r}")

    gear = label(text, "Gear")
    out["gear"] = [g.strip() for g in gear.split(",")] if gear else []

    sections, bodies, uses = entries(text)
    out.update(sections)
    out["uses"] = uses
    attacks, saves, escapes, checks, spell_dcs = attacks_and_dcs(bodies)
    out["attacks"] = attacks
    out["saves"] = saves
    out["escape_dcs"] = escapes
    out["check_dcs"] = checks
    out["spell_save_dcs"] = spell_dcs
    return out


# -- The seed's self-check, as srd_bestiary_seed.rs runs it ----------------

SKILL_ABILITY = {
    "acrobatics": "dexterity", "animal_handling": "wisdom", "arcana": "intelligence",
    "athletics": "strength", "deception": "charisma", "history": "intelligence",
    "insight": "wisdom", "intimidation": "charisma", "investigation": "intelligence",
    "medicine": "wisdom", "nature": "intelligence", "perception": "wisdom",
    "performance": "charisma", "persuasion": "charisma", "religion": "intelligence",
    "sleight_of_hand": "dexterity", "stealth": "dexterity", "survival": "wisdom",
}


# Skill bonuses read on the official page that no multiple of PB gives; the
# block carries them as stated (srd_bestiary_seed.rs keeps the same list).
STATED_SKILLS = {("Giant Frog", "stealth", 4)}


def self_check(seed):
    """Each bonus the self-check cannot derive from the row's own numbers."""
    out = []

    def modifier(ability):
        return (seed["abilities"][ability] - 10) // 2

    pb = seed["proficiency_bonus"]
    for group, ability_of in (("saving_throws", lambda k: k), ("skills", SKILL_ABILITY.get)):
        for key, bonus in seed[group].items():
            base = modifier(ability_of(key))
            if bonus not in (base, base + pb, base + 2 * pb) and (seed["name"], key, bonus) not in STATED_SKILLS:
                out.append(f"{key.replace('_', ' ').title()} {bonus:+d} (modifier {base:+d}, PB +{pb})")
    return out


# -- The one-time cross-check against 5e-bits ------------------------------

def bits_cr(value):
    fraction = Fraction(value).limit_denominator(8)
    return str(fraction.numerator) if fraction.denominator == 1 else f"{fraction.numerator}/{fraction.denominator}"


def feet(text):
    found = re.match(r"(\d+) ft\.", text)
    return int(found.group(1)) if found else None


def cross_check(seed, bits):
    """Each number on which 5e-bits disagrees with the export."""
    out = []

    def differ(what, ours, theirs):
        if ours != theirs:
            out.append(f"{what} (export {ours}, 5e-bits {theirs})")

    differ("AC", seed["armor_class"], bits["armor_class"][0]["value"])
    differ("HP", seed["hit_points"], bits["hit_points"])
    differ("hit dice", seed["hit_dice"], dice(bits["hit_points_roll"]))
    differ("CR", seed["challenge_rating"], bits_cr(bits["challenge_rating"]))
    differ("XP", seed["experience"], bits["xp"])
    differ("PB", seed["proficiency_bonus"], bits["proficiency_bonus"])
    speeds = {snake(k): feet(v) for k, v in bits["speed"].items() if k != "hover"}
    differ("walking speed", seed["speed_ft"], speeds.pop("walk", None))
    differ("other speeds", seed["other_speeds"], speeds)
    for ability, score in seed["abilities"].items():
        differ(f"{ability} score", score, bits[ability])
    saves, skills = {}, {}
    for proficiency in bits["proficiencies"]:
        index = proficiency["proficiency"]["index"]
        if index.startswith("saving-throw-"):
            saves[ABILITIES[index.removeprefix("saving-throw-")]] = proficiency["value"]
        elif index.startswith("skill-"):
            skills[snake(index.removeprefix("skill-"))] = proficiency["value"]
    differ("save bonuses", seed["saving_throws"], {k: v for k, v in saves.items() if v != (seed["abilities"][k] - 10) // 2 or k in seed["saving_throws"]})
    differ("skill bonuses", seed["skills"], skills)
    differ("condition immunities", sorted(seed["condition_immunities"]), sorted(c["index"] for c in bits["condition_immunities"]))
    for field in ("damage_resistances", "damage_immunities", "damage_vulnerabilities"):
        differ(field.replace("_", " "), sorted(seed[field]), sorted(w.lower() for w in bits[field]))
    bits_entries = {}
    for section in ("special_abilities", "actions", "bonus_actions", "reactions", "legendary_actions"):
        for entry in bits.get(section) or []:
            bits_entries[re.sub(r" \(.*\)$", "", entry["name"])] = entry
    for attack in seed["attacks"]:
        entry = bits_entries.get(attack["entry"])
        if entry is None:
            out.append(f"{attack['entry']} (missing from 5e-bits)")
            continue
        differ(f"{attack['entry']} attack bonus", attack["bonus"], entry.get("attack_bonus"))
        theirs = set()
        for damage in entry.get("damage") or []:
            for leaf in damage.get("from", {}).get("options", []) if "from" in damage else [damage]:
                if "damage_dice" in leaf:
                    theirs.add(dice(leaf["damage_dice"]))
        ours = {d["dice"] for d in attack["damage"] + attack.get("alternative_damage", []) + attack.get("extra_damage", [])}
        if theirs and not theirs <= ours:
            out.append(f"{attack['entry']} damage dice (export {sorted(ours)}, 5e-bits {sorted(theirs)})")
    dcs = {}
    for group in ("saves", "escape_dcs", "check_dcs", "spell_save_dcs"):
        for dc in seed[group]:
            dcs.setdefault(dc["entry"], set()).add(dc["dc"])
    for name, entry in bits_entries.items():
        value = (entry.get("dc") or {}).get("dc_value")
        if value is not None and value not in dcs.get(name, set()):
            out.append(f"{name} DC (export {sorted(dcs.get(name, []))}, 5e-bits {value})")
    return out


def main():
    export_path, bits_path = sys.argv[1], sys.argv[2]
    with open(export_path, encoding="utf-8") as handle:
        export = json.load(handle)
    with open(bits_path, encoding="utf-8") as handle:
        bits = {m["name"]: m for m in json.load(handle)}
    by_name = {m["name"]: m for m in export["items"]}

    rows = []
    for name in sorted(set(BOX), key=lambda n: by_name[n]["id"]):
        monster = by_name[name]
        try:
            seed = row(monster)
        except Unparsed as error:
            seed = {"id": monster["id"].split("/", 1)[1], "name": name}
            seed["held"] = f"the export can't be read for {error}; awaits a read of the official page"
            rows.append(seed)
            continue
        reasons = []
        if name in HELD_BY_DECISION:
            reasons.append(HELD_BY_DECISION[name])
        failures = self_check(seed)
        if failures:
            reasons.append("the seed's self-check fails on " + "; ".join(failures) + "; awaits a read of the official page")
        if name in bits:
            disagreements = cross_check(seed, bits[name])
            if disagreements:
                reasons.append("export and 5e-bits disagree on " + "; ".join(disagreements) + "; awaits a read of the official page")
        elif name not in CHECKED_ELSEWHERE:
            reasons.append("not in 5e-bits SRD 5.2, so not cross-checked; awaits a read of the official page")
        if reasons:
            seed["held"] = "; ".join(reasons)
        rows.append(seed)

    document = {
        "_comment": (
            "Numbers and entry names only, from the SRD 5.2.1 stat blocks (CC-BY-4.0, see ATTRIBUTION.md) "
            "via the project wiki's SRD export, written by gen_seed.py and cross-checked once against 5e-bits SRD 5.2. "
            "No rules text. A row with `held` is not landed until its reason is settled."
        ),
        "source": export["meta"]["source_id"],
        "monsters": rows,
    }
    json.dump(document, sys.stdout, indent=4, ensure_ascii=False)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
