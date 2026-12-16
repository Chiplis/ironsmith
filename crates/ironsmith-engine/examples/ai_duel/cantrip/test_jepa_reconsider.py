"""Pair support, anti-leakage, rank and isolated effects."""

from pathlib import Path
from types import SimpleNamespace
from unittest import TestCase, skipUnless
from unittest.mock import Mock, patch

if Path("v125-64.pt").exists():
    from jepa_reconsider import options, decide, Reconsider, observe
    from jepa_reconsider_panel import summary, Capture
    from jepa_worlds import fingerprint


@skipUnless(Path("v125-64.pt").exists(), "requires prepared Cantrip environment")
class TestSecondOpinion(TestCase):
    def setUp(self):
        self.row = dict(base=2, x="040000000400", actor=0, turn=3, ask="Priority")
        self.p = dict(
            choices=[2, 0, 3, 1],
            chosen=2,
            index=4,
            observation=fingerprint(self.row),
            trials=[
                dict(salt=7, values=[0.25, 0.30, 0.26, 0.7]),
                dict(salt=3, error="unavailable"),
                dict(salt=12, values=[0.28, 0.29, 0.35, 0.28]),
            ],
        )

    def test_positive_twice_and_rank(self):
        opts = options(self.p)
        self.assertEqual([o["move"] for o in opts], [3, 0])
        self.assertEqual(decide(opts), 3)
        self.assertIsNone(decide(opts, [0, -0.2]))
        self.assertEqual(decide(opts, [0.03, 0.03]), 3)
        self.assertEqual(decide(opts, [0.03, 0.06]), 0)
        with self.assertRaises(ValueError):
            decide(opts, [0.1])
        with self.assertRaises(ValueError):
            decide(opts, [float("nan"), 0.1])
        self.p["trials"][0]["values"][1] = 0.26
        self.assertEqual([o["move"] for o in options(self.p)], [3])

    def test_single_and_repeated_draw(self):
        self.assertEqual(options(dict(self.p, trials=self.p["trials"][:-1])), [])
        self.assertEqual(options(dict(self.p, chosen=3)), [])
        self.p["trials"][-1]["salt"] = 7
        with self.assertRaises(ValueError):
            options(self.p)

    def test_public_only(self):
        for k in [
            "winner",
            "seed",
            "truth",
            "pair",
            "label",
            "sampled_opponent",
            "node",
            "outcome",
        ]:
            with self.assertRaises(ValueError):
                observe(dict(self.row, **{k: 1}))
        obs = observe(dict(self.row, watching=True))
        self.assertEqual(obs, self.row)
        h = Mock()
        h.ask.side_effect = [self.row, dict(self.row, turn=4), dict(winner=1)]
        driver = Capture(h, 1)
        driver.ask("start", 1, 2)
        driver.ask("finish", 2)
        driver.ask("play", 2)
        self.assertEqual(driver.view, dict(self.row, turn=4))

    @patch("jepa_reconsider.predict")
    def test_accepted_move_and_continuation_untouched(self, call):
        main = SimpleNamespace(seat=0, probes=[], cost={}, decide=Mock(return_value=3))
        player = Reconsider(main, object())
        self.assertEqual(player.decide(None, self.row, None, 4), 3)
        main.decide.return_value = 2
        self.assertEqual(player.decide(None, self.row, None, 4), 2)
        call.assert_not_called()

        def probe(*_):
            main.probes.append(self.p)
            return 2

        main.decide.side_effect = probe
        call.return_value = dict(scores=[0, 0.05])
        self.assertEqual(player.decide(None, self.row, None, 4), 0)
        self.assertEqual(self.p["chosen"], 2)
        self.assertEqual(len(player.votes), 1)
        self.assertEqual(main.cost, {})
        self.assertEqual(call.call_args.args[1], self.row)

    def test_matching_unavailable_and_grouped_sampling(self):
        rows = []
        for s, e in enumerate(["rescue", "harm"]):
            rows.append(
                dict(
                    deal=0,
                    seat=s,
                    effect={"1": e, "2": "unavailable"},
                    vote={"search": 1, "jepa": 1, "control": 2},
                )
            )
        r = summary(rows, ["search", "jepa", "control"])
        self.assertEqual(
            r["differences"]["jepa-control"],
            dict(net=0, interval95=[0, 0], disagreements=2),
        )
        self.assertEqual(r["methods"]["control"]["outcomes"], {"unavailable": 2})
        self.assertEqual(r["methods"]["jepa"]["rescued_deals"], 1)
        self.assertNotIn("search-control", r["differences"])
