### Expertise cannot offer a free Counterspell targeting itself during resolution

In wave13b, 5188, 35990, 54226, 62187 and 76287 each passed the Reclaim negative control. The resolving Expertise was not in the graveyard. In a separate branch each left an empty stack instead of a Counterspell targeting the Expertise. Counterspell has mana value 2, within all five limits. The other free-cast cases succeeded. In `game_loop/stack_resolution.rs`, the resolver pops the entry and records last known information before running its effects. Check whether legal spell targets include the resolving spell during an embedded cast. The test now also checks target eligibility immediately before resolution.

### Ethereal Valkyrie loses the printed foretell cost

In wave13b, 21565 drew and exiled a creature with mana cost {1}{U} and printed foretell {R}. It was face down, foretold, visible only to its owner and tested on a later turn. There was no cast offer with {R}. In `effects/zones/become_plotted.rs`, the granted reduction explicitly removes existing Foretell methods before pushing the new method. Both the printed {R} and granted {U} should work. The test now exercises {U} first to distinguish this from a general loss of casting permission.
