# Copying and attaching permanents

Wave 13c produced these candidate discrepancies at resolution. The tests begin with real named abilities or replacement effects and known attachment controls. Independent reruns are needed to isolate the copy choice and resolution paths.

- Estrid’s Invocation (21447, 21448) entered without the token template’s expected power and toughness and failed to attach as a copy of an already attached, legal Holy Strength. The first failure stops before checking the modified token branch. The second stops before testing the no-host case.
- Nomad Mythmaker (45718) left Holy Strength in the graveyard despite a legal creature controlled by the ability controller at resolution. The host has shroud, which does not block a nontargeted attachment. Only the Aura card is targeted.
- Saheeli, Sublime Artificer (55674) left the original Equipment subtype in place when copying a non-Equipment artifact creature. The test starts with an attached Bonesplitter and checks the resulting type before attachment status.

Annie Flash now uses a cast from hand to satisfy its condition. Estrid’s Mask test now uses protection from enchantments so the white planeswalker can still target the protected host. Those earlier failures are inconclusive.
