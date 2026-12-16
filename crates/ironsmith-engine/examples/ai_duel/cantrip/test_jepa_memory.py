"""Causal replay checks for same-turn memory on real development menus."""

import unittest, os, json
from pathlib import Path
import numpy as np
from jepa_memory import (
    Memory,
    visible_row,
    prefix,
    load,
    action,
    target_status,
    validate,
    sha,
)


@unittest.skipUnless("MEMORY_RUN" in os.environ, "requires archived development games")
class History(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.a = Path(os.environ["MEMORY_RUN"])
        cls.d = load(cls.a / "dev/000.json.gz")["rows"]
        cls.pre = visible_row(cls.d[79])
        cls.now = visible_row(cls.d[80])
        assert (
            cls.pre["actor"] == cls.now["actor"] == 1
            and cls.now["ask"] == "ChooseTarget"
        )

    def test_selected_cast_and_pass(self):
        m = Memory(1)
        self.assertIsNone(m.before(self.pre))
        m.remember(self.pre, self.pre["base"])
        prior = m.before(self.now)
        self.assertEqual(prior[4], 2)
        self.assertEqual(target_status(self.now), 1)
        self.assertEqual(prior[3], prior[0][3] + self.pre["base"])
        other = Memory(1)
        other.remember(self.pre, prior[2] - prior[0][3])
        self.assertIsNone(other.before(self.now))

    def test_order_and_reset(self):
        s = self.pre["actor"]
        m = Memory(s)
        m.remember(self.pre, self.pre["base"])
        self.assertIsNone(m.before(dict(self.now, turn=self.now["turn"] + 1)))
        with self.assertRaises(ValueError):
            m.before(dict(self.now, turn=self.now["turn"] - 1))
        with self.assertRaises(ValueError):
            m.remember(self.pre, 255)
        with self.assertRaises(ValueError):
            m.before(dict(self.now, actor=0))
        with self.assertRaises(ValueError):
            m.before(dict(self.now, ask="Priority"))
        for k in ("truth", "winner", "seed", "sampled_opponent", "outcome", "end"):
            with self.assertRaises(ValueError):
                m.remember(dict(self.pre, **{k: None}), 0)

    def test_causal_join(self):
        for s in (0, 1):
            m = Memory(s)
            for k, r in enumerate(self.d):
                if r["actor"] != s:
                    continue
                idx, ctx = prefix(self.d[:k], r)
                self.assertLess(idx, k)
                self.assertEqual(ctx, m.before(r))
                m.remember(r, r["base"])

    def test_opponent_menu_never_encoded(self):
        foreign = dict(actor=0, turn=self.pre["turn"], x="invalid", truth=True)
        idx, ctx = prefix([self.pre, foreign], self.now)
        self.assertEqual(idx, 0)
        self.assertEqual(ctx, action(self.pre, 1, self.pre["base"]))


class Cache(unittest.TestCase):
    def test_corruption(self):
        z = dict(
            meta=np.array([[2, 1, 2, 1], [4, -1, 0, 0]]),
            ids=["a", "b"],
            prior_ids=np.array(["a", ""]),
            plan="ok",
            prior_slots=np.array([[2, 3], [-1, -1]]),
            jepa=np.zeros((2, 2, 128)),
            control=np.ones((2, 2, 128)),
        )
        z["control"][1] = 0
        validate(z, "ok")
        with self.assertRaises(ValueError):
            validate(z, "bad")
        z["meta"][0, 1] = 2
        with self.assertRaises(ValueError):
            validate(z, "ok")
        z["meta"][0, 1] = 1
        z["jepa"][1] = 0.1
        with self.assertRaises(ValueError):
            validate(z, "ok")


if __name__ == "__main__":
    unittest.main()
