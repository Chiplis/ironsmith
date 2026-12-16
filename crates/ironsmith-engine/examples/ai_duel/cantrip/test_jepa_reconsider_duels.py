"""Check trajectory reuse, replay isolation and full-game statistics."""

import json
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase, skipUnless
from unittest.mock import patch, Mock

if Path("v125-64.pt").exists():
    from jepa_reconsider_duels import Strict, Track, compare, check_game, report, ARMS


@skipUnless(Path("v125-64.pt").exists(), "requires prepared Cantrip environment")
class TestDuels(TestCase):
    def setUp(self):
        self.obs = dict(x="040000000300", actor=0, turn=5, ask="Priority", base=1)
        self.c = [dict(move=0, gaps=[0.02, 0.03]), dict(move=2, gaps=[0.01, 0.025])]
        self.a = dict(index=7, view=self.obs, candidates=self.c, chosen=0)

    def test_simulations_never_run_on_replay(self):
        h = Mock()
        driver = Strict(h)
        driver.ask("start", 12, 2)
        driver.ask("play", 4)
        driver.ask("finish", 0)
        self.assertEqual(
            [c.args[0] for c in h.ask.call_args_list], ["start", "finish", "play"]
        )
        with self.assertRaises(ValueError):
            driver.ask("conditioned", 1, [3, 1])
        self.assertEqual(h.ask.call_count, 3)

    @patch("jepa_reconsider_duels.predict")
    def test_stop_at_first_different_move(self, net):
        net.side_effect = [dict(scores=[0.02, 0.01]), dict(scores=[-0.12, -0.03])]
        frames = [self.a, dict(self.a, index=8), dict(self.a, index=12)]
        self.assertIsNone(compare(frames, "jepa", dict(jepa=object())))
        self.assertEqual(net.call_count, 2)
        self.assertEqual(len(compare(frames, "search", {})), 3)
        self.assertIsNone(compare([dict(self.a, chosen=1)], "search", {}))

    @patch("jepa_reconsider_duels.predict")
    def test_match_including_declined_opportunity(self, net):
        net.side_effect = [dict(scores=[0.01, 0.03]), dict(scores=[0, -0.02])]
        frames = [dict(self.a, chosen=2), dict(self.a, index=8, chosen=1)]
        votes = compare(frames, "control", dict(control=object()))
        self.assertEqual([v["chosen"] for v in votes], [2, 1])
        self.assertEqual(compare([], "control", dict(control=object())), [])

    def test_cannot_change_a_move_without_a_probe(self):
        player = Mock()
        player.probes = []
        player.decide.return_value = 0
        t = Track(player)
        with self.assertRaises(ValueError):
            t.decide(None, self.obs, None, 7)
        player.decide.return_value = 1
        self.assertEqual(t.decide(None, self.obs, None, 7), 1)
        self.assertEqual(t.frames, [])

    def test_logged_outcome_and_plan_must_match(self):
        base = dict(
            seed=11, seat=0, prompts=12, probes=[1], changes=[2], end=dict(winner=0)
        )
        check_game(base, dict(base, seconds=4))
        for k, v in dict(
            probes=[], seat=1, prompts=11, changes=[], end=dict(winner=1)
        ).items():
            with self.assertRaises(ValueError):
                check_game(base, dict(base, **{k: v}))

    @patch("jepa_reconsider_duels.unique")
    def test_saved_proofs_resume_and_reject_modified_files(self, execute):
        from jepa_reconsider_duels import table
        from jepa_worlds import save, read

        with TemporaryDirectory() as tmp:
            a = Path(tmp)
            out = a / "duels"
            (out / "proof").mkdir(parents=True)
            (out / "settings.json").write_text("{}")
            (a / "dev").mkdir()
            (a / "resources-segments").mkdir()
            games = [dict(seed=i, format="fixture") for i in range(48)]
            (a / "dev/settings.json").write_text(json.dumps(dict(games=games)))
            for i, g in enumerate(games):
                save(a / "dev" / f"{i:03}.json.gz", dict(game=g))
                for s in (0, 1):
                    save(
                        a / "resources-segments" / f"{i:03}-{s}.json.gz",
                        dict(
                            **g,
                            seat=s,
                            prompts=1,
                            changes=[],
                            probes=[],
                            frames=[],
                            end=dict(winner=1),
                        ),
                    )

            def original(a, main, arm, models, ref, seat, tag):
                self.assertEqual(arm, "original")
                return dict(
                    game=read(a / "resources-segments" / (tag + ".json.gz")),
                    votes=[],
                    play_cpu=0,
                    replay_cpu=1,
                )

            execute.side_effect = original
            first = table(a, out, None, ARMS, {}, {})
            self.assertEqual(first["outcomes"]["jepa"]["wins"], 48)
            self.assertEqual(len(list((out / "proof").glob("*.json"))), 384)
            self.assertEqual(first, table(a, out, None, ARMS, {}, {}))
            self.assertEqual(execute.call_count, 96)
            bad = out / "000-0-search.json.gz"
            save(bad, dict(read(bad), play_cpu=3))
            with self.assertRaisesRegex(ValueError, "changed evidence"):
                table(a, out, None, ARMS, {}, {})

    def test_paired_uncertainty_includes_all_games(self):
        rows = []
        for i in range(48):
            for s in (0, 1):
                r = dict(deal=i, seat=s)
                for k in ARMS:
                    r[k] = dict(
                        win=s if k == "jepa" else 1 - s, error=s == 1 and k == "control"
                    )
                rows.append(r)
        summary = report(rows, ARMS)
        self.assertEqual(summary["outcomes"]["control"]["errors"], 48)
        self.assertEqual(summary["outcomes"]["control"]["mean"], 50)
        d = summary["contrasts"]["jepa-control"]
        self.assertEqual((d["gained"], d["lost"], d["interval95"]), (48, 48, [0, 0]))
        with self.assertRaises(ValueError):
            report(rows[1:], ARMS)
