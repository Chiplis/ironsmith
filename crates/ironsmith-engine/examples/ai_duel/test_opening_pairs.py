import unittest
from opening_pairs import select, validate


class PairedOpenings(unittest.TestCase):
    def test_schedule_commits_to_first_difference(self):
        rows = [
            dict(seed=41 + 2 * i, seat=1, redraw=c)
            for i, c in enumerate([[True, True], [True, False], [False, True]])
        ]
        pick = select(rows, 41, 1, 3)
        self.assertEqual(pick["different"], 2)
        self.assertEqual(pick["selected"]["seed"], 43)
        with self.assertRaises(ValueError):
            select(rows[::-1], 41, 1, 3)
        with self.assertRaises(ValueError):
            select(rows[:-1], 41, 1, 3)

    def test_outcome_checks_matching_deal_and_opening(self):
        hand = dict(seed=43, seat=1, redraw=[True, False])
        games = [
            dict(
                seed=43,
                seat=s,
                pair=[0, 4],
                probe=0,
                error=None,
                events=[{}, dict(mulligans=n)],
                winner=w,
            )
            for s, n, w in [(2, 1, 0), (1, 0, 1)]
        ]
        row = dict(selected=hand, games=games)
        self.assertEqual(validate(row, 1, 4), 1)
        games[1]["events"][1]["mulligans"] = 1
        with self.assertRaises(ValueError):
            validate(row, 1, 4)
        games[1]["events"][1]["mulligans"] = 0
        games[1]["seed"] = 45
        with self.assertRaises(ValueError):
            validate(row, 1, 4)

    def test_ramp_report_credits_only_the_actual_pilot(self):
        from report_ramp import summarize, PIECES

        data = dict(
            decks=[
                dict(
                    id="a", format="modern", name="Tron", main=dict.fromkeys(PIECES, 4)
                ),
                dict(id="b", format="modern", name="Other", main={}),
            ]
        )
        events = [{}, dict(trio_turn=4, large_permanent_turn=6)]
        games = [
            dict(seat=seat, winner=w, events=events)
            for seat, w in [(2, 0), (0, 0), (1, 1)]
        ]
        row = dict(seed=7, pair=[0, 1], games=games, error=None)
        result = summarize(data, [[row]])
        m = result["metrics"]["all"]
        self.assertEqual(m["base"]["points"], 0)
        self.assertEqual(m["candidate"]["games"], 1)
        self.assertEqual(m["candidate"]["assembled4"], 1)
        self.assertEqual(m["candidate"]["permanent5"], 0)
        self.assertEqual(result["list_wins"], 1)
        with self.assertRaises(ValueError):
            summarize(data, [[row], [row]])
        data["decks"][1]["main"] = dict.fromkeys(PIECES, 3)
        with self.assertRaises(ValueError):
            summarize(data, [[row]])
