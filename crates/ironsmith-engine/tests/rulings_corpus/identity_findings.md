# Expertise omits the fused option

Wave 8b rows 5189, 35991, 54228, 62188 and 76288 share the same issue.
Each Expertise spell grants a free cast from hand. The fixture uses two
one-mana sorcery halves with fuse and no targets. The combined mana value
of two meets every tested limit. The correct physical card reached the
stack, but as one half despite a decision maker preferring both halves.
The revised fixture also checks that ordinary casting offers fuse.

In game_loop/priority_cast.rs the resolving-effect chooser only lists the
front and the other spell under “Choose which spell to cast”. Compare
collect_available_casting_methods, which includes Fuse for a normal
announcement. Check for a missing hand-only fused option in effect casts.

Wave 8d confirmed that ordinary casting offered Fuse for the same object
and all five free casts reached the stack with a different origin method.
The chooser now records the legal labels and also recognizes “both”.

# Draining a meld entry event can panic

Wave 8d aborted all 14 emerge cases (including 266) in
events/zones/zone_change.rs:218. To reproduce, retain the pending meld
events after Mishra and Phyrexian Dragon Engine meld, then announce
emerge. The engine tries to read index 1 of a one-element result list.
The meld entry has two physical component snapshots but one destination
object. The event expansion loop visits both snapshots and the positional
fallback indexes result_objects by the snapshot index after checking only
that the object and result lists have equal lengths. It should associate
both incoming components with the same destination without indexing past
the end. The mana-value fixture now starts after the setup events, leaving
the actual sacrifice and emergence checks intact.
