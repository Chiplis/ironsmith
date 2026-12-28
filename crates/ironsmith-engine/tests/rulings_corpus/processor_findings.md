### Optional processor payments

Wave 9b reproduced the same shortfall on three different abilities. With only one opposing card in exile plus one owned by the caster, Blight Herder (6833, 6834) made three Scions, Ulamog’s Despoiler (70854, 70855) got four counters, and Ulamog’s Nullifier (70865, 70866) countered the spell. Each benefit requires two distinct opposing cards. Both the ordinary and Leyline of the Void cases failed. The catalog for each specifies an opponent-owned exile filter and minimum and maximum of two. Inspect the optional movement path in `effects` where a `MayEffect` wraps a counted `MoveToZoneEffect`. A partial move cannot satisfy that payment.

The initial failures occurred before the split-owner cases ran. The revised tests isolate the two-owner transfer and run both shortfall controls under the replacement ruling. These failures alone do not establish an ownership-routing or replacement defect.

The Ancient One (66488) initially allowed attack with seven permanents and one instant in the graveyard. This was a preliminary control, before observing removal from combat. The revised fixture initializes combat and refreshes restrictions identically for both controls, then checks damage after a legal attack before testing the below-threshold declaration.
