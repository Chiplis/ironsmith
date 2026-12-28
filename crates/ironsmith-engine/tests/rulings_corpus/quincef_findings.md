# Quince F verification

* 64227 Support Mission. The entering creature gets one counter after the enchantment leaves with four quest counters, as expected. It also gets only one if the enchantment leaves with five. The five-counter case should use last known information and place two. The generated self-replacement uses SourceHasCounterAtLeast. In condition_eval.rs that branch falls back to the live source when projected_source_condition_snapshot is unavailable.
* 64611 Swift Reckoning. With an ordinary graveyard casting permission and only Shock as another instant or sorcery, the engine offers the spell in the end step. It should require two other qualifying cards. The conditional flash check in decision/mana.rs evaluates the graveyard count before the spell leaves the graveyard. The later-resolution ruling 64612 has a separate test.
* 64364 is a source mismatch. The assigned card Survey Mechan has no variable-power draw instruction. The supplied text instead names Susur Secundi, Void Altar. Its printed activated ability was exercised with a 3-power creature carrying two +1/+1 counters and drew five as expected. The misattributed pair remains classified separately.

## Probes revised for the next run

* 63827, 63836, 63837 Summon: Good King Mog XII. Casting Opt produced a delayed trigger above the spell, including the branch where Opt was countered, but the trigger left only the original token. This precedes the fresh counter and power checks. The new probe verifies a single eligible token and selects it explicitly.
* 63846 Summon: Ixion. The first attempt failed before the return because an Aura that is a creature cannot remain attached. The new probe removes the Aura subtype while on the battlefield. Pacifism should regain its printed characteristics in exile, then attach without targeting on return.
* 64203 Superior Numbers. Casting initially rejected a creature controlled by C and opponent B. The revised chooser matches the two requested targets to the engine's requirement order. The spell's damage expression contains the opponent reference.
* 64263 Surge Engine. The tester used fixed indices even after defender was removed. The new probe counts available activations as defender is lost and the creature turns blue.
* 64327 Surreal Memoir. A public graveyard losing a known instant can identify the card without a reveal dialog. The test checks for that public movement or an explicit reveal.
* 64466 Sutured Ghoul. Reanimation did not leave the Ghoul on the battlefield. The probe now checks for an illegal self-exile candidate and selects a separate 3/4 donor.
