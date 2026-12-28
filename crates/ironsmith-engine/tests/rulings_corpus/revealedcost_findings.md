### Reveal costs and hidden information

- 10685, 10690, 10697, 10715 and 10719. With the printed {3} plus colored mana, adding a second creature of the required subtype in hand still gives no Champion cast action. This blocks checking whether the exiled payment stays exiled after a counter.
- 10451 and 65206. The reveal is absent while Celestial Reunion or the Talon Gates of Madara ability is pending. Neither the individual hand reveal API nor the public stack tags expose the payment. Six shared duration examples (e.g. 10687) all use Reunion and represent the same issue. Inspect hand_card_has_active_reveal and cost payment tags.
- 75140. Wild Evocation with Fling alone in hand and no creature to sacrifice propagates a missing-sacrifice execution error. It should resolve leaving Fling uncast. The positive control provides a valid sacrifice.
- 54215. Risen Reef left zero cards in hand when its top card should have been taken privately. The fixture separates a nonland from declining an offered land. Check the conditional move after the look effect.
