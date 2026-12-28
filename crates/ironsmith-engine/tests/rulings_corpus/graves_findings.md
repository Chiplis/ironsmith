# Graves review, wave 13a

The first run failed 14 of 63 cases. Ten point to the following engine or card-definition problems.

## Kaya's Ghostform

Rulings 36229, 36230, 36231, 36233, 36234 and 36235 all stop at the same prerequisite. The Aura reached its expected zone but zero triggers went on the stack after processing events and state-based actions. Expect one trigger even if the card has already returned by the time it resolves. This happens on simultaneous destruction (36229), Cloudshift (36231) and ordinary death. Later assertions about the return effect were never reached. Gift of Immortality 26784–26785 passes with the same attachment helper, and Ghostform correctly does nothing on control change (36232). Check how the baked union of zone-change triggers matches the previously attached object after detachment. That cause is unconfirmed.

## Timothar, Baron of Bats

- 68701. A token copy of the Bat dealing combat damage generated a stack entry. Only the original should have the granted ability. The baked Bat definition includes the ability, which may make it copiable.
- 68703. Returning the dead Vampire to hand before resolution correctly prevented token creation, but the one available mana was spent. It should remain available. The compiled sequence offers payment before attempting exile.
- 68705 and 68707. The card returned under its owner's control instead of the Bat trigger controller's. In 68705 the Bat changed hands before dealing damage and the trigger correctly belonged to B, but A got the creature. In 68707 A controlled a B-owned Vampire when it died and retained the Bat, yet B got the creature. Inspect the nested return effect's Preserve setting.

Controls 68702, 68704 and 68706 passed, including multiple linked cards and doubled tokens.

## Checks requiring rerun

32286 and 63599 left the delayed ability on the stack after a manually stacked Stifle, while 36659 passed. The revised helper casts through priority and checks targeting. For 76659 the initial reveal assertion was specific to ninjutsu and has been broadened to any active reveal. For 76657 the direct damage helper lacked the first-strike snapshot, so the revised test keeps a single turn runner through both damage steps. Exclude these four results from confirmed bugs pending a rerun.
