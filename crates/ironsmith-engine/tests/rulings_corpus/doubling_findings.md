Panoptic Projektor (47894 and 47896) produced one trigger for turning a
permanent face up, the same as without the artifact. The compiled
DuplicateMatchingTriggeredAbilities event filter in panoptic-projektor.json
requires face_down=true. PermanentTurnedFaceUpTrigger checks the completed
event snapshot or current object in triggers/other/permanent_turned_face_up.rs.
That permanent is already face up. The control runs with no duplicator and
the second case asks for independent targets on both expected triggers.

Peregrine Dynamo (67346) initially left one Elite Arcanist trigger after
its copy ability resolved. The rerun activates the printed Dynamo through
priority and explicitly selects the original legendary source's trigger.
If targeting fails, the linked costs have not yet been exercised.

Corrections for other fixtures include untapping the attacking Arcanist
before checking its tap cost, selecting the intended Copy Enchantment
donor, designating the commander for the actual player, and using the
Fractured Realm face of Mirror Room directly.
