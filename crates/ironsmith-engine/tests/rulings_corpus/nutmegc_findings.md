Wave 24g
- Purgatory 50831 charged the new controller 2 life but returned the creature under its original controller. The control where the original controller pays passed.
- Pulmonic Sliver 50771 moved both creatures to the library, but reversing the decision maker's order did not change the result.
- Prowl 50629 did not put its draw trigger on the stack after casting the exiled card while Prowl remained on the battlefield.
- Psychic Battle 50671 and Puca's Mischief 50755 need verification after registering both split faces and moving the refusal of exchange to resolution. Proud Wildbonder and Pyrokinesis now assign damage explicitly. Two Akroma's Vengeance fixtures used the wrong catalog path.

The full rerun of 50755 left an empty stack with a creature controlled by
each player, both of mana value zero. The test tried to inspect the first
stack entry. Its index error is a fixture diagnostic, not an engine crash.
The exchange refusal and missing-opponent controls were never reached.
