# Laurel F review

Wave 27e reported six failures among 84 completed cases. The original Nev test (45022) stalled and was rewritten with an explicit X choice and a simple instant.

- **45210, Night Shift of the Living Dead.** A planar die roll left the player at 20 life instead of allowing the one-life payment. The ordinary dice probe passed. The planar path in `game_state/planechase.rs` records the die result and emits a roll event without a payment decision. The revised probe specifies a blank face and explicitly accepts the payment. The later ordinary roll must leave the player at 19.
- **45671, Noctis, Heir Apparent.** Exiling Noctis succeeded, but declaring no attackers produced no return trigger after the beginning-of-step event. Check delayed trigger registration and matching of the owner's next declare attackers step.
- **45719, Nomad Mythmaker.** The manually resolved ability left an opposing Holy Strength in its owner's graveyard. The compiled target filter accepts an Aura in any graveyard. The revised probe uses legal activation, verifies the target on the stack, and compares both owners to distinguish targeting from resolution or attachment problems.

## Fixtures requiring another run

45155 now uses normal indexed activations on successive turns to preserve linked exile identities. The original Nicol Bolas test left Ashiok's exiled creature in exile using bare stack entries. 45544 now preserves Nissa's resolution events via priority passes to check both Soul Warden triggers. 45469 originally expected an empty space above the sneak spell, overlooking Ninja Teen's own trigger when the unblocked attacker leaves. The revised test checks that trigger, its life loss, and both sneak costs.
