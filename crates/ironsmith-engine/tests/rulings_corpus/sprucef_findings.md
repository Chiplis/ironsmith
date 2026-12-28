# Independent review of the V rulings

Wave 27d observed four failure patterns in the following cases.

- 72534, Vengeance Mission. With six quest counters before the enchantment left, the target lost one life as expected. With seven, the target still lost only one life. The death trigger was on the stack before the enchantment left. Check last known counters at resolution.
- 73079, Vincent. In a three-player game, Vincent hit one opponent and left before either trigger resolved. The other opponent stayed at 20 for both six and seven power. Seven should deal seven to that opponent. This points to the power test or damage reference on a departed source.
- 72541 and 72544, Vengeful Archon. The shield protected its controller, yet the selected third player stayed at 20 instead of taking two damage in the first single-hit example or three in combat. The test stops before proving the complete choice of damage allocation. Check how the prevention effect retains and pays out the target-dependent damage.
- 73082, Vindictive Lich. The mode prompt allows a maximum above the number of opponents. In game_loop/sba_triggers.rs, the mode budget supplied to ModesSpec comes from the modal count. A later rejection at target selection is possible. This establishes an overbroad prompt only. Case 73083 now separately tests choosing just the life-loss mode in a three-player game.

The initial failures involving raw zone movement, suspend counter removal, regeneration setup, copy choice and X payment need a rerun with the revised fixtures. They were excluded from the conclusions above.
