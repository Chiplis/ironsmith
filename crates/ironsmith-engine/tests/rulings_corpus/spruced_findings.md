* 70882 Ulamog entering from exile received zero counters rather than ten when it was the only exiled card. Check the pre-entry exile snapshot.
* 70965–70966 Umaro did not expose both untargeted modes over 18 deterministic seeds. This sample flags the random mode chooser but cannot prove either mode is impossible.
* 71304 Undiscovered Paradise returned even after leaving and re-entering. The control without a zone change returned as expected. Check whether the delayed return follows stable identity across zone changes.
* 71595 Sandswirl Wanderglyph allowed an attacked player's opponent to cast Opt even while the restriction should still apply. Recheck after refreshing restrictions.
* 71681–71682 Unyielding Gatekeeper's return branch followed original control instead of the changed controller at resolution. Added a control asserting derived control immediately before resolution.
* 70893 and 70894 now use real casting and transformation respectively, 70950 uses engine target assignment, and 71516/71518/71520 distinguish a missing cycling stack entry from a failure resolving it. Await rerun before counting as engine bugs.
