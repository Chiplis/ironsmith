# Devoid loses its color-setting effect in ante

The first corpus run against the 2026-12-27 snapshot failed in ante on all 89 cards with the Wizards ruling that devoid functions in every zone. All 89 baked definitions have the same seven-zone list on their `MakeColorless` ability. That list excludes both ante and outside the game.

## Evidence

The `zones` scenario in [color.rs](color.rs) creates the subject in each zone in a fresh game and queries `current_colors`. The first three observed failures were Abstruse Appropriation (snapshot row 224, white and black), Adverse Conditions (638, blue), and Angelic Aberration (2365, white). Each was correctly colorless in hand, library, graveyard, exile, and command. In ante it instead had the colors of its mana cost.

The assertion stops at the first failure. Those observations establish the ante defect. Outside the game is a second omission in the compiled data that needs its own runtime check after ante is fixed. It is covered by the engine's characteristic-defining ability test for CR 604.3 and 113.6a in [cr_complete_audit.rs](../cr_complete_audit.rs), which constructs its test abilities separately from the printed definitions.

## Cause and regression check

- [Compiler lowering](../../../ironsmith-compiler-lowering/src/card_builders.rs) assigns the seven zones in `devoid()`. The [engine builder](../../src/cards/builders.rs) makes the same assignment for `KeywordAction::Devoid`.
- [Ability::functions_in](../../../ironsmith-core/src/ability_model.rs) tests exact membership in that list. [Object::own_colors](../../src/object.rs) checks for a functional devoid ability before falling back to the object's copiable colors.
- Correct the zone list on both construction paths and regenerate the catalog. The corpus runner reads baked definitions from `web/ui/public/cards`, so changing a builder alone leaves old results reproducible.

With the joined snapshot and built catalog available, run from the repository root

```sh
python3 scripts/rulings_corpus.py --family color --out output/devoid-check
```

Inspect the `zones:*` scenarios in `output/devoid-check/observed.jsonl`. All should return colorless in every applicable location while preserving the mana symbols. The 89 affected definitions represent one shared defect.
