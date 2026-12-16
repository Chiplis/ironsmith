import unittest
from opening_effect import summarize, evaluate
from opening_transfer import first, schedule


class EffectTest(unittest.TestCase):
    def test_unchanged_hands_stay_in_population_denominator(self):
        r = summarize([[64, 16, 16, 1, 1, 0], [64, 0, 0, 0, 0, 0]], draws=100)
        self.assertEqual(r["selected_delta"], 1)
        self.assertEqual(r["estimated_delta"], 0.125)
        self.assertEqual(r["estimated_veto_delta"], 0)

    def test_changes_are_weighted_per_seat_and_guarded_pairs_are_retained(self):
        data = dict(
            decks=[
                dict(format="modern", style=k, id=k, split="test", main={k: 60})
                for k in ["aggro", "combo"]
            ]
        )
        rows = []
        for i, pair in enumerate(schedule(data, 2)):
            screen = []
            games = []
            for p in [0, 1]:
                seed = first(2, i, p)
                screen.append(
                    [
                        dict(seed=seed + 2 * j, seat=p, redraw=[False, j <= p])
                        for j in range(2)
                    ]
                )
                for seat in [2, p]:
                    ev = [{}, {}]
                    ev[p]["mulligans"] = int(seat == p)
                    games.append(
                        dict(
                            seed=seed,
                            seat=seat,
                            events=ev,
                            winner=0 if seat == 2 else 1,
                            probe=0,
                            pair=pair,
                            error=None,
                            cycle_breaks=int(i == 0 and p == 0 and seat == 2),
                            discarded_plans=0,
                        )
                    )
            rows.append(dict(meta=[], pair=pair, screen=screen, games=games))
        r = evaluate(data, rows, [], 2, 2)
        self.assertEqual(r["weighted"]["all"]["selected_delta"], 0.0)
        self.assertEqual(r["weighted"]["all"]["estimated_delta"], 0.25)
        self.assertEqual(len(r["guard_pairs"]), 1)
        self.assertEqual(r["without_guard_pairs"]["all"]["deals"], 3)
        rows[0]["games"][0]["events"][1]["mulligans"] = 1
        with self.assertRaises(ValueError):
            evaluate(data, rows, [], 2, 2)
