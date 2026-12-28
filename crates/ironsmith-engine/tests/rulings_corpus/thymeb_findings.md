Wave24c found three apparent rules failures after catalog setup was corrected.

- 73806. Volrath copies Chainer, activates the discard ability, then copies Chainer again. The game still bars another activation even though the new instance has a separate once-per-turn limit.
- 73957. Gingerbrute starts at one mana, Sphere of Resistance increases the price to two, and Võx grants undaunted against one opponent. It cannot be cast with one mana after the trigger resolves. Check whether the temporary undaunted grant participates in cast eligibility.
- 74261 and 74262. Wardscale Dragon attacks B or B's planeswalker while a second creature attacks C. C could not cast Opt even with blue mana and priority. B is correctly barred. Check the scope of defending-player restrictions when distinct creatures attack different players.
