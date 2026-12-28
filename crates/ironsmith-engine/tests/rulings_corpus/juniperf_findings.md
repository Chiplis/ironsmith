## Juniperf review, wave 27e

The following are candidates from the first run. The revised controls require a rerun.

- **38928, Lightning, Security Sergeant.** The cast option appeared after exile and disappeared when B gained control. It returned when A regained control that turn. Losing control should permanently end that permission. Check whether permission visibility simply reevaluates the current controller.
- **38955, Likeness Looter.** Copying Basking Rootwalla gave two activations. Pumping once correctly left just the copy ability. Copying the same graveyard card again still left only one activation despite sufficient mana. The new pump ability should have a fresh use. Check how once-per-turn tracking distinguishes ability instances.
- **39102, Linvala, Shield of Sea Gate.** The full-party trigger prohibited activations on Llanowar Elves according to the game state, yet direct mana activation succeeded after removing summoning sickness. The revised test separately checks the legal action list. Player-facing impact is unconfirmed.
- **38972, Liliana of the Veil.** Both the creature and Pacifism remained after the ultimate. Either division into singleton piles should cause a sacrifice. The revised test checks that the partition prompt actually reached the decision maker.
- **38625, Library of Leng.** The random discard choice had generic text and no card-view callback. Check the revised two-card hand and private UI hints before concluding the player cannot identify the card.

38539 and 38637 need the revised destruction and activation paths before attributing their failures to the engine. Other changes address automatic selection, tapped entry, damage-event context and a castable multicolor self-exiling spell.
