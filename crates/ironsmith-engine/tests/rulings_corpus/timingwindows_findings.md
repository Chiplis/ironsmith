# Timing windows to recheck

- Time Elemental 68632. The normal sacrifice deals 5 to A. Transferring control to B before the delayed trigger leaves it in play as expected, but A remains at 20. The compiled damage target is SourceController inside ExecuteWithSourceEffect. The original trigger controller must still take damage. The updated failure output includes B's life.
- Treacherous Urge 69609. During the end step, B has exactly one creature card in hand and A accepts the optional movement. The card never reaches the battlefield, preventing the delayed sacrifice check. In the deployed definition the optional MoveToZoneEffect filters creatures in Battlefield instead of the revealed hand.
- Ephara 21039. After a previous upkeep test the following empty turn still produced a trigger. A more specific control now checks entry history and the trigger's identity.
- Elspeth Conquers Death 20064 / 20068, Single Combat 59375 and Teferi 65685 / 65686 returned unrestricted actions or allowed phasing in early. Repeat after refreshing restrictions, using the turn and player in the diagnostic to distinguish a missing initial restriction from premature expiry. Elspeth's compiled increase includes an opponent casting filter as well as a player restriction.

The other initial failures lacked attack declaration history or relied on a nullable stack ability index. The fixtures now declare attackers and blockers through the game loop and compare trigger identities.
