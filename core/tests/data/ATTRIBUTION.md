# Attribution

`srd-5.2.1-monsters.json` holds numbers and entry names from 136 stat blocks in the System Reference
Document 5.2.1: the monsters of nat20-table's SRD bestiary box and the SRD blocks core tested before
it.

This work includes material from the System Reference Document 5.2.1 ("SRD 5.2.1") by Wizards of the
Coast LLC, available at https://www.dndbeyond.com/srd. The SRD 5.2.1 is licensed under the Creative
Commons Attribution 4.0 International License, available at
https://creativecommons.org/licenses/by/4.0/legalcode.

Changes made: only numbers and names were kept (size, creature type, Challenge Rating, XP,
Proficiency Bonus, Armor Class, Initiative, Hit Points and their dice, speeds, ability scores, save
and skill bonuses, senses, damage and condition immunities, resistances and vulnerabilities, gear
names, the names of traits, actions, bonus actions and reactions, attack bonuses, damage dice and
types, and save, escape and check DCs), in a JSON layout of our own, by `gen_seed.py` from a
community Markdown conversion of the official SRD 5.2.1 PDF. No rules text is included.

`srd-5.2.1-classes.json` holds numbers and names from the twelve classes of the SRD 5.2.1 and their
subclasses, levels 1 to 4: hit die, saving throws, armor and weapon training, the skills a class
offers and how many, the columns of each class table, and the names of the features of those levels.
`srd-5.2.1-spells.json` holds numbers and names from the 141 spells of levels 0 to 2: level, school,
classes, casting time, range, duration, Concentration, Ritual, the abilities of the saves and the
dice of the base level. Both are made by `gen_trade_seed.py` from the same wiki export, under the
same licence and attribution as above. No rules text is included.

`monsters/<id>.test.json`, `classes/<id>.test.json` and `spells.test.json` are our own: each says
which of core's registry entries carries each entry of a stat block or each feature and table
column of a class, and which are left out and why; the spells' file says which box brings each
spell core lacks.

`srd-5.2.1-equipment.json` holds the names, costs, weights and numbers of the SRD 5.2.1's
equipment: its 38 weapons (damage, properties, mastery), 13 armours (Armor Class, Dexterity cap,
Strength, Stealth), its adventuring gear, the contents of its 7 packs, its ammunition, its spellcasting
focuses and its 25 tools (ability, the short phrase and DC of each Utilize use, variants). It comes from
the SRD 5.2.1's Equipment chapter, under the same licence and attribution as above, by
`gen_equipment_seed.py` from the same community Markdown conversion. Changes made: weights are in
ounces and costs in copper pieces, in a JSON layout of our own; no other rules text is included.

`srd-5.2.1-magic-items.json` holds names and numbers from the 90 Common and Uncommon magic items of
the SRD 5.2.1: type, rarity, whether an item needs attunement and by whom, its charges, what it
regains at dawn and the d20 roll on its last charge. It is made by `gen_magic_item_seed.py` from the
same wiki export, under the same licence and attribution as above. No rules text is included.
`items/<id>.test.json` are our own accounts of which of core's registry entries carries each
clause of a magic item, and which are left out and why; each names its clause by a short quotation
of the SRD 5.2.1 under the same licence and attribution.

`a5e-equipment.json` holds the names, costs and weights of the A5E SRD's everyday gear that core
holds and SRD 5.2.1 lacks, read by hand from the A5ESRD's Equipment chapter (CC-BY-4.0; the
attribution is in the fork's `NOTICE.md`). No rules text is included. `a5e/<id>.test.json` are our
own, as the SRD accounts are.
