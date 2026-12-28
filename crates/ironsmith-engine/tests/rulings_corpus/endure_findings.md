# Endure asks for a choice while stacking the trigger

Wave 7a examples include Anafenza, Unyielding Lineage (2095), Dusyut
Earthcarver (19105) and Fortress Kin-Guard (24905). The engine stored
chosen modes immediately after putting the trigger on the stack. The choice
of counters or a Spirit belongs at resolution, after the last opportunity
to respond. The timing test still checks for that error. Related tests now
independently check the resulting token or counters after a type change or
removal instead of aborting at the timing assertion.

The cards encode ChooseModeEffect with endure set. Its get_modal_spec in
effects/composition/choose_mode.rs excludes explicit choosers and previously
announced modes, but does not exclude endure. In game_loop/sba_triggers.rs,
triggered_modal_spec feeds this into choose_trigger_modes, which stores
the answer on the stack. At resolution, choose_mode_runtime.rs can reuse
that answer. Compare the nested optional-payment path on Descendant of
Storms, which passed the original pre-resolution assertion before a separate
fixture problem with the payment prompt.

## Independent review of wave 8c

Six noncreature tests (2093, 19103, 24903, 33374, 36778, 55982) passed
the counter branch after the type change, then failed to create a Spirit
when requested at resolution. They retained one permanent instead of two.
The same six cards also preselected mode 0 on the timing tests. This fits
the choice bug above. The test intentionally makes the Spirit decision
after the type change. Descendant of Storms (16652) and Krumar Initiate
(37666) passed both branches. Treat these as overlapping symptoms.

## Warden of the Grove targets itself during endure

Cases 74252 and 74254 gave the other entering permanent zero counters
instead of three, after a type change and after the Warden left play,
respectively. For 74253 the entering permanent left play while Warden
remained. No Spirit appeared, even though the other permanent could no
longer receive counters. The Warden artifact's second triggered ability
has PutCountersEffect targeting Source. Source is the right object to
count counters on for X, but the recipient must be the entering creature.
The fallback in choose_mode_runtime.rs also checks that same incorrect
target for eligibility. This blocks independent verification of last known
information for X in 74254.

## Riot granted by Domri, Chaos Bringer

Case 17828 spent the only available mana, produced by Domri's +1, to cast
a creature that can't have counters placed on it. It entered with zero
counters as expected but the haste assertion failed. Controls 17829 and
17830 pass with counters allowed, including explicit haste choices.
The riot program in cards/builders.rs uses an ordinary two-mode choice.
If the counter option is offered and accepted even when prohibited, the
counter effect can do nothing and the alternative haste effect is lost.
The blocked case chooses the first legal option and should be forced
to get haste. This failure concerns granted riot. Intrinsic riot in
isolation was not checked here.
