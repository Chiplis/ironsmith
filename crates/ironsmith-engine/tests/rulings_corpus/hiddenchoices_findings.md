## Hidden choice review, wave 21d

* Booby Trap 7848–7852. Naming Opt is requested on entry, with no separate stack entry. Drawing Opt, Island and Opt caused three stack entries instead of two. The compiled trigger wraps the chosen name in a condition. The additional reveal check in 7851 finds no public reveal for one of the drawn cards via prompt or CardRevealedEvent. The focused rerun uses only matching draws for sacrifice and countering, retaining the mixed sequence in 7851. Do not count separate sacrifice bugs from the original stack-count discrepancy.
* Candles of Leng 9583. With no matching card in the graveyard the expected draw stops at an IncompleteEvidence error. The compiled same-name condition refers to an unbound tag __it__. The reveal program binds a different generated name.
* Gollum, Scheming Guide 28039. Empty library at resolution, recorded opponent guess, no attempted empty draw. Either guess ought to be wrong and result in a draw attempt. Both nonempty controls (28040–28041) now pass after correcting the guess labels.
* Gathering Stone and Sarinth Steelseeker pass after the fixture accepted the additional generic choice prompt.
