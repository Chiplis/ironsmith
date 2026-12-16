"""Paired evidence for the first-sample switch player."""

import unittest
from unittest.mock import patch
from types import SimpleNamespace
import numpy as np
from jepa_triage_player import Broad, audit_game
from test_jepa_extension import fixture
from test_jepa_extension_player import MockHost


class SwitchTest(unittest.TestCase):
    def duel(self, x, cutoff=0.08):
        plan = dict(controller=fixture()[2], screen=dict(rule="guide", cutoff=cutoff))
        player = Broad(SimpleNamespace(weights=plan, names=[], encoder=None), 0)
        host = MockHost([[{}] * x.shape[1]] * 9)
        row = dict(x="040000030c00", actor=0, base=0, ask="ChooseTarget", turn=4)

        def build(_, reply, *args, **kwargs):
            n = len(reply["boundaries"])
            values = x[sum("trace" in r for r in player.probes[-1]["trials"]), :, :n]
            return dict(
                x=values.tolist(),
                end=np.zeros(values.shape[:2], bool).tolist(),
                stopped=reply["stopped"],
            )

        with patch("jepa_extension_player.encode", side_effect=build), patch(
            "jepa_path_player.describe", side_effect=lambda r, i, n: str(i)
        ):
            pick = player.decide(host, row, None, 3)
        data = dict(probes=player.probes, cost=player.cost)
        return pick, data, plan, audit_game(data, plan)

    def test_decline(self):
        x = np.full((2, 12, 9, 3), 0.5)
        x[:, 4] = 0.55
        choice, record, plan, c = self.duel(x)
        self.assertEqual(choice, 0)
        self.assertEqual(c["screened"], 1)
        self.assertEqual(c["turns"], 12)
        with self.assertRaises(ValueError):
            audit_game(record, dict(plan, screen=dict(rule="guide", cutoff=0.04)))

    def test_second_world(self):
        x = np.full((2, 12, 9, 3), 0.5)
        x[0, 10] = 0.65
        x[1, 10] = 0.56
        choice, record, plan, c = self.duel(x)
        self.assertEqual(choice, 10)
        self.assertEqual(c["verifications"], 1)
        record["probes"][0]["trials"][1]["trace"]["preview"] = True
        with self.assertRaises(ValueError):
            audit_game(record, plan)
        x[1, 10] = 0.45
        choice, _, _, c = self.duel(x)
        self.assertEqual(c["verifications"], 1)
        self.assertEqual(choice, 0)


if __name__ == "__main__":
    unittest.main()
