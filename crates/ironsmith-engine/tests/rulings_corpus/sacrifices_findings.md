# Sacrifice review, wave 14a

5305 and 23296 incorrectly checked the ability source's zone instead of the sacrificed target. 58995 targeted the very Goblin paid as the cost, so damage to B was never expected. The revised tests track the sacrificed object and select B separately for Siege-Gang Commander.

44155 lacked the spell-targeting event required by Myriad Construct. The revised probe submits a targeting event from Shock and checks both normal sacrifice and prior exile of the 6/6 Construct. Both should produce six tokens. The baked token count references the sacrificed object, which may be missing after prior exile. This is a hypothesis pending rerun. No engine failure established from these four initial results.

Wave 15e reached the targeting trigger with Shock underneath it on the stack but the Construct stayed on the battlefield in the normal case. That assertion precedes the prior-exile branch. The independent lastseen case 44155 covers prior exile and reports zero tokens rather than two. Investigate the triggered sacrifice instruction and its dependency on the sacrifice result. Both scenarios address the same ruling.
