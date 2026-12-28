# Last known characteristics after a sacrifice or death

Wave 11b used real sacrifices, combat and state-based actions. The following
discrepancies survived inspection of the ruling, the donor and the compiled
ability. The tests retain the original expected amounts.

* **Rakdos, the Muscle (51725)** exiled four cards after sacrificing a Clone
  that had become a mana-value-two artifact creature. The snapshot before
  sacrifice verified two and the graveyard snapshot verified four. Three
  other abilities using the same Clone setup passed (4671, 32359, 32651).
  Rakdos's trigger reads ManaValueOf on the triggering object. Check which
  incarnation that tag selects.
* **Tip the Scales (68718)** left the opposing 1/12 at seven toughness
  instead of six. The victim was a 2/5 with a +1/+1 counter. This matches
  using its printed toughness instead of its toughness of six immediately
  before sacrifice. The reflexive trigger reads ToughnessOf on sacrificed_0.
* **Boneyard Desecrator (7811)** failed to produce a Treasure when the
  sacrificed Warrior gained Rogue. The ordinary Warrior control produced
  none as expected. The compiled predicate checks sacrifice_cost_0 for
  outlaw subtypes. Other changed-type checks (4796, 22549, 22572, 29132)
  passed. **Surtland Flinger (64353)** similarly dealt five instead of ten
  for a five-power creature granted Giant. The ordinary creature control
  passed. The revised fixtures check each added subtype before sacrifice.
* **Fruit of the First Tree (25339)** gained no life and drew no cards on
  the death of a six-toughness enchanted creature. The compiled BindXValue
  uses ToughnessOf(Source), referring to the Aura. The dead creature should
  supply the value. Another enchanted-creature death case (5103) passed.

Blood-Chin Fanatic (7137) and Dying Wish (19161) left both life totals at
20 instead of 23 and 17. Both compiled sequences contain repeated player
target declarations. The revised checks explicitly require a single
opposing target so a default self-target cannot mask the drain. Recheck
target binding before attributing these failures to power evaluation.

The initial six entry failures used a provisional event. They now consume
the notification of a real move. Gitrog (66994) now draws only nonlands
so its subsequent land deployment cannot hide the draw count. These prior
results do not establish engine defects.
