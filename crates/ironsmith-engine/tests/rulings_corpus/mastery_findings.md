# Alternative prices and prior spell history

Damping Sphere (15158) was the third spell actually cast. Wave 11d offered a
zero-cost instant with only two mana available. The fourth spell requires
three additional mana. The card artifact sets exclude_source on its
SpellsCast count, which may inadvertently exclude the Sphere's own cast.
The revised test checks three cast events and zero unspent mana first,
then checks both the offer and the payment.

Fist of Suns (24067, 24069) and Jodah (35345) gave X = 4294967295 instead
of zero on a spell with a normal cost of {X}{7} and only WUBRG available.
The alternative price does not include X. The revised decision maker
requests two if allowed, distinguishing an unbounded X prompt from the
default decision maker's numeric selection. As Foretold (3741) passed
the zero-X check.

The three any-color tests allowed Chromatic Orrery to tap for five mana,
making even the full normal price payable. The revised fixture taps it
before evaluating offers. Aluren (1885) exposed two off-turn offers.
The revised test executes each one to distinguish duplicate free offers
from an actual paid off-turn cast. Those observations alone did not
establish a rules violation.
