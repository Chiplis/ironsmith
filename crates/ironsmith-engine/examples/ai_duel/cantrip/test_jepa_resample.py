"""Prove the shared path is equivalent to separate requests for each player."""

import unittest
from unittest.mock import patch
import numpy as np
from jepa_resample import compare, query, verify, JointPath, SELECTIVE, FIVE
from jepa_extension_player import sample
from test_jepa_extension import fixture, model
from test_jepa_extension_player import MockHost


class Branches(MockHost):
    def ask(self, cmd, *args):
        if cmd == "path_until" and args[1] == 5:
            start = self.at
            self.at = min(5, len(self.layers))
            return dict(
                boundaries=self.layers[start : self.at],
                stopped="paused" if self.at == 5 else self.stop,
                work=[self.at] * 2,
            )
        return super().ask(cmd, *args)


def encode(_, reply, *args, **kwargs):
    x = np.asarray(reply["boundaries"]).transpose(1, 0, 2)
    return dict(
        x=x.tolist(), end=np.zeros(x.shape[:2], bool).tolist(), stopped=reply["stopped"]
    )


class ResampleTest(unittest.TestCase):
    def setUp(self):
        self.plan = dict(
            controller=fixture()[2],
            fixed=model(5),
            screen=dict(rule="guide", cutoff=0.08),
        )
        self.row = dict(base=0, actor=1, turn=7, x="040000030200")

    @patch("jepa_extension_player.encode", encode)
    def test_prefixes(self):
        for size in (1, 2, 3, 4, 5, 6, 8, 9):
            for diff in (0, 0.01, 0.3):
                layers = np.full((size, 2, 3), 0.4)
                layers[:, 1] += diff

                def host():
                    return Branches(layers.tolist(), "short")

                h = JointPath(host(), True)

                def take(actor):
                    return sample(
                        actor, None, 1, 2, [0, 1], 14, self.plan["controller"]
                    )

                self.assertEqual(take(h), take(host()))
                baseline = h.fixed()
                self.assertEqual(baseline["boundaries"], layers[:5].tolist())
                self.assertEqual(baseline["stopped"], None if size >= 5 else "short")

    @patch("jepa_extension_player.encode", encode)
    @patch("jepa_resample.encode", encode)
    def test_both_orders(self):
        for first, last, chosen in [(0.5, 0, FIVE), (0, 0.5, SELECTIVE)]:
            layers = np.full((9, 2, 3), 0.3)
            layers[3:5, 1] += first
            layers[5:, 1] += last
            if chosen == SELECTIVE:
                # Early advantage, offset at the fifth turn, then recovery.
                layers[:3, 1] += 0.12
                layers[3:5, 1] -= 0.2
            report = query(Branches(layers.tolist()), None, self.row, 1, self.plan)
            verify(report, self.plan)
            self.assertEqual(set(report["samples"][1]["traces"]), {chosen})
            self.assertEqual(report["arms"][chosen]["status"], "change")
            report["samples"][0]["salt"] += 1
            with self.assertRaises(ValueError):
                verify(report, self.plan)

    def test_no_world(self):
        def reject(salt, need):
            return dict(error="sample changed observation", salt=salt)

        report = compare([0, 1], "root", self.plan, reject)
        self.assertEqual(report["arms"][FIVE]["status"], "unavailable")
        self.assertEqual(len(report["samples"]), 4)
        verify(report, self.plan)
        with self.assertRaises(ValueError):
            query(None, None, dict(self.row, seed=123), 1, self.plan)

    def test_second_failure(self):
        class Incomplete(Branches):
            def ask(self, cmd, *args):
                if cmd == "path_begin" and self.at:
                    return dict(error="changed teacher")
                return super().ask(cmd, *args)

        record = query(
            Incomplete([[dict(turn=7, winner=0), dict(turn=7, winner=1)]] * 9),
            None,
            self.row,
            1,
            self.plan,
        )
        self.assertEqual(record["arms"][SELECTIVE]["status"], "insufficient")
        self.assertEqual(record["arms"][FIVE]["attempts"], 4)
        verify(record, self.plan)
        record["samples"].pop()
        with self.assertRaises(ValueError):
            verify(record, self.plan)


if __name__ == "__main__":
    unittest.main()
