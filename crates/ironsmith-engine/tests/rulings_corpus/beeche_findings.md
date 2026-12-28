# Wave 26d independent review

* **7628 Bold Plagiarist.** B's ability places counters on B's creature with both players controlling a Plagiarist. A received zero triggers where one was expected. Added a placement assertion before inspecting the trigger. This failure precedes the check that B should not retrigger when A receives the counters.
* **7699 Bomb Squad.** The no-shield control passed. With a regeneration shield, the creature still left the battlefield. The four damage to its controller was dealt correctly. Rerun checks the shield explicitly.
* **7508 Body Double.** The fixture could not establish the two consecutive copy effects through Vesuvan Shapeshifter. Switched to resolving Body Double as a spell to distinguish an entry helper issue from the copy failure. Morph legality remains untested until both choices work.

Other failures await rerun. Bloodlord's test now copies a Vampire without its own bloodthirst. Bond of Passion and Boneyard Parley supply target assignments. Bonds of Mortality uses the full state-based action check that expires deathtouch markers. Borderland Explorer offers two hand cards per seat to require a real discard choice.
