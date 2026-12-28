Conversion 13195 leaves a newly played Mountain without the Plains subtype.
The production definition in web/ui/public/cards/conversion.json contains
only the upkeep sacrifice trigger. The static "All Mountains are Plains"
ability is missing.

Jarad 34999 and 35000 offer a graveyard activation with only one Forest
Swamp. The printed cost materializes as two separate sacrifice filters,
one Swamp and one Forest. The legal action calculation appears to check
the same dual land for both. This tests the offer, not whether a player
can actually finish payment with one land.

The initial land bonus probes checked the mana pool before processing
triggered mana abilities. The rerun drains the queue first. The copy
fixtures now choose the intended donor explicitly, and punctuation in
Urborg and Urza's land routes has been normalized.
