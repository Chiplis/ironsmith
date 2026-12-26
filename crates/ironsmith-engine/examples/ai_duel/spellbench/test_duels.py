import contextlib
import io
import itertools
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest

from duels import audit, panel_schedule, report, run, schedule, summarize


class MatchTests(unittest.TestCase):
    def test_scheduled_wins_include_partial_pairs(self):
        from manual_report import results
        decks = [dict(format='one')]*4
        rows = [[s, a, b, code] for (s, (a, b)), code in
                zip(panel_schedule(decks, 10, 1), ('0T', '11'), strict=True)]
        counts, formats = results(decks, rows, 10, 1)
        self.assertEqual(counts, dict(win=2, loss=1, timeout=1))
        self.assertEqual(formats['one'], counts)
        with self.assertRaises(ValueError):
            results(decks, rows[:1], 10, 1)

    def test_manual_runner_pins_shared_ui_weights(self):
        with TemporaryDirectory() as tmp, contextlib.redirect_stdout(io.StringIO()):
            out = Path(tmp)
            pool = out / "pool.json"
            pool.write_text(json.dumps({"decks": [{"name": "test"}]}))
            args = SimpleNamespace(pool=pool, binary=pool, v115=pool, first=28, timeout=5,
                                   rounds=1, workers=1, opponents=None, limit=None, out=out,
                                   export=None, retry_timeouts=10, player="ironsmith",
                                   manual=7, london=True)
            run(args)
            meta = json.loads((out / "schedule.json").read_text())
            self.assertEqual(meta["player"], "ironsmith:manual=7")
            self.assertEqual(meta["opponents"], ["ironsmith"])
            self.assertEqual(set(meta["shared_weights"]), {"value", "reader", "cardvalue"})
            args.candidate_reader = pool
            with self.assertRaises(ValueError):
                run(args)

    def test_panel_uses_every_deck_within_format_per_round(self):
        decks = [{"format": name} for name in ["one", "two", "two", "one", "one", "one"]]
        rows = list(panel_schedule(decks, 42, 2))
        self.assertEqual(rows, list(panel_schedule(decks, 42, 2)))
        self.assertEqual([seed for seed, _ in rows], list(range(42, 54, 2)))
        for _, (a, b) in rows:
            self.assertEqual(decks[a]["format"], decks[b]["format"])
        for start in [0, 3]:
            self.assertCountEqual([i for _, p in rows[start:start+3] for i in p], range(6))
        with self.assertRaises(ValueError):
            list(panel_schedule(decks[:-1], 42, 2))

    def test_mixed_panel_uses_each_deck_once(self):
        decks = [{"format": name} for name in ["one"] * 8 + ["two"] * 8]
        rows = list(panel_schedule(decks, 42, 1, mirrors=4))
        self.assertEqual(len(rows), 12)
        self.assertCountEqual([i for _, pair in rows for i in set(pair)], range(16))
        for fmt in ("one", "two"):
            self.assertEqual(sum(a == b and decks[a]["format"] == fmt for _, (a, b) in rows), 4)
        for invalid in (-2, 3, 10):
            with self.assertRaises(ValueError):
                list(panel_schedule(decks, 42, 1, mirrors=invalid))

    def test_ordered_pairs_and_fresh_deals(self):
        deals = list(schedule(8, 38, 2))
        self.assertEqual(deals, list(schedule(8, 38, 2)))
        self.assertEqual([s for s, _ in deals], list(range(38, 294, 2)))
        for start in (0, 64):
            self.assertCountEqual((tuple(pair) for _, pair in deals[start:start + 64]),
                                  itertools.product(range(8), repeat=2))

    def test_pairing_scores_both_seats_and_excludes_whole_failed_pairs(self):
        rows = [[{"winner": a}, {"winner": b}] for a, b in [(0, 1), (0, 0), (None, 0)]]
        rows.append([{"winner": 0}, {"error": "timeout"}])
        data = summarize(rows)
        self.assertEqual((data["wins"], data["draws"], data["losses"]), (3, 1, 2))
        self.assertEqual(data["score"], 3.5 / 6)
        self.assertEqual(data["excluded_pairs"], 1)
        with self.assertRaises(ValueError):
            summarize([[{"winner": 3}, {"winner": 0}]])

    def test_export_audit_and_paired_sign_test(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "pairs.tsv"
            header = "seed\tdeck0\tdeck1\topponent\n"
            path.write_text(header + "".join(f"{s}\t1\t2\t01\n" for s in range(6))
                            + "6\t0\t0\tDD\n7\t0\t1\tET\n")
            with contextlib.redirect_stdout(io.StringIO()) as capture:
                audit(path)
            output = capture.getvalue()
            self.assertIn("'pairs_won_tied_lost': [6, 1, 0]", output)
            self.assertIn("'sign_test_two_sided': 0.03125", output)
            self.assertIn("'excluded_pairs': 1", output)
            path.write_text(path.read_text() + "7\t1\t2\t10\n")
            with self.assertRaises(ValueError):
                audit(path)

    def test_only_candidate_loads_weights_and_retry_checks_hash(self):
        with TemporaryDirectory() as tmp, contextlib.redirect_stdout(io.StringIO()):
            out = Path(tmp)
            pool = out / "pool.json"
            pool.write_text(json.dumps({"decks": [{"name": "test"}]}))
            weights = out / "value.bin"
            weights.write_bytes(b"first")
            args = SimpleNamespace(pool=pool, binary=pool, v115=pool, first=28, timeout=5,
                                   rounds=1, workers=1, opponents=None, limit=None, out=out,
                                   export=None, retry_timeouts=10, player="ironsmith",
                                   candidate_value=weights)
            run(args)
            manifest = json.loads((out / "schedule.json").read_text())
            self.assertEqual(manifest["player"], f"ironsmith:value={weights.resolve()}")
            self.assertEqual(manifest["opponents"], ["ironsmith"])
            weights.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "inputs changed"):
                run(args)

    def test_sampler_and_blend_only_apply_to_candidate(self):
        with TemporaryDirectory() as tmp, contextlib.redirect_stdout(io.StringIO()):
            out = Path(tmp)
            pool = out / "pool.json"
            pool.write_text(json.dumps({"decks": [{"name": "test"}]}))
            prior = out / "prior.json"
            prior.write_bytes(b"initial model")
            args = SimpleNamespace(pool=pool, binary=pool, v115=pool, first=28, timeout=5,
                                   rounds=1, workers=1, opponents=None, limit=None, out=out,
                                   export=None, retry_timeouts=10, player="ironsmith",
                                   candidate_retention=prior, candidate_blend=pool)
            run(args)
            manifest = json.loads((out / "schedule.json").read_text())
            self.assertEqual(manifest["player"],
                             f"ironsmith:blend={pool.resolve()},retention={prior.resolve()}")
            self.assertEqual(manifest["opponents"], ["ironsmith"])
            prior.write_bytes(b"new fit")
            with self.assertRaisesRegex(ValueError, "inputs changed"):
                run(args)

    def test_card_values_belong_to_candidate_only(self):
        with TemporaryDirectory() as tmp, contextlib.redirect_stdout(io.StringIO()):
            out = Path(tmp)
            pool = out / "pool.json"
            pool.write_text(json.dumps({"decks": [{"name": "test"}]}))
            cards = out / "cards.json"
            cards.write_bytes(b"first")
            args = SimpleNamespace(pool=pool, binary=pool, v115=pool, first=28, timeout=5,
                                   rounds=1, workers=1, opponents=None, limit=None, out=out,
                                   export=None, retry_timeouts=10, player="ironsmith",
                                   candidate_cardvalue=cards)
            run(args)
            manifest = json.loads((out / "schedule.json").read_text())
            self.assertEqual(manifest["player"], f"ironsmith:cardvalue={cards.resolve()}")
            self.assertEqual(manifest["opponents"], ["ironsmith"])
            cards.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "inputs changed"):
                run(args)

    def test_trial_pilot_is_separate_and_frozen_on_retry(self):
        with TemporaryDirectory() as tmp, contextlib.redirect_stdout(io.StringIO()):
            out = Path(tmp)
            pool = out / 'pool.json'
            pool.write_text(json.dumps({'decks': [{'name': 'test'}]}))
            pilot = out / 'trial.json'
            pilot.write_bytes(b'first')
            args = SimpleNamespace(pool=pool, binary=pool, v115=pool, first=28, timeout=5,
                                   rounds=1, workers=1, opponents=None, limit=None, out=out,
                                   export=None, retry_timeouts=10, player='ironsmith',
                                   candidate_pilot=pilot)
            run(args)
            manifest = json.loads((out/'schedule.json').read_text())
            self.assertEqual(manifest['player'], 'ironsmith-trial')
            self.assertEqual(manifest['opponents'], ['ironsmith'])
            self.assertNotEqual(manifest['candidate_weights']['pilot'], manifest['model'])
            pilot.write_bytes(b'changed')
            with self.assertRaisesRegex(ValueError, 'inputs changed'):
                run(args)

    def test_retry_manifest_survives_json_round_trip(self):
        with TemporaryDirectory() as tmp, contextlib.redirect_stdout(io.StringIO()):
            out = Path(tmp)
            data = out / "pool.json"
            data.write_text(json.dumps({"decks": [{"name": "test"}]}))
            args = SimpleNamespace(pool=data, binary=data, v115=data, first=28, timeout=5,
                                   rounds=1, workers=1, opponents=["guide-long"], limit=None,
                                   out=out, export=None, retry_timeouts=10)
            run(args)
            run(args)
            args.first += 2
            with self.assertRaisesRegex(ValueError, "inputs changed"):
                run(args)

    def test_only_timed_out_seats_can_be_replaced(self):
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            (out / "schedule.json").write_text(json.dumps({
                "opponents": ["guide-long"], "schedule": [[10, [0, 1]]],
            }))
            first = dict(seed=10, pair=[0, 1], bots=["ace", "guide-long"], winner=0)
            second = dict(seed=10, pair=[0, 1], bots=["guide-long", "ace"], error="runner timeout")
            (out / "guide-long-10.json").write_text(json.dumps([first, second]))
            (out / "retry").mkdir()
            (out / "retry/guide-long-10-0.json").write_text(json.dumps(dict(first, winner=1)))
            (out / "retry/guide-long-10-1.json").write_text(json.dumps(dict(second, error=None, winner=1)))
            with contextlib.redirect_stdout(io.StringIO()):
                report(out, out / "export.tsv")
            self.assertEqual((out / "export.tsv").read_text().splitlines()[1], "10\t0\t1\t01")

    def test_ensemble_plays_both_incumbents_in_both_seats(self):
        with TemporaryDirectory() as tmp, contextlib.redirect_stdout(io.StringIO()):
            out = Path(tmp)
            opponents = ["guide-long", "ace"]
            (out / "schedule.json").write_text(json.dumps({
                "player": "basilisk", "opponents": opponents, "schedule": [[10, [0, 1]]],
            }))
            for bot in opponents:
                games = [dict(seed=10, pair=[0, 1], bots=seats, winner=seats.index("basilisk"))
                         for seats in [["basilisk", bot], [bot, "basilisk"]]]
                (out / f"{bot}-10.json").write_text(json.dumps(games))
            report(out, out / "export.tsv")
            self.assertEqual((out / "export.tsv").read_text().splitlines()[1],
                             "10\t0\t1\t01\t01")

    def test_rejects_same_controller_assignment_twice(self):
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            (out / "schedule.json").write_text(json.dumps({
                "opponents": ["guide-long"], "schedule": [[10, [0, 1]]],
            }))
            game = dict(seed=10, pair=[0, 1], bots=["ace", "guide-long"], winner=0)
            (out / "guide-long-10.json").write_text(json.dumps([game, game]))
            with self.assertRaises(ValueError):
                report(out)


if __name__ == "__main__":
    unittest.main()
