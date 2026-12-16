from jepa_land_pairs import compare, follow
import unittest


class Pairs(unittest.TestCase):
    def test_paired_credit(self):
        def make(a, b, s, pair, pay, teacher=0):
            return dict(
                seed=s,
                pair=pair,
                choice=pay,
                base=teacher,
                decline=dict(win=a, next_life=20, casts=[]),
                pay=dict(win=b, next_life=18, casts=[3]),
            )

        rows = [
            make(0, 1, 1, [2, 3], 1),
            make(1, 0, 1, [2, 3], 0),
            make(1, 0, 2, [4, 5], 1, 1),
        ]
        r = compare(rows, 47)
        self.assertEqual((r["matchups"], r["deals"], r["decisions"]), (2, 2, 3))
        self.assertEqual(r["wins"], dict(decline=2, pay=1, rule=2, teacher=1))
        self.assertEqual(r["rule_vs_decline"]["mean"], 0)
        self.assertEqual(r["rule_vs_decline"]["gained"], 1)
        self.assertEqual(r["rule_vs_pay"]["lost"], 0)
        self.assertEqual(r["rule_vs_teacher"]["mean"], 1 / 3)
        self.assertEqual(r["life_difference"], {"-2": 3})
        self.assertEqual(r["attempts"]["pay"]["pay_only"], 2)
        self.assertEqual(r["rule_vs_decline"]["interval95"], [-1, 0.5])

    def test_stop(self):
        rows = [
            dict(turn=2, actor=0, ask="ChooseTarget", life=[17, 16]),
            dict(turn=3, actor=1, ask="Priority", life=[19, 18]),
        ]
        r = follow(rows, {"winner": None}, 1, 2)
        self.assertIsNone(r["next_life"])
        self.assertEqual(r["win"], 0)
        self.assertTrue(r["draw"])
        self.assertEqual(follow(rows, {"winner": 0}, 0, 2)["next_life"], 17)
