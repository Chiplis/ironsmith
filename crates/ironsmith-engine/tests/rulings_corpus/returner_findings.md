# Calix, Destiny’s Hand, wave 12c

Case 9345 was the only failure in 133 returner cases. The −3 activation went through the engine, paid three loyalty and put both legal targets on the stack. The opposing artifact creature correctly stayed on the battlefield when the targeted Glorious Anthem left or gained shroud. **With both targets still legal, the creature also stayed on the battlefield.** The negative checks alone therefore give false confidence. Return timing was never reached.

The earlier probe supplied both targets directly and had the same result. Inspect the separate target assignments during resolution and the leave_watcher lookup in src/effects/zones/exile_until_source_leaves.rs. The resolver can finish with zero objects when it cannot find a valid watcher. The precise cause remains unconfirmed.
