### Wave 16c

* 22384 and 22385 Faces of the Past. With one tapped and one untapped Dragon,
  either decision at resolution left both tapped. The compiled trigger contains
  ChooseModeEffect. Check whether choose_trigger_modes selects the branch as
  the trigger goes on the stack, earlier than the ruling permits. The revised
  fixture checks this checkpoint explicitly.
* 6915 Blinding Beam. At least one of two creatures untapped during B's locked
  untap step. The two probes are A's creature under Seedborn Muse and B's
  creature created after the spell resolved. The revised assertions isolate
  each case. Inspect how the second mode's PlayersNextUntapStep restriction
  applies to late entrants and untaps by a different player.
* 75519 and 75521 Winter's Night. A Snow-Covered Island produced one blue
  instead of two before either duration check. The fixture used the special
  action helper and independently drained the pending triggers. Retest via
  the priority loop to distinguish a missed mana trigger from a duration bug.
