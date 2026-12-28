# Subtypes and additional costs

- **10693 Champion of the Path.** A noncreature kindred Elemental produces the expected entry trigger. Resolving it fails with “Target has no power”. The ruling requires no damage. The program should complete without aborting resolution.
- **10702, 10722 Champion of the Weird and Champions of the Shoal.** Neither cast was offered with its exact printed mana and another appropriately typed creature card in hand. Check the public cost planner for the mandatory linked behold-and-exile payment. The compiler's `behold_exile_additional_cost` tests pay the two components directly, bypassing this menu.
- **10452–10454 Celestial Reunion.** The chosen one-mana Elf went to hand despite two Elf creatures on the battlefield and an attempted additional cost. Check the optional cost prompt, chosen type and paid-label propagation before attributing this to the destination replacement. The updated fixture explicitly selects an offered pair.

The initial Tiamat probe bypassed casting and the Tajuru Paragon probe allowed a zero-card selection. The revised cases use a real Tiamat cast and explicit optional picks. Surtland Elementalist now attempts the advertised cast, since eligibility in a menu does not prove a payment completed.
