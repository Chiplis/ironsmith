import unittest
from jepa_london_duels import Redraw, summarize, decision


class Host:
    def ask(self, *args):
        return args


class LondonDuels(unittest.TestCase):
    def test_single(self):
        for s in (0, 1):
            h = Redraw(Host(), s)
            self.assertEqual(h.ask("start", 12, 2), ("start_opening", 12, s, True))
            self.assertEqual(h.ask("play", 3), ("play", 3))
            with self.assertRaises(ValueError):
                h.ask("start", 12, 2)
            with self.assertRaises(ValueError):
                h.ask("opening", 12, s)

    def test_bad_start(self):
        for cmd in [
            ("start", 1, 0),
            ("start_segments", 1, 2),
            ("opening", 5, 1),
            ("play", 1),
        ]:
            with self.assertRaises(ValueError):
                Redraw(Host(), 0).ask(*cmd)

    def test_seats(self):
        class Fake:
            def decide(self, r, own, theirs, model):
                return own, theirs

        for s in (0, 1):
            self.assertEqual(
                decision(Fake(), [0, 1], dict(actor=s), dict(arm="match")), (s, 1 - s)
            )

    def test_paired(self):
        cases = [
            (i, s, dict(winner=0), dict(winner=1) if i == 0 else dict(winner=0), i == 0)
            for i in range(48)
            for s in range(2)
        ]
        d = summarize(cases)
        self.assertEqual(
            (d["wins"], d["recovered"], d["lost"], d["changed"]), (48, 1, 1, 2)
        )
        self.assertEqual(d["difference"]["interval95"], [0.0, 0.0])
        with self.assertRaises(ValueError):
            summarize(cases[:-1])
        cases[1] = (0, 1, dict(winner=0), dict(winner=1, error="error"), True)
        r = summarize(cases)
        self.assertEqual((r["errors"], r["wins"]), (1, 47))
