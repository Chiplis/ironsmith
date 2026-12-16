import unittest
from jepa_opening_fresh import schedule, effect, summarize, COUNT, FORMATS, simulate


class Fake:
    def __init__(self):
        self.calls = []

    def ask(self, *cmd):
        self.calls.append(cmd)
        if len(self.calls) < 3:
            return dict(x="aa", base=0, turn=1, actor=0)
        return dict(winner=0, turn=6, life=[3, 0])


class TestTrial(unittest.TestCase):
    def test_schedule(self):
        decks = [dict(split="train", format=f) for f in FORMATS for _ in range(4)]
        jobs = schedule(decks, set(range(24)), set(range(24, 72)))
        self.assertEqual(len(jobs), 36)
        self.assertEqual(len(set(s for j in jobs for s in j["seeds"])), 36 * COUNT)
        self.assertEqual(len({tuple(g["pair"]) for g in jobs}), 36)
        self.assertTrue(all(sum(s % 2 for s in j["seeds"]) == COUNT // 2 for j in jobs))
        decks[0]["split"] = "other"
        with self.assertRaises(ValueError):
            schedule(decks, set(range(24)), set(range(24, 72)))

    def test_orientation(self):
        vote = dict(request=["text"], info=dict(actor=1, redraw=False))
        paths = [dict(end=dict(winner=0)), dict(end=dict(winner=1))]
        self.assertEqual(effect(vote, paths), 1)
        self.assertEqual(effect(vote, paths[::-1]), -1)
        self.assertEqual(effect(vote, [paths[0], dict(end=dict(error="x"))]), 0)
        with self.assertRaises(ValueError):
            effect(dict(vote, request=[]), paths)

    def test_absolute_denominator_and_common_actions(self):
        votes = [
            dict(
                seed=i // 2,
                group=i // (2 * COUNT),
                request=[],
                info=dict(actor=i % 2, redraw=False),
            )
            for i in range(36 * 2 * COUNT)
        ]
        votes[0]["request"] = ["roles", "text"]
        votes[33]["request"] = ["text"]
        ex = dict(
            paths=[dict(end=dict(winner=1)), dict(end=dict(winner=0))],
            repeated=True,
            cpu=1.0,
        )
        with self.assertRaises(ValueError):
            summarize(votes, {0: ex})
        r = summarize(votes, {0: ex, 33: ex})
        self.assertEqual(r["contrasts"]["text-teacher"]["net"], 0)
        self.assertEqual(r["contrasts"]["text-roles"]["gain"], -1 / 1152)
        self.assertEqual(r["contrasts"]["text-roles"]["distinct_offers"], 1)
        self.assertEqual(r["replays"], 4)
        votes[1]["info"]["actor"] = 0
        with self.assertRaises(ValueError):
            summarize(votes, {0: ex, 33: ex})

    def test_fixed_choices(self):
        h = Fake()
        r = simulate(h, 43, 1, True)
        self.assertEqual(
            h.calls, [("start_opening", 43, 1, True), ("finish", 0), ("play", 0)]
        )
        self.assertEqual(r["prompts"], 2)
        self.assertEqual(r["end"]["winner"], 0)
