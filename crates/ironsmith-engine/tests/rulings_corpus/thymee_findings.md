* 76050 Wrath of the Skies left at least one mana-value-zero permanent in play at zero energy paid. Energy count was unchanged and a one-mana creature serves as the survival control.
* 76211/76213 Xantcha entered under B's control and the activating player drew a card. B remained at 20 instead of losing 2. 76216/76217 Xantid Swarm shut off Opt for the other attacked player despite the Swarm attacking only one player. Both players had blue mana and priority was assigned separately.
* 76268/76269 Xu-Ifit returned a Skeleton but an enter ability still triggered. Check the timing of ability loss relative to checking enters triggers. 76369 Yawgmoth’s Agenda didn't exile itself when sent to the graveyard.
* 76425/76429 Yidaro was missing from its owner's library after cycling. The graveyard check before resolution passed. 76479/76481 Yotia's zero-artifact branch produced no reflexive stack entry.
* 76475/76477 Yosei had no stack entry with a target player and two legal creatures. Revised diagnostics distinguish failure to trigger from failure to accept targets.
* Rerun pending on Conspire and discard-branch prompts, cipher recipient selection, Aura attachment state checks, Yavimaya Dryad's player selection, and nonzero loyalty for Yuriko's planeswalker. Treat these as unconfirmed.

## Wave 27h independent review

- **75695 Witness Protection**. A bare input context accepted the granted name even without the Aura. The revised test executes the actual card-name choice and validates the ordinary name first. The execution path in `effects/player/choose_card_name.rs` checks Oracle membership for names containing a double slash but accepts ordinary text without that check when no filter is supplied. It also falls back to the supplied name on a registry miss.
- **76255 Xenosquirrels**. A forced planar roll kept its face, as required, but the accept branch left both counters on the creature. The revised branch uses the same chooser as the successful numerical die control 76256. The planar roll path in `game_state/planechase.rs` handles extra dice and queues the result directly, without offering payment for adjustments that cannot affect the face.

The revised 75695 test still accepted the name granted by Witness Protection.
The 76255 planar roll left two counters where the chosen payment should leave
one. Both observations survived the revised controls.
