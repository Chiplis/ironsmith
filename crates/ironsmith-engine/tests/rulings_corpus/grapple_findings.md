### Wave 11b

* 19795–19796 Electropotence paid via an accepting decision maker with
  three red mana available. An entering 3-power lifelink creature grew to
  verified power 5 before resolution. Damage was 3, suggesting trigger-time
  power was used. Later protection and last-known-power branches were not reached.
* 24322 and 24326 Flayer of the Hatebound produced no trigger for another
  creature entering from its controller's graveyard. The test confirmed the
  zone change and drained pending events. Inspect the compiled trigger's
  from-zone and source filters. The same event path produced a trigger with
  Electropotence from hand.
* 73436 Vivien, Arkbow Ranger dealt 4 damage to the first target itself
  (grapple.rs:494) when zero was expected. The fixture binds both choices
  and checks the legal-target count after shroud. Inspect damage receiver
  selection when only the source creature remains a valid target.
