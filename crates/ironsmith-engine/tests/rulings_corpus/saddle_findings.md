# Adrestia loses the Assassin's crew history

Wave 5a reported one failing interaction for three Adrestia rulings (573–575). Ruling 573 directly describes the departure case. The same scenario exercised that case for all three rows, so these are not three independent defects.

A 2/2 Assassin pays crew 1, the ability resolves, and the Assassin goes to the graveyard. Adrestia is declared as an attacker. The attack declaration succeeds but yields zero attack triggers from Adrestia instead of one. The pilot's creature type at payment should determine whether the ability triggers. The fixture now also checks a non-Assassin and both pilots remaining in play before testing departure.

A likely cause is the use of current object identities in the crew history. In effects/permanents/crew.rs the engine records the contributing IDs. In condition_eval.rs the SourceCrewedByAtLeast branch looks up those IDs and applies the filter to current objects. A zone change invalidates the old ID, and a later type change could alter the result as well. The latter is a code-based inference.
