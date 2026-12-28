# Intercessor's Arrest allows a prohibited activation

In wave 5a, ruling 33418 failed in `channel::restrict`. Before attachment, an opposing artifact creature could activate both a life gain ability and a mana ability. After attaching Intercessor's Arrest and refreshing continuous effects, the engine still offered both actions. The Aura should leave only the mana ability available. Bound in Gold (8110) and Faith's Fetters (22504) passed the same test.

The compiled `ActivateNonManaAbilitiesOf` filter in `web/ui/public/cards/intercessor-s-arrest.json` refers to the tag `__it__`. Both passing Auras refer to `enchanted`. The likely cause is that the compiler does not connect “Its activated abilities” to the enchanted permanent from the preceding sentence. This finding concerns the activation restriction. The test does not assess crew, attacking or blocking.
