Wave 23g
- Sower of Discord 61131 produced two triggers, but the chosen player retained 14 life instead of 8 after simultaneous damage. Check access to chosen players when Sower has died, against Flame Rift 61132.
- Spectral Cloak 61294 left shroud active after tapping. The existing Aura correctly remained attached. Spectral Adversary 61286 failed to phase back in under temporary control. For 61288 the fixture now checks actual legal target enumeration.
- Soundwave 61099 targeted Divination correctly but failed to leave a card in exile after declining the copy. Specter's Shriek 61278 exiled only one card with a nonempty caster hand. Spectral Arcanist 61292 did not put Opt on the stack. Retest with explicit object options.
- Death Pulse cycling in Spellpyre Phoenix 61391 exposed one stack entry instead of two. The updated fixture drains pending triggers before checking the stack.
