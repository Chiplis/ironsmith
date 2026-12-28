### Kinzu of the Bleak Coven (36911)

The token dealt one combat damage. The attacker gained one life from lifelink and the defender lost one life, satisfying the specific lifelink clause. The defender gained zero poison counters, although Kinzu’s token also has toxic 1. This is a related token or damage bug. Check the copy exception and toxic extraction in combat damage processing.

### Kodama of the Center Tree (37282, 37283)

With Kodama as the sole Spirit, the engine computed power one and detected its death trigger but left the stack empty. A one-mana Spirit was already in the graveyard and should be legal under soulshift 1 based on the pre-death count. Both tests reach this failure before the five-Spirit self-return check.

### Kitsune Palliator (37069)

Wave 24h confirmed the public tap ability put targets on the stack. This should be an untargeted effect applying to each creature and each player present at resolution. The earlier attempt to resolve with no targets failed validation. The targeting error prevents testing the later entrant and animation controls.
