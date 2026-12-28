# Plotted spells reach the stack with positive X

In the wave 3 rerun, all 40 shared X cases (including r1739, Aloe Alchemist)
reproduced the same defect with Stonecoil Serpent and six colorless mana
available. The permitted upper bound was 4,294,967,295. Submitting X=1 via
the priority loop produced an actual stack entry with X=1. A plotted spell
cast without paying its mana cost requires X=0. The assertion stopped before
checking mana spent. This is one reproduction repeated across the reminder
rulings. It does not show that 40 individual plot abilities are broken.

Controls reject the plot-turn cast, opponent-turn cast and response to an
ability, then allow the spell in a later main phase. Inspect the forced-zero
branch near selected_fixed_from_zone_price_without_x in priority_cast.rs.

Reproduce with `python3 scripts/rulings_corpus.py --family plot --id 1739`.
