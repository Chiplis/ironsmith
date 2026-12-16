import unittest
import numpy as np
from jepa_cost_gate import decision, payment, inventory, compare, BATTLE


class Gate(unittest.TestCase):
    def test_both_routes(self):
        self.assertEqual(payment(["U/P"], [], 3), "switch")
        self.assertEqual(payment(["U/P"], [{"U"}], 3), "mana")
        self.assertEqual(payment(["U/P"], [{"R"}], 2), "life")
        self.assertEqual(payment(["1", "W/P"], [], 20), "generic")
        self.assertEqual(payment(["1", "W/P"], [{"W"}], 20), "switch")
        self.assertEqual(payment(["1", "W/P"], [{"W"}, {"R"}], 20), "mana")
        self.assertEqual(payment(["U/P", "G/P"], [{"G"}], 20), "unsupported")

    def test_visible_sources(self):
        data = dict(
            kind=np.array([[1, 2, 2, 3, 3, 3, 3, 3]]),
            nums=np.zeros((1, 8, 90)),
            cats=np.zeros((1, 8, 10)),
            card=np.array([[0, 0, 0, 1, 2, 3, 4, 5]]),
        )
        c = data["cats"][0]
        c[3:, 0] = BATTLE
        c[3:, 2] = 1
        c[4, 2] = 2
        v = data["nums"][0]
        v[1, 18] = 1
        v[1, 7] = 2 / 8
        v[2, 8] = 1
        v[5, 76] = 1
        v[6, 5] = v[6, 77] = 1
        texts = [
            "",
            "Type: Land — Forest",
            "Type: Land — Mountain",
            "Type: Land — Plains",
            "{T}: Add {B}.",
            "{T}: Add {C}.",
        ]
        self.assertEqual(inventory(data, 0, texts), [{"U"}, {"U"}, {"G"}, {"C"}])
        with self.assertRaises(ValueError):
            inventory(data, 1, texts)

    def test_private(self):
        with self.assertRaises(ValueError):
            decision({"actor": 0}, {"truth": 1}, [], set())

    def test_all_cases_including_abstentions(self):
        def row(job, win, other):
            return dict(
                case=dict(job=job, seat=1),
                original=dict(end=dict(winner=win)),
                alternate=dict(end=dict(winner=other)),
            )

        r = compare(
            [row(2, 1, 0), row(2, 0, 1), row(4, 1, 1)],
            [dict(choice=i) for i in (0, 1, 0)],
        )
        self.assertEqual(r["wins"], dict(original=2, gated=3, alternate=2))
        self.assertEqual(r["matchups"], 2)
        self.assertEqual(r["against_original"]["mean"], 1 / 3)
        self.assertEqual(r["against_alternate"]["gain"], 1)
