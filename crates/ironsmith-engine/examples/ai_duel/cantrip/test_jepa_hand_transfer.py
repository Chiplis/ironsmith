import unittest
import numpy as np
from jepa_hand_transfer_report import draws, keys, predict, score
from jepa_hand_sampler import multiplicity
from jepa_hand_transfer import panel


class TestTransfer(unittest.TestCase):
    def test_multiplicity(self):
        v = dict(names=[2, 1], copies=np.array([3, 2]))
        truth = np.array([2, 0])
        problem = draws(v, truth, dict(a=1.0, b=2.0), ["", "a", "b"])
        self.assertEqual(problem[1], 4.0)
        answer, err = score([problem], np.array([multiplicity(v["copies"], truth)]))
        self.assertAlmostEqual(np.exp(answer[0]), 6 / 8 * 4 / 6)
        self.assertLess(err, 1e-5)
        with self.assertRaises(ValueError):
            draws(v, np.array([4, 0]), dict(a=1.0, b=2.0), ["", "a", "b"])

    def test_keys(self):
        c = dict(
            queries=[dict(seat=s, turn=t) for s, t in ((0, 3), (0, 3), (0, 4), (1, 3))]
        )
        self.assertEqual(keys(c), {(0, 3), (0, 4), (1, 3)})

    def test_opponent_hidden(self):
        class Fake:
            def predict(self, mem, row):
                mem.append(row)
                return dict(frames=[row["x"]], mode="model")

        mem = []
        for other in ("secret", "changed"):
            predict(dict(x=[other, "mine"], turn=2), 1, mem, [Fake(), Fake()])
        self.assertEqual(
            mem, [dict(actor=1, turn=2, x="mine", base=0, ask="boundary")] * 4
        )

    def test_disjoint(self):
        jobs = [
            dict(pair=[i, i + 396], seeds=[1000 + i, 2000 + i], format="test")
            for i in range(396)
        ]
        jobs += [
            dict(pair=j["pair"][::-1], seeds=[3000 + i], format="test")
            for i, j in enumerate(jobs)
        ]
        cases = []
        for i in range(123):
            k = 192 + i % 74
            cases.append(
                dict(
                    file=k,
                    position=i // 74,
                    seed=jobs[k]["seeds"][i // 74],
                    pair=jobs[k]["pair"],
                    format="test",
                    queries=[{}] * (1 + (i < 78)),
                )
            )
        self.assertEqual(len(panel(cases, jobs)), 384)
        jobs[397]["seeds"] = [cases[-1]["seed"]]
        with self.assertRaisesRegex(ValueError, "exposed"):
            panel(cases, jobs)
        jobs[397]["seeds"] = [3001]
        cases[2]["pair"] = cases[2]["pair"][::-1]
        with self.assertRaises(ValueError):
            panel(cases, jobs)


if __name__ == "__main__":
    unittest.main()
