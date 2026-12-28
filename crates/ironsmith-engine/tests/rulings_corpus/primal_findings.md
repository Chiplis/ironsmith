# Primal Surge repeats the choice without exiling another card

Rows 50117–50119 use a library containing two creatures above an instant
and a land. Accepting twice should put both creatures onto the battlefield,
exile the instant and stop. Declining the second offer should leave the
second creature in exile.

The instrumented run logged the first creature in exile as object 8 at the
first offer. At both the second and third offers it was on the battlefield
as object 9. The next creature, object 6, was still in the library. The
second acceptance produced no zone change. A bounded decision maker stops
the test at the unexpected third offer. The earlier unbounded test timed
out. We did not reach the assertions for ordering both players' triggers.

The compiled catalog entry under web/ui/public/cards/primal-surge.json
places ExileTopOfLibraryEffect and the permanent check outside
RepeatProcessEffect. The repeated sequence contains only the optional
move to the battlefield. Inspect the compiler's choice of which instructions
to repeat. The executor in effects/composition/repeat_process.rs repeats
the supplied sequence.

Reproduce with `python3 scripts/rulings_corpus.py --family primal`.
