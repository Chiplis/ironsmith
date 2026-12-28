# Panglacial Wurm, ruling 47871

With five generic and one green mana floating, an untapped green mana source and an additional two-life casting cost, the Wurm remained in the library when the search resumed. The Wurm should be on the stack, the source tapped and the additional cost paid. The ordinary fully funded Wurm cases passed in wave 10d.

In `effects/cards/search_overrides.rs`, `library_search_cast_method_supported_for_execution` explicitly excludes spells with additional nonmana costs. The revised test now separately exercises the mana source before combining it with the additional life cost and checks the cast directly. The library-order assertion remains in the other Wurm cases.
