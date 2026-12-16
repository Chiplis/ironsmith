import unittest
import numpy as np
from jepa_identity_panel import contrast, check_vote


def sample():
    a = np.arange(2388)
    p = dict(
        y=np.where(a < 201, 1 - 2 * (a % 2), 0),
        group=(a % 406) % 110,
        deal=a % 406,
        seat=a % 2,
        turn=2 + a % 4,
    )
    rows = []
    votes = {}
    for i in range(200):
        info = dict(
            id=i,
            deal=int(p["deal"][i]),
            seat=int(p["seat"][i]),
            turn=int(p["turn"][i]),
            status="veto",
            prompts=2,
        )
        rows.append(dict(info, change=i in (0, 1, 6, 7), updated=True))
        votes[i] = dict(info, accept=dict(symmetric=i in (1, 3, 4, 6)))
    return rows, votes, p


class TestPanel(unittest.TestCase):
    def test_paired(self):
        rows, votes, p = sample()
        r = contrast(rows, votes, p)
        self.assertEqual(
            [r["difference"][k] for k in ("better", "worse", "net", "deals")],
            [2, 2, 0, 4],
        )
        self.assertEqual(r["identity"]["rescues"], 2)
        self.assertEqual(r["history"]["harms"], 2)
        self.assertEqual(r["prompts"], 400)
        self.assertEqual(r, contrast(rows[::-1], votes, p))

    def test_duplicate(self):
        rows, votes, p = sample()
        rows[0] = rows[-1]
        with self.assertRaisesRegex(ValueError, "incomplete"):
            contrast(rows, votes, p)

    def test_no_partial(self):
        rows, votes, p = sample()
        with self.assertRaisesRegex(ValueError, "incomplete"):
            contrast(rows[:-1], votes, p)
        with self.assertRaisesRegex(ValueError, "denominator"):
            contrast(rows, votes, {k: v[:220] for k, v in p.items()})

    def test_wrong_deal(self):
        rows, votes, p = sample()
        rows[0]["deal"] += 1
        with self.assertRaisesRegex(ValueError, "wrong label"):
            contrast(rows, votes, p)

    def test_zero_effect(self):
        rows, votes, p = sample()
        p["y"][[7, 201]] = p["y"][[201, 7]]
        with self.assertRaisesRegex(ValueError, "wrong label"):
            contrast(rows, votes, p)

    def test_other_choice(self):
        q = dict(id=1, seat=1, turn=2, obs="abc", choices=[2, 4])
        v = dict(id=1, seat=1, turn=2, deal=3, eligible=True)
        with self.assertRaisesRegex(ValueError, "different choices"):
            check_vote(
                q, dict(seed=3), dict(observation="abc", choices=[2, 5]), v, None
            )


if __name__ == "__main__":
    unittest.main()
