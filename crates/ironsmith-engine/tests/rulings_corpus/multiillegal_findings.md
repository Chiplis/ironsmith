# Multiple targets

- **55171, Run Away Together.** Target validation did not reject both creatures when both came under the same player's control before resolution. The fixture now verifies the current controller of each before checking legality.
- **63647, Suffer the Past.** Resolution reported a missing iterated player. Even the legal control must exile the two cards, drain two life and gain two. When only the targeted player becomes illegal, the caster still gains life and exiles the legal cards. The error prevents confirming the latter branch.
- **48675, Phantasmal Form.** The no-target draw control passed. A legal target received the expected 3/3 but not the Illusion subtype. This is a separate characteristic issue encountered before reaching the all-illegal draw check.
- **9700, Capricious Efreet.** No target was destroyed in a branch with at least one legal target. The fixture now uses an actual upkeep trigger and identifies the affected mask. Pending confirmation.
- **47444, Outmuscle.** The printed targeting requirements rejected the legal friendly/enemy pair before resolution. The fixture now attempts a funded cast to distinguish an announcement defect from manual binding. Pending confirmation.
