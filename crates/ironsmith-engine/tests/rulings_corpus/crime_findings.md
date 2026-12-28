### Dream Strix · #18496

In wave 4 a spell targets only Dream Strix. Exactly one trigger appears and resolves first, but the Strix remains on the battlefield. It should sacrifice itself, leaving the spell without a legal target and preventing the spell's life gain. The same test passes with Frost Walker (#25299) and Illusionary Servant (#32392).

The catalog definition for Dream Strix uses `TagTriggeringSourceEffect` followed by a sacrifice constrained to that tag. The targeting event's source is the spell. The two passing controls use `TagTriggeringObjectEffect`, which identifies the targeted permanent. Check the `ThisBecomesTargetedBySpell` branch in `ironsmith-compiler-lowering/src/lowering_impl/lowering_support.rs` for pronoun binding. Explicit references to the targeting spell still need its own identity. The test establishes the difference on Dream Strix, without establishing how many other cards are affected.
