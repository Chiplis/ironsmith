### Puresteel Paladin, r50829 and r50830

Wave 18a offered two Bonesplitter activations with one mana available. With zero mana and metalcraft, the granted equip ability went on the stack with no targets despite exactly one legal creature. Equip should announce its target at activation. The compiled Paladin program grants a creature choice followed by attachment, consistent with deferring selection to resolution.

The shared assertion stopped both cases before resolving. This result alone cannot establish whether losing metalcraft or Paladin interrupts resolution. The revised r50829 exercises both removals and retains the targeting check. The revised r50830 independently pays for and resolves the printed ability. Both await rerun.
