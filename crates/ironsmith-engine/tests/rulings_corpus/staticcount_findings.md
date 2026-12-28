### Static counts, wave 15c

* 30789 and 30790 Heroes' Podium gave a 2/2 legendary Witness 3/3 when
  2/2 was expected. The compiled anthem specifies a legendary creature
  filter with "other" for both counts. Inspect whether "other" excludes
  the creature receiving the bonus or the Podium. The two original 2/2
  checkpoints (before a second legend and after the legend rule) had
  identical diagnostics. The revised test checks the lone legend first
  and confirms the other legend left before checking the survivor.
* 19893 Elephant Resurgence created an Elephant for A with 0/0 despite
  one Runeclaw Bear in each player's graveyard. Expected 1/1 even before
  adding a second creature card. Inspect how the granted power/toughness
  ability binds to the tokens created in the per-player loop. The first
  failed assertion precludes a conclusion about later updates.
* 68754 Tishana was a fixture error. Calling the raw state-based action
  helper before matching pending events lost the entry trigger. The
  revised test uses the normal game-loop SBA and trigger queue ordering.
