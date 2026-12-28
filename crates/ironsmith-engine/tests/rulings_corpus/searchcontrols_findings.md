Three production definition problems are visible independently of the
failed assertions in the wave 16 run.

* Bogbrew Witch (7556) left the requested card in the library. Its catalog
  filter has the single name "festering newt or bubbling cauldron". Both
  real cards are supplied to the rerun.
* Lotuslight Dancers (39722 and 39723) put one card into the graveyard
  when asked for two. The catalog has one search with max=1 and a union
  of three color filters. The two black-green cards are distinct, so one
  can fill each of two slots. The second fixture uses separate colors.
* Burning-Rune Demon (9104) declined the search and still produced a
  shuffle trigger. The spell's compiled ETB program has a final
  ShuffleLibraryEffect outside the conditional for accepting the search.

Reap Intellect explicitly instructs a shuffle after its search loop. Day's
Undoing is now resolved on the opponent's turn to avoid suppressing pending
triggers on turn termination. Emergent Ultimatum tests the stipulated one
card. Opposition Agent now selects the latest controller's play permission
in the separate replacement prompt.
