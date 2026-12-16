import unittest
from jepa_land_payment import shock, spell, opportunity, choose, proactive

LAND = "Type: Land — Forest Plains\nAs this land enters, you may pay 2 life. If you don't, it enters tapped."
ONE = "Mana cost: {G}\nType: Creature — Elf"
TWO = "Mana cost: {G}{W}\nType: Enchantment"
RED = "Mana cost: {R}\nType: Creature"
INSTANT = "Mana cost: {G}\nType: Instant"


class TestLand(unittest.TestCase):
    def test_color(self):
        self.assertTrue(shock(LAND))
        self.assertFalse(shock(ONE))
        self.assertFalse(shock(LAND.replace("2 life", "3 life")))
        self.assertFalse(proactive(INSTANT))
        self.assertIsNone(spell("Mana cost: {X}{G}\nType: Creature"))
        self.assertEqual(
            opportunity([ONE, TWO, LAND, RED], [{"G"}], {"W", "G"}),
            dict(ready=1, paid=2, unlocked=[1]),
        )
        self.assertEqual(
            opportunity([ONE, TWO], [{"R"}], {"G", "W"}),
            dict(ready=0, paid=1, unlocked=[0]),
        )

    def test_two_payable(self):
        self.assertEqual(
            opportunity([ONE, ONE], [{"G"}], {"G"}), dict(ready=1, paid=2, unlocked=[])
        )
        self.assertEqual(
            opportunity([ONE], [{"G"}], {"G"}), dict(ready=1, paid=1, unlocked=[])
        )
        self.assertEqual(
            opportunity([INSTANT], [], {"G"}), dict(ready=0, paid=0, unlocked=[0])
        )
        self.assertEqual(
            opportunity([RED], [], {"G"}), dict(ready=0, paid=0, unlocked=[])
        )

    def test_gate(self):
        state = dict(life=7, main=True, stack=False, ready=1, paid=2)
        self.assertEqual(choose(state), 1)
        for change in (dict(life=6), dict(main=False), dict(stack=True), dict(ready=2)):
            self.assertEqual(choose(state | change), 0)
