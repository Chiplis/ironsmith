# Casting permissions and alternative prices

Wave 8b found two independent discrepancies in the cast offer.

* Airbend (35 and nine other subjects). After actual airbending, a six-mana creature with a zero-mana dash alternative and a mandatory three-life additional cost is in exile. Its owner has one generic mana available and 20 life. The engine offers a cast even though the airbend price is two and dash cannot be combined with it. The assertion tests action availability only. Whether the engine accepts the invalid transaction through payment is unverified. Inspect alternative enumeration for permission grants in `decision/legal_actions.rs`.
* Adventure (20322/20328 Emerald Dragon, 21628/21634 Ettercap, 31999/32006 Hypnotic Sprite). Each pair uses the same hand, legal targets and free-cast effect. The broad nonland permission puts the Adventure on the stack. Restricting the permission to the Adventure’s printed spell type produces no spell, even though only the chosen half should determine eligibility. Thirteen restricted cases failed, nine with passing broad controls. Twice Upon a Time (70243) passed the restricted probe. Inspect the projected half and filter match in `effects/player/runtime_helpers.rs`.

Four Adventures involving division or X also failed the broad probe in this run. Keep separate pending verification with explicit distribution decisions. Elsha and Ezzaroot had fixture issues involving prowess and recording life-gain events respectively.
