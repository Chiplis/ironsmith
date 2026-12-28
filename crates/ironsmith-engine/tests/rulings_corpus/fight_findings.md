# Grim Contest fails the legal-target control

In wave 5a, r28786 accepted both targets at announcement and validated
them at resolution. With no shroud or other response, the 2/9 took zero
damage instead of 12 from the opposing 3/12. Both were ordinary creatures
without damage prevention. The first failed assertion stopped the case
before the reciprocal damage check and the illegal-target variants. This
is evidence of a legal-resolution defect, not yet a demonstrated violation
of the ruling about an illegal target.

The catalog program uses two target declarations tagged
`__chosen_objects__` and a `ForEachObject` loop. Check that both tagged
objects survive into the loop, and that each damage instruction uses the
iterated creature as the source and the other tagged creature as recipient.
The existing parser test in `src/cards/builders/tests/grim_contest.rs`
checks program shape and text similarity without resolving the spell.

# Signature Slam skips damage with an illegal friendly target

After correcting announcement order, wave 5b passed the legal control,
then failed r59094. Both creatures already had +1/+1 counters. Shroud on
the friendly target makes the counter placement illegal, but that creature
and the second modified creature should still deal 3 and 4 damage to the
legal opponent creature. It received zero. The compiled sequence declares
the opposing target first, then places the counter and iterates modified
creatures. Inspect whether the invalid counter target short-circuits the
sequence. The same failure initially blocked r59095, so the two variants
now exercise their respective ruling independently with common controls.
