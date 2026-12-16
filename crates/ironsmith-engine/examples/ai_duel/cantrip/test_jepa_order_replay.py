import copy, random, unittest
from jepa_order_replay import forecast, shared, verify


def trial(actions, seed):
    return dict(
        salt=seed,
        trace=dict(
            x=[[[v] * 3] for v in actions],
            end=[[False] for v in actions],
            stopped="limit",
            work=[0] * len(actions),
        ),
        values=list(actions),
    )


def probes():
    rng = random.Random("turn-v1:xyz")
    trials = [
        trial(v, rng.getrandbits(56)) for v in ((0.5, 0.494, 0.5), (0.5, 0.61, 0.68))
    ]
    p = dict(
        choices=[1, 4, 2],
        chosen=2,
        trials=trials,
        index=3,
        turn=4,
        ask="A",
        observation="xyz",
        names=["a", "b", "c"],
        hand_history={},
    )
    return p, dict(p, chosen=1, trials=trials[:1])


class TestReplay(unittest.TestCase):
    def test_paired(self):
        p, q = probes()
        self.assertEqual(verify(p, "symmetric", None), (0.0, 2, 6))
        self.assertEqual(verify(q, "original", None), (0.0, 1, 3))
        with self.assertRaisesRegex(ValueError, "early stop"):
            verify(q, "symmetric", None)
        with self.assertRaisesRegex(ValueError, "draw order"):
            verify(p, "original", None)
        p["chosen"] = 4
        with self.assertRaisesRegex(ValueError, "action"):
            verify(p, "symmetric", None)

    def test_corruption(self):
        p, q = probes()
        p["trials"][1]["values"][2] = 0.67
        with self.assertRaisesRegex(ValueError, "rerating"):
            verify(p, "symmetric", None)
        q["trials"][0]["salt"] += 1
        with self.assertRaisesRegex(ValueError, "draw order"):
            verify(q, "original", None)

    def test_shared(self):
        p, q = probes()
        record = dict(
            games=dict(
                symmetric=dict(probes=[p], end={}),
                original=dict(probes=[copy.deepcopy(q)], end={}),
            ),
            shared_draws=1,
            first_difference=3,
            verified=["symmetric", "original"],
        )
        self.assertEqual(shared(record), 1)
        p["trials"][0]["salt"] += 2
        with self.assertRaisesRegex(ValueError, "different hidden"):
            shared(record)

    def test_forecast(self):
        w = [[0] * 3] * 5
        t = dict(
            x=[[[i / 10] * 3 for i in range(5)], [[0.5] * 3] * 5],
            end=[[False] * 5, [False] * 5],
            work=[1, 2],
            stopped=None,
        )
        self.assertAlmostEqual(forecast(t, w, 2)[0], 0.2)
        t["end"][1][-1] = True
        self.assertAlmostEqual(forecast(t, w, 2)[0], 0.4)
        t["end"][0][-2] = True
        with self.assertRaisesRegex(ValueError, "terminal"):
            forecast(t, w, 2)

    def test_capped(self):
        t = dict(
            x=[[[i / 10] * 3 for i in range(4)], [[0.5] * 3] * 4],
            end=[[False] * 4, [False] * 4],
            work=[1, 2],
            stopped="limit",
        )
        self.assertEqual(forecast(t, None, 2), [0.1, 0.5])
        t["end"][1][2:] = [True] * 2
        self.assertEqual(forecast(t, None, 2), [0.2, 0.5])


if __name__ == "__main__":
    unittest.main()
