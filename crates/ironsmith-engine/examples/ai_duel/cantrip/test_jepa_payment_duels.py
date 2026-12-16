import unittest
from jepa_payment_duels import route, extra, Combined
from unittest.mock import patch


class Payment(unittest.TestCase):
    def test_earliest(self):
        self.assertEqual(route(None, None), "control")
        a, b = dict(index=2), dict(index=10)
        self.assertEqual(route(None, b), "spell")
        self.assertEqual(route(a, None), "land")
        self.assertEqual(route(a, b), "land")
        self.assertEqual(route(b, a), "spell")
        with self.assertRaises(ValueError):
            route(a, a)

    def test_gate(self):
        p = dict(actor=0, ask="Priority")
        q = dict(actor=0, ask="ChooseModes", base=0)
        probe = dict(index=5, ask="ChooseModes", choices=[0, 1], chosen=0)
        for first, second, test in [
            (None, q, probe),
            (p, q, None),
            (p, q | dict(actor=1), probe),
            (p, q, probe | dict(chosen=1)),
            (p, q, probe | dict(index=4)),
        ]:
            self.assertIsNone(extra(first, second, test, 5, [], set()))

    def test_single_exception(self):
        class Pilot:
            pending = None
            cost = {}
            probes = []

            def decide(self, h, row, prev, index):
                return row["base"]

        x = Combined(Pilot(), [], set())
        with patch("jepa_payment_duels.extra", return_value=dict(index=7)) as gate:
            moves = [
                x.decide(None, dict(base=0, ask="ChooseModes"), None, i) for i in (7, 8)
            ]
            self.assertEqual(moves, [1, 0])
            gate.assert_called_once()

    def test_normal_override_prevents_change(self):
        class Pilot:
            pending = None
            cost = {}
            probes = []

            def decide(self, h, row, prev, index):
                return int(index == 5)

        x = Combined(Pilot(), [], set())
        with patch("jepa_payment_duels.extra") as gate:
            self.assertEqual(
                [
                    x.decide(None, dict(base=0, ask="ChooseModes"), None, i)
                    for i in (5, 6)
                ],
                [1, 0],
            )
            gate.assert_not_called()
