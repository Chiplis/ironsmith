"""Visible-menu and evaluation invariants for the two-turn planner."""

import unittest
from jepa_commitment import card, decide, choose, schedule, packages, ready
from jepa_commitment_duels import report, vote

FOREST = card("Green", "Type: Basic Land — Forest")
TAPPED = card("Pair", "Type: Land — Plains Island\nThis land enters tapped.")
ISLAND = card("Blue", "Type: Basic Land — Island")
BLEND = card("Blend", "Type: Land\n{T}: Add {G} or {U}.")
BEAR = card("Bear", "Mana cost: {1}{G}\nType: Creature")
ELF = card("Elf", "Mana cost: {G}\nType: Creature\n{T}: Add {G}.")
FISH = card("Fish", "Mana cost: {U}\nType: Creature")
COUNTER = card("Counter", "Mana cost: {U}{U}\nType: Instant\nCounter target spell.")


class Planning(unittest.TestCase):
    def test_mana_is_consumed(self):
        self.assertEqual(COUNTER.category, "counter")
        self.assertNotIn((0, 1), list(packages((ELF, FISH), (BLEND.colors,))))
        self.assertIn(
            (0, 1), list(packages((ELF, FISH), (BLEND.colors, FOREST.colors)))
        )
        self.assertNotIn(
            (0, 1),
            list(
                packages((ELF, COUNTER), (BLEND.colors, FOREST.colors, FOREST.colors))
            ),
        )

    def test_tapped_land_unlocks_next_turn(self):
        lands = [FOREST, TAPPED]
        # There is already one untapped blue. The second arrives tapped.
        args = (
            [COUNTER],
            lands,
            (ISLAND.colors,),
            (ISLAND.colors,),
            1,
            [(3, "land", 0), (5, "land", 1)],
            3,
        )
        self.assertIsNone(choose(*args, "one"))
        self.assertEqual(choose(*args, "two")["choice"], 5)
        self.assertFalse(ready(TAPPED, 0))

    def test_accelerator_only_on_following_turn(self):
        plan = schedule(
            (ELF, BEAR), (), (FOREST.colors,), (FOREST.colors,), 1, None, "two"
        )
        self.assertNotIn(1, plan)
        self.assertEqual(plan[0][1:], ((0,), (1,)))
        self.assertNotIn(0, plan[0][2])

    def test_do_not_double_count_land(self):
        p = schedule((COUNTER,), (ISLAND,), (), (), 0, 0, "two")
        self.assertEqual(p[None], (0.0, (), ()))
        p = schedule((COUNTER,), (ISLAND, ISLAND), (), (), 0, 0, "two")
        self.assertEqual(p[None][2], (0,))

    def test_ties_retain_the_teacher(self):
        self.assertIsNone(
            choose(
                [FISH],
                [ISLAND, ISLAND],
                (),
                (),
                0,
                [(0, "land", 0), (1, "land", 1)],
                1,
                "two",
            )
        )

    def test_reject_labels_and_opponent(self):
        row = dict(actor=0, ask="Priority", turn=1, x="", base=0)
        for k in (
            "seed",
            "truth",
            "winner",
            "pair",
            "sampled_opponent",
            "end",
            "label",
            "outcome",
        ):
            with self.assertRaises(ValueError):
                decide(dict(row, **{k: 1}), "two")
        self.assertIsNone(vote(row, 1, "two", 0))
        self.assertIsNone(decide(dict(row, turn=13), "two"))

    def test_full_deal_denominator(self):
        items = []
        for i in range(48):
            for s in (0, 1):
                base = dict(winner=0)
                if i == 0:
                    base = dict(error="failure")
                end = dict(winner=1) if i == 1 else base
                items.append(
                    dict(
                        deal=i,
                        seat=s,
                        teacher=base,
                        cpu=0.0,
                        rows=dict(
                            one=dict(end=base, changes=[]),
                            two=dict(end=end, changes=[]),
                        ),
                    )
                )
        result = report(items)
        self.assertEqual(result["stats"]["two"]["wins"], 47)
        self.assertEqual(result["stats"]["two"]["errors"], 2)
        self.assertEqual(result["vs_one"]["gained"], 1)
        self.assertEqual(result["vs_one"]["lost"], 1)
        self.assertEqual(result["vs_one"]["interval95"], [0, 0])
        with self.assertRaises(ValueError):
            report(items[:-1])
