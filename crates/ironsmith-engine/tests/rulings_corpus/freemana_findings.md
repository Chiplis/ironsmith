# Free casting and X

The wave 16c run observed the same nonzero X on four printed X permanents cast from plot. Dune Drifter (18888), Lightning Serpent (38910), Slumbering Trudge (60198), and The Meathook Massacre (67186) were plotted on the previous turn. The player has two spare mana and chooses 2 only when the engine offers it as a legal number. All four casts paid zero mana, but the stack object recorded X of 2. A free cast must force printed X to zero. Test the plotted casting path separately from the effect-driven cast regression in game_loop/tests/shard_06.rs.

Sakashima’s Protege (55743) also failed to copy the Sliver that had just resolved via cascade. Stack order and the first permanent entering were confirmed. The copy was optional, so verify the copy-source decision before counting this as a separate defect.

The revised tests supply the draw-step event for Academy Loremaster, allocate all seven damage for Sundering Stroke, and remove the two available red mana sources before checking whether Solstice Revelations still grants a free cast. Collected Conjuring now reverses ordering decisions as well as object selection. Recheck these cases after the fixture corrections.
