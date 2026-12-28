### Life calculation review, wave 19d

* 15893, Death's Shadow. With Platinum Angel preventing loss at −5, current power was 18. Negative life should contribute zero to the subtraction, leaving 13. This is consistent with subtracting signed life without a floor.
* 36762, Killing Wave. Choices were requested in the correct player order. A’s second choice already saw 17 life instead of 20 and B’s first choice saw only three creatures instead of four. All four decisions should precede payment and sacrifice. Other Wave rows passed.
* 48937, Phyrexian Processor accepted zero life, then the synthetic activation failed on missing source information. Switched to a legal paid activation to distinguish missing fixture metadata from a runtime failure.

Bond of Agony rows 7718 and 7719 assumed the spell remained on the stack after losing the game at zero life. The new checks allow automatic removal only if the caster actually lost. Plague of Vermin 49305 now checks one choice per teammate per round and shared life adjustments without assuming the first teammate in seating order is always first to choose.
