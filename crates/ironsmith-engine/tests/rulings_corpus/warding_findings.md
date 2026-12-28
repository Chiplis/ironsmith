### Warding rerun in wave 21f

* **14302, Crypsis.** A creature card owned by the opponent in the graveyard remains a legal ability source for targeting the protected creature. Battlefield creature controls, including a multicolored creature, were rejected. Instant and sorcery controls were allowed. Check the `ProtectionFrom::Permanents` filter in `src/targeting/computation.rs` for zone and controller restrictions when the source has an owner but no controller. The test stops at illegal targeting, so the damage prevention clause for graveyard sources remains unverified.
* **26063, Gatta and Luzzu.** A real entry trigger applied to a 2/5 prevented two damage and added two counters in the control game. With unpreventable damage, two damage were correctly marked but zero counters were added. The ruling requires two counters. Check the additional effects of prevention in `src/prevention.rs` under rule 615.12.
* **68415, Thundermaw Hellkite.** The real entry trigger tapped an opposing flyer when it took one damage. Preventing that damage left the flyer untapped. The ruling still requires tapping it. Check the set tracked as `damaged_0` in `src/cards/builders/tests/shard_23.rs`. The test covers prevention only.

Magma Pummeler (40293) passed after dealing the damage via a stack entry and preserving the trigger queue through state-based actions.
