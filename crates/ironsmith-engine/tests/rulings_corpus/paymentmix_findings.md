# Counting convoke contributions

**37224, Knight-Errant of Eos.** Two helpers tap during the real cast with only three mana available. The top six cards are creatures with mana values one through six. The trigger should be able to take both the one- and two-mana cards even after the helpers leave. The first run instead took zero in one branch. The updated decision maker explicitly accepts the reveal and reports legal candidates and whether the helpers left. The card’s compiled mana-value filter counts battlefield creatures tagged convoked_this_spell. Verify retained casting information before treating this as a selection defect.

**36050, Karn, Legacy Reforged.** The initial fixture omitted Karn himself from the artifact count. The revised control places a second artifact on the battlefield after stacking the trigger and expects two mana on resolution.
