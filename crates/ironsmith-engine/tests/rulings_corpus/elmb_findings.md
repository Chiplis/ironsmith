# Display of Power, 17391

Wave 23e correctly refused a direct stack copy. The original spell resolved and copied Divination. Mizzix's Mastery then failed to cast a copy of another Display of Power from the graveyard with "The source card cannot be copied". The restriction applies only to spells on the stack. In priority_mana.rs near line 4420, the copy-casting proposal rejects donors carrying CantBeCopied without checking the donor zone.

The second failure, Dominion Infiltration 17808, occurred during setup before the subject resolved. The revised fixture casts Clone from the stack to establish its copied values.

Wave 23g also left Clone unchanged via spell resolution. Entry choices use SelectOptionsContext in events/processing/entry_copy_choice.rs. The fixture had selected Grizzly Bears only for object prompts, leaving the first option ("Don't copy") available as a default. The updated fixture explicitly selects the desired object in the entry options. Retest 17808 before attributing anything to Dominion Infiltration.
