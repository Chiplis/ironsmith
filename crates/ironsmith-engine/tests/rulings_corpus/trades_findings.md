- 22388 Fade Away, 40552 Malfegor and 48483 Perilous Predicament. While other players were still choosing, two of the six, six and ten watched permanents respectively were already gone. These sacrifices should occur simultaneously after choices.
- 11578 Clackbridge Troll and 16682 Desecration Demon. With both opponents offered three creatures and the chooser accepting sacrifices, the source remains untapped. Decline is the control. Added chooser and option diagnostics to pin down whether this is an unrecognized prompt.
- 63433 Structural Collapse. An artifact land plus a separate artifact or land must both be sacrificed if possible. At least one variant left a permanent. Added diagnostic identifying which variant failed.
- 60178 Slow Motion. Enchanted creature vanished where it should survive payment or change of controller. Added variant and decision diagnostics before attribution.
- 67905 Thornplate Intimidator. Replaced a manually indexed trigger with actual ETB and explicitly choose life loss when offered via a menu. Rerun needed.

## Independent wave 20e rerun

Seven failures in 72 checks. No further fixture change indicated.

- 11578 and 16682 both pass when declining. On acceptance, only B was prompted, once for the decision and once to select among three creatures. No C prompt or options menu occurred and the source remained untapped. Both effects are expected to let each opponent choose.
- 22388, 40552 and 48483 reproduced the premature sacrifice observations above. The latter two reached the correct graveyard totals before the timing assertion failed. The error is visible in the battlefield the later chooser sees.
- 60178 paid and unpaid controls passed. When B took control of the creature after A's upkeep trigger was stacked, B was prompted instead of A and the creature was sacrificed. Inspect the binding of “that player” in the resolved trigger.
- 63433 the lone artifact land and artifact land plus separate land controls passed. An artifact land and separate artifact left one permanent. The artifact land is the only land, so it must be sacrificed as land and the separate artifact sacrificed as artifact.
- 67905 passed on rerun.
