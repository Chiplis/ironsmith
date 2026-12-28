## Draw restrictions and empty libraries

* Vexing Arcanix 72840 reduced an opponent from 20 to 18 with no library cards to reveal in wave18c. The ability should do nothing. The fixture starts with an empty library and resolves the printed ability against that player.
* Maralen 40746 recorded one draw after Psychic Vortex upkeep, the draw step and a draw-two effect. Vortex left the battlefield as expected. Added intermediate checks to locate the draw. In turn.rs the draw step explicitly checks the extra-draw restriction, which allows a first draw. Verify the absolute prohibition separately.
* Enduring Renewal 20783 and 20785 initially had no trigger on the stack. The fixture discarded the trigger queue passed to state-based actions. Preserved that queue for the rerun.
