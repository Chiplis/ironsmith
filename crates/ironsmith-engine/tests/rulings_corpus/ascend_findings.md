### Expel from Orazca · #21978

In wave 5a, with ten permanents and one legal opposing target, the owner had zero cards in hand after the caster declined the optional move to the library. The ruling requires that card to return to hand. The fixture now checks acceptance and the unblessed nine-permanent case separately, plus whether the optional decision was offered.

The catalog wraps the library move in a MayEffect inside a replacement branch conditioned on the city's blessing. In `src/game_loop/stack_resolution.rs`, an applicable branch selects its effects in place of the default before the player answers. Declining that inner choice leaves no return-to-hand effect to execute. This suggests a problem with optional self-replacements. Other cards with similar wording need individual verification.
