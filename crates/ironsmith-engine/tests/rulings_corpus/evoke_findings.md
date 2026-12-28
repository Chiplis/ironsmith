# Trigger and evoke review, wave 7a

**32616, Impromptu Raid.** Activating the ability after the end step began left the revealed creature on the battlefield through that step as expected. Exactly one delayed trigger reached the stack at the following end step. Resolving it left the creature on the battlefield when it should have been sacrificed. The compiled card artifact in `web/ui/public/cards/impromptu-raid.json` binds the delayed sacrifice to `Source`, the enchantment. The card text refers to the creature just put onto the battlefield. This is a concrete compiler binding error.

## Candidates to check on the revised fixtures

- **17257, Disallow and nine related cases.** The counterspell resolved with Pact of the Titan's one-shot upkeep ability still on the stack. The same test against a permanent's recurring upkeep ability passed, including its next upkeep. Check targeting of abilities whose spell source has already moved zones. The revised fixture checks target legality and builds target assignments explicitly. Count this as one shared symptom.
- **44153, Myriad Construct.** Resolving the sacrifice and token trigger failed with `Target has no power`. A 4/4 should produce four Constructs, using its power before sacrificing. Inspect the triggering source and sacrificed-object tags in the compiled effects. The revised test uses an actual spell announcement to eliminate a synthetic event as the cause.
- **41405, Meadowboon and five related cases.** After transferring an evoked spell to B, it entered under A's control. The revised test uses Aethersnatch to transfer the spell and checks its controller before resolution. It also exercises a change after entry and checks the controller of the leaves trigger.

The remaining 12 failures involved fixture issues or incomplete event setup. Seven used a battlefield creature filter for a free cast from hand. Two selected the wrong recruit trigger or counted a nontoken Soldier. Three valiant cases now use genuine spell announcements and account for Emberheart Challenger's separate prowess trigger. Recheck before attributing any of these to the engine.

## Wave 8b review

- **30235 and 57365, Heartfire Hero and Seedglaive Mentor.** A real tap spell targeted the creature and the expected valiant trigger was on top of the stack. The counter check found zero instead of one. Both compiled abilities tag the triggering source and place the counter on that tag. Here the targeting spell is the triggering source. The creature should receive the counter. The ordering check itself passed.
- **44153, Myriad Construct.** The real announcement reproduced the missing power error. This ability also starts by tagging the triggering source. Check which object is sacrificed and which supplies the last known power.
- **32616, Impromptu Raid.** The later sacrifice discrepancy persisted. The other wave 7a candidates above did not reproduce in this run.
