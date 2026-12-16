"""Check decision isolation, ranking, off-policy replay and actual frozen fixtures."""

import json, os, unittest
from pathlib import Path
from unittest.mock import Mock, patch
import torch

from jepa_distance import ARMS, forecast, rank, public, weights
from jepa_card_player import CardPlayer
from jepa_compound import rollout, schedule, summarize, menu, choose
from jepa_frontier import load
from jepa_worlds import read, fingerprint


def view(actor=0, turn=1, tag=0):
    return dict(
        actor=actor,
        turn=turn,
        ask="Priority",
        base=0,
        x=bytes([4, 0, 0, 1, 3, 0, tag]).hex(),
    )


def root(r):
    return dict(
        index=0,
        turn=r["turn"],
        seat=r["actor"],
        ask=r["ask"],
        base=r["base"],
        move=1,
        observation=fingerprint(r),
    )


def second(r):
    return dict(
        actor=r["actor"],
        turn=r["turn"],
        ask=r["ask"],
        base=r["base"],
        observation=fingerprint(r),
        picks=dict(distance=2, value=1, uniform=2),
    )


def host(*rows):
    h = Mock()
    h.ask.side_effect = list(rows) + [dict(winner=0)]
    return h


class TestProbe(unittest.TestCase):
    def test_rank_inputs(self):
        for key in (
            "truth",
            "pair",
            "end",
            "seed",
            "winner",
            "outcome",
            "sampled_opponent",
        ):
            with self.assertRaises(ValueError):
                public(dict(view(), **{key: 0}))
        with self.assertRaises(ValueError):
            forecast(None, 1, [(view(), 1)])
        with self.assertRaises(ValueError):
            forecast(None, 0, [(view(), 0)])
        with self.assertRaises(ValueError):
            rank([dict(distance=1, value=2, won=True)], ["a"])
        scores = [dict(distance=0.1, value=0.5), dict(distance=0.4, value=-0.2)]
        r = rank(scores, ["a", "b"])
        self.assertEqual(r["distance"], [1, 0])
        self.assertEqual(r["value"], [0, 1])
        self.assertEqual(r["uniform"], rank(scores[::-1], ["a", "b"])["uniform"])

    def test_menu(self):
        with patch("jepa_compound.describe", side_effect=lambda r, i, n: n[i]):
            self.assertEqual(menu(view(), ["a", "b", "b"]), [1])
            self.assertEqual(menu(view(), ["a", "a", "a"]), [])
            self.assertEqual(menu(dict(view(), ask="Other"), ["a", "b", "c"]), [])

    def test_follow_reached(self):
        first = view()
        other = view(1)
        reached = view(0, 3, 1)
        h = host(first, other, reached, view())
        spy = Mock(side_effect=second)
        locked, end = rollout(h, dict(seed=123), root(first), spy)
        spy.assert_called_once_with(reached)
        self.assertEqual(end["winner"], 0)
        self.assertEqual(locked["index"], 2)
        self.assertEqual(
            [c.args for c in h.ask.call_args_list],
            [("start", 123, 2), ("finish", 1), ("play", 0), ("play", 2), ("play", 0)],
        )
        copy = host(first, other, reached, view())
        rollout(copy, dict(seed=123), root(first), None, locked, "value")
        self.assertEqual(copy.ask.call_args_list[3].args, ("play", 1))
        with self.assertRaises(ValueError):
            rollout(
                host(first, other, view(0, 3, 2)),
                dict(seed=123),
                root(first),
                None,
                locked,
                "value",
            )
        with self.assertRaises(ValueError):
            rollout(
                host(first, other), dict(seed=123), root(first), None, locked, "value"
            )
        with self.assertRaises(ValueError):
            rollout(
                host(first, other, view(1, 3, 1)),
                dict(seed=123),
                root(first),
                None,
                locked,
                "value",
            )

    def test_horizon(self):
        selector = Mock()
        self.assertIsNone(
            rollout(
                host(view(), view(1), view(0, 4)), dict(seed=1), root(view()), selector
            )[0]
        )
        selector.assert_not_called()
        with self.assertRaises(ValueError):
            rollout(host(view(tag=2)), dict(seed=1), root(view()), selector)

    def test_overlap(self):
        rows = [
            dict(deal=i, trial=0, source="ref", ranks=dict.fromkeys(ARMS, 1))
            for i in range(25)
        ]
        jobs = schedule(rows)
        self.assertEqual(len(jobs), 25)
        self.assertEqual(tuple(jobs[0][2]), ARMS)
        with self.assertRaises(ValueError):
            schedule(rows[:-1])
        data = [
            dict(
                plays=1,
                cpu=1,
                second=None,
                deal=3,
                first=list(ARMS),
                results=dict.fromkeys(ARMS, "rescue"),
            )
        ] * 2
        self.assertEqual(summarize(data)["both"]["uniform"]["rescued_deals"], 1)


@unittest.skipUnless(
    os.getenv("JEPA_DISTANCE_FIXTURES"), "needs original training assets"
)
class TestDecision(unittest.TestCase):
    def test_real_ranking(self):
        torch.set_num_threads(1)
        a = Path(os.environ["JEPA_DISTANCE_FIXTURES"])
        net = CardPlayer(None, weights(a)).net
        fixtures = load(a / "distance/ranking.json")
        trials = load(a / "distance/result.json")["rows"]
        self.assertEqual(len(schedule(trials)), 72)
        self.assertEqual(len(trials), 725)
        for f in [
            fixtures[0],
            next(row for row in fixtures if row["seat"] != fixtures[0]["seat"]),
        ]:
            i = f["deal"]
            j = f["order"]["distance"][0]
            intervention = read(a / "reach" / f"{i:03}-{j:02}.json.gz")["action"]
            row = read(a / "dev" / f"{i:03}.json.gz")["rows"][intervention["index"]]
            actual = forecast(net, f["seat"], [(row, intervention["move"])])[0]
            for k, score in actual.items():
                self.assertAlmostEqual(score, f["scores"][j][k], places=5)
            proposal = choose(net, row, ["unknown"] + load(Path("names.json")))
            self.assertTrue(
                all(
                    i != row["base"] and i in proposal["options"]
                    for i in proposal["picks"].values()
                )
            )


if __name__ == "__main__":
    unittest.main()
