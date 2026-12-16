import unittest
import numpy as np
from jepa_trick_duels import (
    available,
    prefix,
    compare,
    win,
    required,
    report,
    verify_paths,
    LIMIT,
)


class TestLineComparison(unittest.TestCase):
    def test_stopping(self):
        edits = [dict(index=i, turn=t) for i, t in enumerate([2, 2, 2, 3, 4, 4])]
        self.assertEqual(prefix("game", edits), edits)
        self.assertEqual(prefix("turn", edits), edits[:3])
        self.assertEqual(prefix("once", edits), edits[:1])
        self.assertFalse(available("game", edits * LIMIT, 24))

    def test_unknown(self):
        with self.assertRaisesRegex(ValueError, "unknown"):
            available("other", [], 1)

    def test_scoring(self):
        c = dict(seat=1)
        low = dict(end=dict(error="bad"))
        win1 = dict(end=dict(winner=1))
        self.assertEqual(win(c, low), 0)
        self.assertEqual(win(c, win1), 1)
        self.assertEqual(win(c, dict(end=dict(winner=None))), 0)
        data = dict(runs={"game": low, "once": win1}, teacher=low)
        self.assertEqual(required(1, c, data), ["game", "once", "teacher"])
        data["runs"]["once"] = low
        self.assertFalse(required(1, c, data))
        self.assertTrue(required(0, c, data))

    def test_no_partial(self):
        with self.assertRaisesRegex(ValueError, "partial"):
            report([], [], None, {})
        with self.assertRaisesRegex(ValueError, "trajectory"):
            verify_paths({}, dict(runs={}, use={}))

    def test_cluster(self):
        diff = np.array([1, 1, 1, -1])
        r = compare(diff, [1, 1, 1, 2], 0)
        self.assertEqual((r["mean"], r["gained"], r["lost"]), (0.5, 3, 1))
        self.assertEqual(r["interval95"], [-1, 1])
        self.assertEqual(compare(diff, [1, 1, 1, 1], 0)["interval95"], [0.5, 0.5])


if __name__ == "__main__":
    unittest.main()
