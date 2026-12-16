import unittest
import numpy as np
from jepa_branch_rank import (
    BASE,
    EXPERTS,
    streams,
    current,
    branches,
    choose,
    ranker,
    pick,
    lessons,
)
from jepa_branch_study import train_indices, report


def sample(move=1):
    return dict(
        turn=3,
        base=0,
        choice=move,
        ask="Priority",
        observation="same",
        names=("Pass", "CastSpell"),
        paired=[(0.47, 0.52), (0.36, 0.4)],
    )


class BranchRankTests(unittest.TestCase):
    def test_visible_evidence(self):
        r = sample()
        m = dict(
            index=12,
            **{k: r[k] for k in ("turn", "base", "choice", "ask", "observation")}
        )
        p = dict(
            index=12,
            turn=3,
            choices=[0, 1],
            chosen=1,
            ask=r["ask"],
            names=r["names"],
            observation="same",
            trials=[dict(values=list(v)) for v in r["paired"]],
        )
        d = dict(changes=[m], probes=[p], prompts=14, end=dict(winner=1))
        self.assertEqual(streams(d), {12: r})
        p.update(review={"names": ["late"]})
        d["end"]["winner"] = 0
        self.assertEqual(streams(d), {12: r})
        p["choices"] = [1, 0]
        with self.assertRaises(ValueError):
            streams(d)

    def test_hidden_and_misaligned(self):
        with self.assertRaises(ValueError):
            current(EXPERTS, {BASE: dict(sample(), winner=1)})
        with self.assertRaises(ValueError):
            current(EXPERTS, {BASE: sample(), EXPERTS[1]: dict(sample(), turn=2)})

    def test_no_lookahead(self):
        data = {k: {} for k in EXPERTS}
        data[BASE] = {1: sample()}
        tree = branches(data)
        first = tree[EXPERTS]["ballot"]
        data[EXPERTS[1]] = {11: sample(2)}
        changed = branches(data)
        for i, b in enumerate(first):
            np.testing.assert_equal(
                b["vector"], changed[EXPERTS]["ballot"][i]["vector"]
            )
        self.assertEqual(len(changed), 2)

    def test_drop_dissenters(self):
        data = {k: {} for k in EXPERTS}
        data[BASE] = {1: sample(), 3: sample()}
        data[EXPERTS[1]] = {3: sample(2)}
        answer = choose(branches(data), {}, "plurality")
        self.assertEqual(answer["witness"], EXPERTS[2])
        self.assertEqual([e["options"] for e in answer["events"]], [[1, 0], [2, 0]])

    def test_pair_counts(self):
        data = {k: {} for k in EXPERTS}
        data[BASE] = {2: sample()}
        w = {k: 1 for k in EXPERTS}
        tree = branches(data)
        self.assertEqual(list(lessons(tree, w)), [])
        w[BASE] = 0
        [(x, pos, neg)] = list(lessons(tree, w))
        self.assertEqual((pos, neg), (0, 1))

    def test_likelihood(self):
        x = np.array([[1.0, 1.0], [0.0, 1.0]])
        a = np.array([1.0, 0.5])
        b = np.array([0.0, 0.25])
        w = ranker(x, a, b)
        self.assertTrue((w > 0).all())
        np.testing.assert_allclose(w, ranker(-x, b, a))
        np.testing.assert_allclose(w, -ranker(x, b, a))

    def test_cutoff(self):
        b = current(EXPERTS, {EXPERTS[1]: sample()})
        x = np.zeros_like(b[0]["vector"])
        x[1] = 0.2
        h = {"ranking": x}
        self.assertEqual(pick(b, h, "ranking")[0], 1)
        self.assertEqual(pick(b, h, "guarded")[0], 0)
        x[1] = 1
        self.assertEqual(pick(b, h, "guarded")[0], 1)
        self.assertEqual(pick(b, h, "support")[0], 0)

    def test_duplicate_deck_folds(self):
        games = [
            dict(format=f, seed=j, pair=p)
            for j, (f, p) in enumerate(
                [("a", [0, 1]), ("b", [2, 3]), ("c", [4, 5]), ("a", [1, 0])]
            )
        ]
        self.assertEqual(
            train_indices(games, ["q", "r", "s", "q", "y", "z"], "a"),
            dict(train=[2], test=[0, 3]),
        )

    def test_complete_score(self):
        rows = [
            dict(
                deal=i,
                seat=s,
                matchup=str(i),
                format="f",
                scores={"pick": s, BASE: 1 - s},
                errors={"pick": False},
            )
            for i in range(48)
            for s in (0, 1)
        ]
        result = report(rows, "pick")
        self.assertEqual(result["deal95"], [0.0, 0.0])
        self.assertEqual(result["gained"], 48)
        with self.assertRaises(ValueError):
            report(rows[:-1], "pick")
