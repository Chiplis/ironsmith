# Fir B independent review

Wave 23c left Savage Beating in exile for Epic Experiment (21070). The test casts outside combat, so the explicit combat restriction should keep that card from being cast and the final instruction should put it into the graveyard. The companion decline case passed. Check the processing of cards that cannot be cast during resolution.

Enter the Infinite (20931) drew all five cards and put one back. No matching public reveal callback was observed for at least one library card. This measures notifications, and does not establish that the visibility model also lost track of the card. The separate Enlightened Tutor test now checks actual public reveal callbacks, because physical_card_viewable_by unconditionally excludes library cards.

The original Erebos’s Titan control had the Titan in the wrong zone. The four Ertha Jo cases incorrectly treated an ability copy’s independent stack object ID as its source identity. The rerun checks source_stable_id and the effects of both abilities.
