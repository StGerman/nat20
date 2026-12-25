# Notice

This fork's registry data (`assets/registries/`) and test seeds (`core/tests/data/`) carry
material from two CC-BY-4.0 sources. `core/tests/data/ATTRIBUTION.md` gives the SRD 5.2.1's
attribution and says what was kept.

This work includes material taken from the A5E System Reference Document (A5ESRD) by EN Publishing and available at A5ESRD.com, based on Level Up: Advanced 5th Edition, available at www.levelup5e.com. The A5ESRD is licensed under the Creative Commons Attribution 4.0 International License available at https://creativecommons.org/licenses/by/4.0/legalcode.

Changes made: each item taken from the A5ESRD is rewritten in our own words to the 2024 rules (SRD
5.2.1 wins where the two meet); an A5E expertise die is a 1d4, Supply is rations. Every such
registry file says so in its `_comment`, and `core/tests/data/a5e-equipment.json` lists the items with
the A5ESRD's names, costs and weights, as `core/tests/data/a5e-magic-items.json` does the magic items
with their rarity and cost (the A5ESRD gives those no weight: the registry's is ours).
`core/tests/data/a5e/<id>.test.json` and `core/tests/data/a5e-magic/<id>.test.json` say, for each,
what core carries and what it leaves out, quoting the A5ESRD's own sentences.
