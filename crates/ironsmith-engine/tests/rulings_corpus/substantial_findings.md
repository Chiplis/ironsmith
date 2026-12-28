### End-step counters after a damaged opponent leaves

Wave 20c returned 0 instead of 1 in the end-step cases for Dunerider Outlaw (18899) and Whirling Dervish (74942). A four-player game records one damage from the card to B, then B concedes before the end step. The same cases run first with B remaining in the game. The counters should be awarded in both games. The ruling on Whirling Dervish names Dunerider Outlaw, whose relevant ability matches.

Check the historical player filter in `src/filter/matching.rs`. Its damage lookup considers only players still in the game. The damage happened while B was an opponent. Other controls in this family check a change of controller and multiple recipients.

### Angel of Deliverance triggers twice for simultaneous damage

In wave 20f, 2256 reported 2 where 1 was expected after the combat assignment prompt explicitly split Angel of Deliverance's damage across two blockers. The fixture verifies both blockers took damage in a single normal damage step and supplies four graveyard card types for delirium. The Angel should trigger only once. Briarbridge Patrol (8500) now passes with the same split. The difference suggests inspecting how the engine groups simultaneous damage from a single source for triggers without explicit “one or more” wording.

The same run passed Blood Seeker (7097) with the Blood Ogre control resolved from the stack. Both end-step cases above still failed.
