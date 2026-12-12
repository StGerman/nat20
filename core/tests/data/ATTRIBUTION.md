# Attribution

`srd-5.2.1-monsters.json` holds numbers and entry names from 131 stat blocks in the System Reference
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

`monsters/<id>.test.json` are our own: each says which of core's registry entries carries each
entry of a stat block, and which entries are left out and why.
