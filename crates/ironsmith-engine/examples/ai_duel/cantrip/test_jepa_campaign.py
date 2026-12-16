"""Run in the prepared v125 archive with JEPA_CAMPAIGN pointing to the new actor."""

import os
from pathlib import Path
import random
import unittest
import json
from tempfile import TemporaryDirectory
from unittest.mock import patch

READY = Path("v125-64.pt").exists()
if READY:
    import numpy as np
    from jepa_campaign import games, score
    from jepa_match import Watch, CachedSearch
    from jepa_campaign_report import audit
    from jepa_curve import affordable, mana
    from jepa_opening import choose as opening
    from jepa_position import positions, Rater
    from jepa_posterior import Posterior, inputs
    from jepa_race import race, rivals
    from jepa_turn import Pilot, choose, options, cascade_choice, resource_risk, BATTLE
    from jepa_worlds import Host, MODE, check_root


class ConfirmationTests(unittest.TestCase):
    def test_lock_prevents_player_switches(self):
        from jepa_confirm import lock

        with TemporaryDirectory() as folder:
            path = Path(folder) / "lock.json"
            lock(path, dict(player="a"))
            lock(path, dict(player="a"))
            with self.assertRaises(ValueError):
                lock(path, dict(player="b"))
            self.assertEqual(json.loads(path.read_text()), dict(player="a"))

    def test_reject_asset_and_panel_changes(self):
        from jepa_confirm import validate, digest

        with TemporaryDirectory() as folder:
            root = Path(folder)
            actor = root / "actor"
            actor.write_bytes(b"original")
            panel = root / "validation" / "settings.json"
            panel.parent.mkdir()
            panel.write_text(json.dumps(dict(games=[{}])))
            cfg = dict(watch=True, actor_sha256=digest(actor), code_sha256={})
            chosen = root / "settings.json"
            chosen.write_text(json.dumps(dict(cfg=cfg, schedule=digest(panel))))
            (root / "audit.json").write_text(
                json.dumps(dict(split="validation", games=2, config=digest(chosen)))
            )
            self.assertEqual(validate(root, root, root, actor), cfg)
            actor.write_bytes(b"other")
            with self.assertRaisesRegex(ValueError, "asset"):
                validate(root, root, root, actor)
            panel.write_text(json.dumps(dict(games=[])))
            with self.assertRaisesRegex(ValueError, "panel"):
                validate(root, root, root, actor)


@unittest.skipUnless(READY, "requires prepared v125 archive")
class CampaignTests(unittest.TestCase):
    def test_paired_terminal_changes_and_vetoes(self):
        from types import SimpleNamespace
        from jepa_endings import decide, review, verify

        self.assertEqual(decide(0, [[0, 1], [0, 1]]), 0)
        self.assertEqual(decide(1, [[0, 1], [1, 0], [0, 0]]), 1)
        for seat in (0, 1):
            for initial in (0, 1):
                pilot = Pilot(None, seat)
                pilot.cost["overrides"] = initial
                p = dict(
                    turn=3,
                    choices=[0, 1],
                    chosen=initial,
                    horizon=1,
                    ask="ChooseTarget",
                    names=["Pick X", "Pick Y"],
                    observation="obs",
                    trials=[dict(values=[0.4, 0.41], salt=salt) for salt in (11, 12)],
                )
                winners = [seat, 1 - seat] if initial else [1 - seat, seat]
                results = iter(
                    [dict(error="unfinished sampled duel")]
                    + [[dict(winner=w, turn=7) for w in winners]] * 3
                )
                host = SimpleNamespace(ask=lambda *args: next(results))
                self.assertEqual(review(pilot, host, p), 1 - initial)
                self.assertEqual(pilot.cost["overrides"], 1 - initial)
                verify(p, seat)
                p["endings"]["trials"][1]["winners"] = winners[::-1]
                with self.assertRaises(ValueError):
                    verify(p, seat)

    @unittest.skipUnless(os.getenv("JEPA_ENDINGS"), "terminal actor")
    def test_native_endings_are_sampled_reproducible_and_isolated(self):
        game = games("development")[0]
        native = Host(
            game["file"], game["pair"], "115", MODE, actor=os.environ["JEPA_ENDINGS"]
        )
        ref = Host(game["file"], game["pair"], "115", MODE)
        try:
            host = Watch(native, segments=True)
            row = host.ask("start", game["seed"], 2)
            original = ref.ask("start", game["seed"], 2)
            check_root(original, row)
            base = row["base"]
            choices = [base, int(base == 0)]
            self.assertIn("error", host.ask("endings", 91, choices[::-1], 32, {}))
            self.assertIn("error", host.ask("endings", 91, choices, 41, {}))
            for salt in (91, 53, 116, 117):
                outcomes = host.ask("endings", salt, choices, 32, {})
                if isinstance(outcomes, list):
                    self.assertEqual(len(outcomes), 2)
                    self.assertTrue(
                        all(
                            "winner" in e and "x" not in e and "truth" not in e
                            for e in outcomes
                        )
                    )
                    self.assertEqual(
                        outcomes, host.ask("endings", salt, choices, 32, {})
                    )
                    break
            else:
                self.fail("no completed pair")
            check_root(ref.ask("play", base), host.ask("play", base))
        finally:
            native.close()
            ref.close()

    def test_color_planner_preserves_needed_dual_lands(self):
        from jepa_develop import payable, inventory

        sources = [set("WU"), set("W"), set("C")]
        self.assertTrue(payable(["W", "U", "1"], sources))
        self.assertTrue(payable(["W", "R/U", "C"], sources))
        self.assertFalse(payable(["W", "U", "2"], sources))
        self.assertFalse(payable(["U", "U"], sources))
        self.assertEqual(inventory(dict(winner=0), 0), 0)
        with self.assertRaises(ValueError):
            inventory(dict(actor=1), 0)

    def test_threat_extension_uses_a_differential(self):
        from jepa_rollforward import imminent

        self.assertTrue(imminent([[0.02, 0.41], [0.03, 0.30]]))
        self.assertFalse(imminent([[0.02, 0.42], [0.03, 0.40]]))
        self.assertFalse(imminent([[0.10, 0.02], [0.03, 0.07]]))
        with self.assertRaises(ValueError):
            imminent([[0.4, 0.9], [0.3, 0.2]])

    def test_recurrent_returns_reverse_seats_and_respect_absorption(self):
        from jepa_rollforward import Forecast, fit
        import torch

        torch.manual_seed(32)
        x = torch.randn(9, 2, 13)
        y = torch.arange(9).remainder(2).float()
        links = torch.tensor(
            [[i + k if i + k < 9 else -1 for k in (1, 2, 3)] for i in range(9)]
        )
        data = x, y, torch.zeros(9, dtype=torch.int64), links, torch.full((9,), -1)
        with self.assertRaisesRegex(ValueError, "split"):
            fit(data, torch.arange(9) < 6, 44, 0.7, 1)
        net = fit(data, torch.ones(9, dtype=torch.bool), 44, 0.7, 1)
        self.assertTrue(torch.allclose(net(x), -net(x.flip(1)), atol=1.0e-5))
        self.assertTrue(
            torch.allclose(net(x[:, :1].expand_as(x)), torch.zeros(9), atol=1.0e-5)
        )
        hit = (None, torch.tensor([0.0]), torch.tensor([[100.0, -100.0, -100.0]]))
        lose = (None, torch.tensor([-100.0]), None)
        win = (None, torch.tensor([100.0]), None)
        self.assertTrue(
            torch.equal(Forecast.combine([hit, lose]), Forecast.combine([hit, win]))
        )

    def test_turn_boundary_training_schedule(self):
        from jepa_boundaries import schedule

        jobs = schedule(4)
        seeds = [s for g in jobs for s in g["seeds"]]
        self.assertEqual(len(seeds), len(set(seeds)))
        training, held = (
            {i for g in jobs if g["fold"] == k for i in g["pair"]} for k in (0, 2)
        )
        self.assertTrue(training and held and training.isdisjoint(held))
        ds = json.loads(Path("train.json").read_text())["decks"]
        self.assertTrue(all(ds[i]["split"] == "train" for i in training | held))
        all_pairs = {(g["format"], *g["pair"]) for g in jobs}
        self.assertEqual(all_pairs, {(fmt, b, a) for fmt, a, b in all_pairs})

    @unittest.skipUnless(os.getenv("JEPA_ROUNDS"), "two-view compound actor")
    def test_compound_search_sees_only_simulated_pairs(self):
        game = games("development")[0]
        native = Host(
            game["file"], game["pair"], "115", MODE, actor=os.environ["JEPA_ROUNDS"]
        )
        try:
            host = Watch(native, segments=True)
            row = host.ask("start", game["seed"], 2)
            self.assertNotIn("sampled_opponent", row)
            moves = [row["base"]]
            v = host.ask("lines", 82, moves, 1, {}, 2, True, True)
            state = v[0]["states"][0]
            self.assertEqual(host.ask("opposed", 82, moves, 1, {})[0], state)
            self.assertEqual(state["actor"], row["actor"])
            self.assertEqual(state["sampled_opponent"]["actor"], 1 - row["actor"])
            plain = host.ask("lines", 82, moves, 1, {}, 2, True)
            self.assertNotIn("sampled_opponent", plain[0]["states"][0])
            self.assertNotIn("sampled_opponent", host.ask("play", row["base"]))
        finally:
            native.close()

    def test_checked_sequence_cancels_on_changed_menu(self):
        from jepa_beam import search, follow
        from types import SimpleNamespace
        from copy import deepcopy

        policy = SimpleNamespace(
            cfg=dict(profile="beam", margin=0.03),
            names=[],
            rater=SimpleNamespace(
                values=lambda states, seat: np.array([s["value"] for s in states])
            ),
        )
        player = Pilot(policy, 0)
        row = dict(x="040000000200", actor=0, ask="ChooseTarget", turn=3, base=0)

        def ask(cmd, seed, paths, depth, prior):
            self.assertEqual((cmd, depth, prior), ("beam", 2, {}))
            return [
                dict(trace=[row], state=dict(value=0.8 if path == [1, 1] else 0.3))
                for path in paths
            ]

        probe = dict(
            choices=[0, 1],
            chosen=0,
            names=["Pass", "CastSpell Example"],
            ask="Priority",
            turn=3,
            index=1,
            observation="fixture",
            trials=[],
        )
        with patch("jepa_turn.tempo_options", return_value=[1]):
            self.assertEqual(
                search(player, SimpleNamespace(ask=ask), probe, random.Random(3)), 1
            )
        other = deepcopy(player)
        self.assertIsNone(follow(other, dict(row, base=1), 2))
        self.assertFalse(other.beam)
        with patch("jepa_beam.describe", return_value="Pick"):
            self.assertEqual(follow(player, row, 3), 1)
        data = dict(
            seed=3,
            seat=0,
            prompts=7,
            probes=[probe, *player.probes],
            end=dict(winner=0),
        )
        data["changes"] = [
            dict(
                index=x["index"],
                ask=x["ask"],
                turn=3,
                base=0,
                choice=1,
                observation=x["observation"],
            )
            for x in data["probes"]
        ]
        self.assertEqual(audit(data, dict(seed=3, format="modern"), 0)["changes"], 2)
        data["probes"][1]["beam_from"] = 0
        with self.assertRaisesRegex(ValueError, "unmatched beam"):
            audit(data, dict(seed=3, format="modern"), 0)

    @unittest.skipUnless(os.getenv("JEPA_BEAM"), "beam actor")
    def test_native_beam_replays_only_the_seats_prompts(self):
        game = games("development")[0]
        native = Host(
            game["file"], game["pair"], "115", MODE, actor=os.environ["JEPA_BEAM"]
        )
        try:
            host = Watch(native, segments=True)
            row = host.ask("start", game["seed"], 2)
            for _ in range(20):
                moves = [row["base"]]
                arms = host.ask("beam", 91, [moves], 1, {})
                if isinstance(arms, list) and arms[0].get("trace"):
                    self.assertEqual(
                        arms[0]["state"], host.ask("conditioned", 91, moves, 1, {})[0]
                    )
                    path = moves + [r["base"] for r in arms[0]["trace"]]
                    self.assertTrue(
                        all(
                            r["actor"] == row["actor"]
                            and r["turn"] == row["turn"]
                            and "truth" not in r
                            for r in arms[0]["trace"]
                        )
                    )
                    repeated = host.ask("beam", 91, [moves + [255], path], 1, {})
                    self.assertIn("error", repeated[0])
                    self.assertEqual(arms[0], repeated[1])
                    self.assertIn("error", host.ask("beam", 91, [[]], 1, {}))
                    return
                row = host.ask("play", row["base"])
            self.fail("expected re-playable prompts")
        finally:
            native.close()

    def test_elimination_retains_moves_after_one_unlucky_draw(self):
        from types import SimpleNamespace
        from jepa_tournament import play, approve, verify

        self.assertFalse(approve([[0.2, 0.2], [0.5, 0.5], [0.2, 1], [0.4, 0.4]], 0.03))
        asks = []

        def ask(cmd, salt, moves, horizon, weights):
            self.assertEqual((cmd, horizon, weights), ("conditioned", 3, {}))
            asks.append(moves)
            scores = {
                4: 0.5,
                0: 0.25,
                1: 0.49 if len(asks) == 1 else 0.7,
                2: 0.31,
                3: 0.51,
            }
            return [dict(value=scores[i]) for i in moves]

        p = Pilot(
            SimpleNamespace(
                cfg={"profile": "tournament", "margin": 0.03},
                rater=SimpleNamespace(
                    values=lambda states, seat: np.array([s["value"] for s in states])
                ),
            ),
            0,
        )
        probe = dict(
            turn=2, choices=[4, 0, 1, 2, 3], chosen=4, names=list("abcde"), trials=[]
        )
        self.assertEqual(play(p, SimpleNamespace(ask=ask), probe, random.Random(2)), 1)
        self.assertEqual([len(a) for a in asks], [5, 5, 3, 3, 2, 2])
        self.assertEqual(probe["choices"], [4, 1])
        verify(probe)
        probe["trials"][1]["values"][1] = 0
        with self.assertRaisesRegex(ValueError, "evidence"):
            verify(probe)

    def test_outlook_rechecks_only_missed_opportunities(self):
        from jepa_outlook import improves, explore, shortlist
        from types import SimpleNamespace
        from collections import Counter

        self.assertFalse(improves([0, 0, 0, 1]))
        self.assertFalse(improves([0.1, 0.1, 0.1]))
        self.assertTrue(improves([0.2, 0, 0.1, 0.1]))
        with self.assertRaises(ValueError):
            improves([0.3, np.nan])
        pilot = SimpleNamespace(
            cost=Counter(),
            seat=0,
            policy=SimpleNamespace(
                rater=SimpleNamespace(
                    values=lambda states, seat: np.array([0.25, 0.36])
                )
            ),
        )
        p = dict(
            choices=[4, 1, 2],
            chosen=4,
            names=["Pass", "ActivateAbility Test", "CastSpell Other"],
            ask="Priority",
            turn=4,
            horizon=0,
            observation="visible",
            trials=[dict(values=[0.32, 0.317, 0.13])],
        )
        self.assertIsNone(shortlist(dict(p, chosen=1)))
        self.assertIsNone(shortlist(dict(p, trials=[dict(values=[0.89, 0.9, 0.95])])))
        calls = []

        def ask(cmd, salt, choices, depth, prior):
            self.assertEqual(
                (cmd, choices, depth, prior), ("conditioned", [4, 1], 5, {})
            )
            calls.append(salt)
            return [{}, {}]

        self.assertEqual(explore(pilot, SimpleNamespace(ask=ask), p), 1)
        self.assertEqual(len(set(calls)), 4)
        self.assertEqual(p["initial"]["choices"], [4, 1, 2])
        self.assertEqual(p["choices"], [4, 1])
        self.assertEqual(pilot.cost["overrides"], 1)
        p["index"] = 4
        data = dict(
            probes=[p],
            seed=12,
            prompts=8,
            seat=0,
            end=dict(winner=1),
            changes=[
                dict(
                    index=4,
                    turn=4,
                    ask="Priority",
                    base=4,
                    choice=1,
                    observation="visible",
                )
            ],
        )
        self.assertEqual(audit(data, dict(seed=12, format="legacy"), 0)["changes"], 1)
        p["trials"].pop()
        with self.assertRaisesRegex(ValueError, "long-horizon"):
            audit(data, dict(seed=12, format="legacy"), 0)

    def test_confirmation_has_no_teacher_outcomes(self):
        from jepa_campaign import references

        with self.assertRaisesRegex(ValueError, "no reference"):
            references("confirm", None, 1)

    def test_review_uses_the_same_worlds_at_a_later_horizon(self):
        from jepa_horizon import review, trajectory_choice
        from types import SimpleNamespace

        self.assertFalse(trajectory_choice([[0.09, -0.08], [0.02, -0.09]], True, 0.03))
        self.assertTrue(trajectory_choice([[0.09, 0.08], [0.02, -0.06]], True, 0.03))
        self.assertFalse(trajectory_choice([[0.08, 0.06], [-0.02, 0.01]], False, 0.03))
        with self.assertRaises(ValueError):
            trajectory_choice([[0.06, 0.07]], True, 0.03)
        calls = []

        def ask(*args):
            calls.append(args)
            return [dict(winner=1), dict(winner=0)]

        p = Pilot(
            SimpleNamespace(
                cfg=dict(margin=0.03),
                rater=SimpleNamespace(values=lambda states, seat: np.array([0.0, 1.0])),
            ),
            0,
        )
        probe = dict(
            choices=[1, 0],
            names=["Stay", "Attack"],
            chosen=1,
            horizon=1,
            trials=[
                dict(values=[0.5, 0.58], salt=5),
                dict(error="skip", salt=6),
                dict(values=[0.5, 0.48], salt=7),
            ],
        )
        self.assertEqual(review(p, SimpleNamespace(ask=ask), probe), 0)
        self.assertEqual(calls, [("conditioned", s, [1, 0], 3, {}) for s in (5, 7)])
        self.assertEqual(p.cost["found_late"], 1)
        self.assertEqual(probe["round"]["original"], 1)
        probe["follow"] = "a"
        self.assertEqual(review(p, None, probe), 0)

    def test_counterplay_extends_only_the_selected_alternatives(self):
        from jepa_turn import opportunities

        for names, expected in (
            (["Stay A", "Attack A opponent"], [1]),
            (["Pick A", "Pick B", "Pick C"], [1, 2]),
            (["CastSpell A", "Pass", "CastSpell B", "ActivateAbility C"], [3]),
            (["Pass", "CastSpell A", "ActivateAbility C"], [1, 2]),
            (["PlayLand A", "PlayLand B"], []),
        ):
            self.assertEqual(
                opportunities(dict(choices=list(range(len(names))), names=names)),
                expected,
            )

    def test_initiative_prices_alternatives_individually(self):
        from jepa_turn import initiative_choice

        close = [[0.4, 0.42], [0.5, 0.52]]
        self.assertEqual(
            initiative_choice(close, 0.032, ["Pass", "ActivateAbility"]), 1
        )
        self.assertEqual(initiative_choice(close, 0.032, ["Stay", "Attack"]), 1)
        self.assertEqual(initiative_choice(close, 0.032, ["CastSpell", "Pass"]), 0)
        self.assertEqual(
            initiative_choice(
                [[0.2, 0.29, 0.25], [0.3, 0.32, 0.34]],
                0.032,
                ["CastSpell", "Pass", "ActivateAbility"],
            ),
            2,
        )
        self.assertEqual(
            initiative_choice([[0.2, 0.30], [0.3, 0.29]], 0.032, ["Stay", "Attack"]), 0
        )
        with self.assertRaises(ValueError):
            initiative_choice(close, 0.032, ["Stay"])

    def test_interrupt_requires_priority_and_either_enemy_stack_or_timing_window(self):
        from jepa_turn import CAST, PASS, STACK, interrupt_options

        row = dict(actor=0, base=0, ask="Priority", x="040000040400")
        data = dict(
            nums=np.zeros((1, 8, 20)),
            kind=np.zeros((1, 8), dtype=int),
            cats=np.zeros((1, 8, 9), dtype=int),
        )
        c, n = data["cats"][0], data["nums"][0]
        c[0, 3], c[4, 7], c[5:, 8], n[1, 18] = 2, PASS, [3, CAST, 3], 1
        with patch("jepa_turn.unpack", return_value=data):
            self.assertEqual(interrupt_options(row, []), [1, 3])
            n[1, 19] = 1
            self.assertEqual(interrupt_options(row, []), [])
            c[0, 3] = 5
            self.assertEqual(interrupt_options(row, []), [1, 3])
            c[0, 3] = 4
            data["kind"][0, 3], c[3, 0], c[3, 2] = 3, STACK, 1
            self.assertEqual(interrupt_options(row, [2]), [2])
            c[3, 2] = 2
            self.assertEqual(interrupt_options(row, [2]), [2, 1, 3])
            self.assertEqual(interrupt_options(dict(row, base=2), []), [])
            with self.assertRaises(ValueError):
                interrupt_options(dict(row, truth=[]), [])

    @patch("jepa_turn.describe", lambda row, i, names: str(i))
    def test_relay_requires_agreement_through_every_intervening_menu(self):
        from types import SimpleNamespace

        policy = SimpleNamespace(
            cfg=dict(profile="relay", width=2, margin=0.04, budget=1),
            rater=SimpleNamespace(values=lambda states, seat: np.asarray(states)),
            names=[],
        )
        first = dict(actor=0, turn=3, ask="Priority", x="040000030200", base=0)
        changed = dict(first, x="040000030201")
        last = dict(first, ask="ChooseTarget", x="040000040200")
        for problem in (None, "draw", "live"):
            p = Pilot(policy, 0)
            rows = iter([first, changed if problem == "draw" else first])

            def ask(cmd, *args):
                self.assertEqual(cmd, "relay")
                return [
                    dict(states=[0.5], picks=[]),
                    dict(states=[0.4, 0.75], picks=[1], path=[next(rows), last]),
                ]

            root = dict(
                index=1, turn=3, choices=[0, 1], horizon=1, trials=[], relay_search=True
            )
            p.probes.append(root)
            chosen = p.lines(SimpleNamespace(ask=ask), root, random.Random(12))
            if problem == "draw":
                self.assertEqual(chosen, 0)
                self.assertIsNone(p.pending)
                continue
            self.assertEqual(chosen, 1)
            self.assertEqual(
                p.decide(None, changed if problem == "live" else first, None, 4), 0
            )
            if problem == "live":
                self.assertTrue(p.done())
                self.assertEqual(p.cost["discarded"], 1)
                continue
            self.assertFalse(p.done())
            self.assertEqual(p.decide(None, last, None, 8), 1)
            self.assertEqual(p.probes[-1]["index"], 8)
            self.assertTrue(p.done())

    @unittest.skipUnless(os.getenv("JEPA_RELAY"), "native relay actor")
    def test_relay_direct_arms_match_unmodified_forks(self):
        from jepa_turn import tempo_options

        game = games("development")[0]
        native = Host(
            game["file"], game["pair"], "115", MODE, actor=os.environ["JEPA_RELAY"]
        )
        try:
            host = Watch(native, segments=True)
            row = host.ask("start", game["seed"], 2)
            for _ in range(60):
                other = tempo_options(row)
                if other and row["ask"] == "Priority":
                    moves = [row["base"], other[0]]
                    proposal = host.ask("relay", 32, moves, 1, {}, 2)
                    if isinstance(proposal, list):
                        direct = host.ask("conditioned", 32, moves, 1, {})
                        self.assertEqual([a["states"][0] for a in proposal], direct)
                        for arm in proposal:
                            self.assertEqual(len(arm["picks"]) + 1, len(arm["states"]))
                            for step in arm["path"]:
                                self.assertEqual(
                                    (step["actor"], step["turn"]),
                                    (row["actor"], row["turn"]),
                                )
                                self.assertNotIn("truth", step)
                        if any(a["picks"] for a in proposal):
                            return
                row = host.ask("play", row["base"])
                if "x" not in row:
                    break
            self.fail("no available relay")
        finally:
            native.close()

    def test_gate_is_blind_to_card_identity_and_realized_outcomes(self):
        from jepa_gate import features

        probe = dict(
            choices=[2, 4],
            chosen=4,
            turn=5,
            ask="Priority",
            names=["Pass", "CastSpell A"],
            trials=[dict(values=[0.42, 0.45]), dict(values=[0.30, 0.49])],
        )
        other = dict(
            probe,
            names=["Pass", "CastSpell B"],
            seat=1,
            winner=1,
            seed=321,
            format="modern",
        )
        np.testing.assert_equal(features(probe), features(other))
        with self.assertRaises(ValueError):
            features(dict(probe, trials=[dict(values=[0.4, 0.6])]))

    def test_gate_fit_leaves_out_every_line_of_the_deal(self):
        from jepa_gate import crossfit

        deals = np.repeat(np.arange(12), 4)
        x = np.column_stack([np.ones(48), np.tile([0.0, 1.0, 1.0, 0.0], 12)])
        outcomes = np.tile([-1.0, 1.0, 1.0, 0.0], 12)
        pred = crossfit(x, outcomes, deals)
        outcomes[deals == 0] *= -1
        after = crossfit(x, outcomes, deals)
        np.testing.assert_allclose(pred[deals == 0], after[deals == 0])
        self.assertLess(pred[0], 0.5)
        self.assertGreater(pred[1], 0.5)

    def test_rejection_releases_commitment_and_pending_action(self):
        from types import SimpleNamespace

        expert = SimpleNamespace(cfg=dict(profile="resources", budget=3))
        policy = SimpleNamespace(cfg={}, experts={True: expert}, gate=lambda p: 0.2)
        player = Pilot(policy, 0)

        def choose_deep(*args):
            player.pending = dict(index=2)
            player.probes.append(dict(index=1, chosen=1, screen={}, follow_through=7))
            player.follow_through = 7
            player.cost.update({"overrides": 1, "recoveries": 1})
            return 1

        with patch.object(player, "primary", side_effect=choose_deep):
            move = player.decide(None, dict(ask="May", actor=0, base=0), None, 1)
        self.assertEqual(move, 0)
        self.assertEqual(player.probes[0]["rejected"], 1)
        self.assertIsNone(player.pending)
        self.assertEqual(player.follow_through, -1)
        self.assertEqual(player.cost["overrides"], 0)
        self.assertEqual(player.cost["recoveries"], 0)

    def test_minimum_paired_gain_preserves_the_teacher_as_fallback(self):
        outcomes = [[0.2, 0.6, 0.3], [0.4, 0.41, 0.5]]
        self.assertEqual(choose(outcomes, 0.03), 1)
        self.assertEqual(choose(outcomes, 0.03, 0.05), 2)
        self.assertEqual(choose(outcomes, 0.03, 0.15), 0)
        with self.assertRaises(ValueError):
            choose(outcomes, 0.03, float("nan"))

    def test_route_respects_active_seat_and_stack(self):
        from jepa_turn import CAST, STACK, proactive

        row = dict(actor=0, base=0, ask="Priority", x="040000040200")
        data = dict(
            nums=np.zeros((1, 6, 20)),
            kind=np.zeros((1, 6), dtype=int),
            cats=np.zeros((1, 6, 9), dtype=int),
        )
        c, n = data["cats"][0], data["nums"][0]
        c[0, 3], c[4, 8], n[1, 18], n[1, 19] = 4, CAST, 1, 1
        with patch("jepa_turn.unpack", return_value=data):
            self.assertTrue(proactive(row))
            n[1, 19] = 0
            self.assertFalse(proactive(row))
            n[1, 19] = 1
            c[4, 8] = 0
            self.assertFalse(proactive(row))
            for choice in (1, 3, CAST):
                c[4, 8] = choice
                data["kind"][0, 3] = 0
                self.assertTrue(proactive(row))
                data["kind"][0, 3], c[3, 0] = 3, STACK
                self.assertFalse(proactive(row))
        self.assertTrue(proactive(dict(row, ask="May")))
        self.assertFalse(proactive(dict(row, ask="DeclareAttackers")))
        with self.assertRaises(ValueError):
            proactive(dict(row, truth=[]))

    def test_fork_identity_tracks_full_decision_history(self):
        from jepa_forks import identify, merge, summarize

        g = dict(seed=145, format="modern")
        a, b = dict(index=12, choice=3), dict(index=17, choice=0)
        key = identify(g, 0, [a, b])
        self.assertEqual(key, identify(g, 0, [dict(choice=3, index=12), b]))
        self.assertNotEqual(key, identify(g, 0, [b]))
        self.assertNotEqual(key, identify(g, 1, [a, b]))
        self.assertNotEqual(key, identify(dict(g, seed=91), 0, [a, b]))
        results = {}
        teacher = identify(g, 0, [a])
        merge(results, teacher, dict(winner=1))
        merge(results, key, dict(error="interrupted"))
        probe = dict(
            index=17,
            choices=[1, 0],
            names=["x", "y"],
            chosen=0,
            trials=[dict(values=[0.1, 0.3]), dict(values=[0.3, 0.5])],
            turn=5,
            ask="Priority",
        )
        items = [(teacher, source, 2, probe, None) for source in ["first", "second"]]
        self.assertIsNone(summarize(g, 0, key, items, results)["gain"])
        merge(results, key, dict(winner=0))
        decision = summarize(g, 0, key, items, results)
        self.assertEqual((decision["policies"], decision["gain"]), (2, 1))
        with self.assertRaises(ValueError):
            merge(results, key, dict(winner=1))

    def test_timing_skips_committed_and_exhausted_turns(self):
        from types import SimpleNamespace

        pilot = Pilot(
            SimpleNamespace(cfg=dict(profile="timing", budget=64, first=1, asks=[])), 0
        )
        row = dict(actor=0, turn=4, base=2, ask="Priority")
        with patch.object(pilot.reserve, "consider", side_effect=AssertionError):
            pilot.follow_through = 4
            self.assertEqual(pilot.decide(None, row, None, 10), 2)
            self.assertEqual(pilot.cost["following"], 1)
            pilot.follow_through = -1
            pilot.exhausted_turn = 4
            self.assertEqual(pilot.decide(None, row, None, 11), 2)
        self.assertEqual(pilot.probes, [])

    def test_reserve_follows_only_repeated_visible_steps(self):
        from types import SimpleNamespace
        from jepa_reserve import explore, Reserve

        policy = SimpleNamespace(
            cfg={"profile": "reserve", "margin": 0.032, "budget": 5},
            names=[],
            rater=SimpleNamespace(values=lambda states, seat: np.array([0.3, 0.6])),
        )
        pilot = Pilot(policy, 0)
        root = dict(actor=0, turn=2, base=1, ask="Priority", x="0100")
        later = dict(root, x="0101")
        changed = dict(root, x="0102")

        def proposals(a, b):
            samples = iter([a, b])
            return SimpleNamespace(
                ask=lambda *args: dict(
                    steps=[dict(row=next(samples), pick=0)], states=[{}, {}]
                )
            )

        with patch("jepa_reserve.action", return_value=(0, {})), patch(
            "jepa_reserve.describe", side_effect=lambda _, i, names: str(i)
        ):
            mismatch = explore(pilot, proposals(later, changed), root, 1, 0)
            self.assertNotIn("plan", mismatch)
            plan = explore(pilot, proposals(later, later), root, 1, 0)
            self.assertEqual(plan["chosen"], 0)
            rule = Reserve()
            rule.origin = plan
            self.assertIsNone(rule.follow(pilot, changed, 7))
            self.assertIsNone(rule.origin)
            rule.origin = plan
            self.assertEqual(rule.follow(pilot, later, 7), 0)
            self.assertEqual(pilot.probes[-1]["planned_by"], 1)
            self.assertIsNone(rule.follow(pilot, dict(later, turn=3), 8))

    @unittest.skipUnless(os.getenv("JEPA_TIMING"), "spell timing actor")
    def test_timing_reconstructs_held_spells_from_visible_choices(self):
        from jepa_reserve import timing, check_steps
        from types import SimpleNamespace

        names = ["unknown"] + json.loads(Path("names.json").read_text())
        text = json.loads(Path("texts.json").read_text())
        policy = SimpleNamespace(
            names=names, texts=[text.get(n, "").lower() for n in names]
        )
        game = games("development")[6]
        native = Host(
            game["file"], game["pair"], "115", MODE, actor=os.environ["JEPA_TIMING"]
        )
        try:
            host = Watch(native, segments=True)
            row = host.ask("start", game["seed"], 2)
            while "x" in row and row["turn"] <= 5:
                candidate = timing(row, policy) if row["actor"] == 1 else None
                if candidate:
                    pick, defer = candidate
                    self.assertNotEqual(row["base"], pick)
                    self.assertIn("Groundswell", defer)
                    with self.assertRaises(ValueError):
                        timing(dict(row, truth={}), policy)
                    moves = [row["base"], pick]
                    trial = host.ask("reserve", 18, moves, 2, {}, defer)
                    self.assertTrue(check_steps(trial["steps"], row, policy, defer))
                    self.assertEqual(
                        host.ask("conditioned", 18, moves, 2, {})[0], trial["states"][0]
                    )
                    self.assertEqual(
                        host.ask("reserve", 18, moves, 2, {}, defer), trial
                    )
                    self.assertIn("error", host.ask("reserve", 18, moves, 2, {}, []))
                    return
                row = host.ask("play", row["base"])
            self.fail("expected an early combat trick")
        finally:
            native.close()

    @unittest.skipUnless(os.getenv("JEPA_RESERVE"), "reserve actor")
    def test_reserve_forks_preserve_live_state_and_other_searches(self):
        from jepa_reserve import action, check_steps

        game = games("development")[0]
        native = Host(
            game["file"], game["pair"], "115", MODE, actor=os.environ["JEPA_RESERVE"]
        )
        try:
            host = Watch(native, segments=True)
            row = host.ask("start", game["seed"], 2)
            for _ in range(60):
                choice = action(row)
                if choice is not None:
                    moves = [row["base"], choice[0]]
                    trial = host.ask("reserve", 18, moves, 1, {})
                    if "states" in trial:
                        self.assertEqual(len(trial["states"]), 2)
                        check_steps(trial["steps"], row)
                        self.assertEqual(
                            host.ask("conditioned", 18, moves, 1, {})[0],
                            trial["states"][0],
                        )
                        self.assertEqual(host.ask("reserve", 18, moves, 1, {}), trial)
                        return
                row = host.ask("play", row["base"])
                if "x" not in row:
                    break
            self.fail("expected a cast with an available pass")
        finally:
            native.close()

    def test_table_encoder_handles_empty_board_and_permutations(self):
        import torch
        from jepa_table import TableEncoder

        rng = torch.Generator().manual_seed(211)
        cards = torch.rand((3, 8), generator=rng)
        cards[:, :3] = torch.eye(3)
        summary = torch.rand((2, 4), generator=rng)
        encoder = TableEncoder(4, 8).eval()
        first = encoder(summary, torch.tensor([[1, 2, 3], [0, 0, 0]]), cards)
        second = encoder(summary, torch.tensor([[2, 3, 1], [0, 0, 0]]), cards)
        torch.testing.assert_close(first, second)
        empty = encoder(summary[1:], torch.zeros((1, 1), dtype=torch.long), cards[:0])
        torch.testing.assert_close(first[1:], empty)

    def test_table_reads_own_hand_and_visible_permanents_only(self):
        from jepa_table import Cards

        d = dict(
            nums=np.zeros((1, 7, 80)),
            cats=np.zeros((1, 7, 3), dtype=int),
            card=np.zeros((1, 7), dtype=int),
            kind=np.full((1, 7), 3),
        )
        c = d["cats"][0]
        c[:, 0] = [1, 2, 2, BATTLE, BATTLE, 3, 4]
        c[:, 1] = [1, 2, 1, 1, 1, 1, 1]
        c[:, 2] = [0, 0, 0, 2, 1, 0, 0]
        d["card"][0, [0, 1, 5, 6]] = 99
        cards = Cards()
        with (
            patch("jepa_table.unpack", return_value=d),
            patch("jepa_table.positions", return_value=None),
            patch("jepa_table.effects", return_value=np.zeros((1, 10))),
        ):
            cards.add([b"test"])
        indices, vectors = cards.pack()
        self.assertEqual(indices.tolist(), [[1, 2, 3]])
        self.assertEqual(vectors[:, :3].tolist(), [[0, 0, 1], [0, 1, 0], [1, 0, 0]])

    def test_table_rejects_rivals_and_future_targets_outside_split(self):
        import torch
        from jepa_table import fit

        x = torch.zeros((2, 4))
        y = torch.tensor([0.0, 1.0])
        mask = torch.tensor([True, False])
        indices = torch.zeros((2, 1), dtype=torch.long)
        cards = torch.empty((0, 8))
        links = torch.full((2, 2), -1)
        rivals = torch.tensor([1, 0])
        data = x, y, None, links, indices, cards, rivals
        with self.assertRaisesRegex(ValueError, "rival outside"):
            fit(data, mask, 115, 1)
        rivals.fill_(-1)
        links[0, 0] = 1
        with self.assertRaisesRegex(ValueError, "target outside"):
            fit(data, mask, 115, 1)

    def test_guided_profiles_share_tempo_moves(self):
        from types import SimpleNamespace

        for profile in ("guide", "distribution"):
            p = Pilot(
                SimpleNamespace(cfg=dict(profile=profile, budget=4, first=1, asks=[])),
                0,
            )
            row = dict(turn=3, actor=0, base=0, ask="Priority")
            with patch("jepa_turn.tempo_options", return_value=[]) as menu:
                self.assertEqual(p.decide(None, row, None, 0), 0)
                menu.assert_called_once_with(row, False)

    def test_resource_review_honors_only_selected_pair(self):
        from jepa_turn import needs_review

        offer = dict(
            ask="Priority", names=["CastSpell A", "CastSpell B", "ActivateAbility C"]
        )
        self.assertFalse(needs_review(offer, 1))
        self.assertTrue(needs_review(offer, 2))
        self.assertTrue(needs_review(dict(ask="May", names=["No", "Yes"]), 1))
        self.assertTrue(
            needs_review(dict(ask="Priority", names=["PlayLand A", "PlayLand B"]), 1)
        )

    def test_distribution_adapts_to_disagreeing_draws(self):
        from jepa_turn import distribution_choice

        def vote(deltas):
            return distribution_choice([[0.4, 0.4 + d] for d in deltas], 0.03)

        self.assertEqual(vote([0.04, 0.06]), 1)
        self.assertIsNone(vote([0.3, 0]))
        self.assertEqual(vote([0.3, 0, 0, 0]), 0)
        self.assertEqual(vote([0.13, -0.04, 0.09, 0.06]), 1)
        self.assertEqual(vote([0.3, -0.1, 0.25, -0.05]), 0)
        self.assertEqual(vote([0.2, -0.21, 0.07, 0.08]), 0)
        self.assertEqual(vote([-0.05, -0.01]), 0)
        with self.assertRaises(ValueError):
            vote([float("nan"), 0.03])

    def test_review_checks_later_reversal(self):
        from types import SimpleNamespace

        rater = SimpleNamespace(values=lambda states, seat: np.asarray(states))
        pilot = Pilot(SimpleNamespace(cfg={}, rater=rater), 0)
        for gains, deltas, accept in [
            ([0.05, 0.06], [0.02], True),
            ([0.15, 0.01], [0.00, 0.00], False),
            ([0.10, 0.10], [-0.1, -0.2], False),
            ([0.03, 0.04], [-0.01, 0.05], True),
        ]:
            probe = dict(choices=[1, 2, 3])
            outcomes = iter(deltas)
            h = SimpleNamespace(ask=lambda *args: [0.5, 0.5 + next(outcomes)])
            self.assertEqual(
                pilot.sustained(
                    h,
                    probe,
                    2,
                    random.Random(9),
                    {},
                    [[0.3, 0.1, 0.3 + v] for v in gains],
                    0.03,
                ),
                accept,
            )
            self.assertEqual(probe["review"]["choices"], [1, 3])
            self.assertEqual(len(probe["review"]["trials"]), len(deltas))

    def test_follow_resumes_at_first_turn_outside_forecast(self):
        from types import SimpleNamespace

        cfg = dict(budget=20, first=1, margin=0.03, profile="follow", asks=[])
        policy = SimpleNamespace(
            cfg=cfg,
            rater=SimpleNamespace(values=lambda states, seat: np.array([0.2, 0.4])),
        )
        host = SimpleNamespace(ask=lambda *args: [dict(turn=8), dict(turn=8)])
        p = Pilot(policy, 0)
        probe = dict(turn=4, choices=[0, 1], trials=[], names=["a", "b"], horizon=1)
        self.assertEqual(
            p.extend(
                host,
                probe,
                random.Random(3),
                {},
                [[0.2, 0.2]],
                [dict(x="01"), dict(x="02")],
            ),
            1,
        )
        self.assertEqual(probe["follow_through"], 7)
        with patch("jepa_turn.tempo_options", return_value=[]) as candidates:
            for t in (4, 5, 6, 7, 8):
                self.assertEqual(
                    p.decide(
                        host, dict(turn=t, ask="Priority", actor=0, base=0), None, t
                    ),
                    0,
                )
            self.assertEqual(candidates.call_count, 1)
            self.assertEqual(candidates.call_args.args[0]["turn"], 8)

    @unittest.skipUnless(
        os.getenv("JEPA_SEGMENTS"), "requires the segmented search actor"
    )
    def test_native_formations_run_against_identical_sample(self):
        host = Host(
            "train.json", [24, 27], "115", MODE, actor=os.environ["JEPA_SEGMENTS"]
        )
        try:
            w = Watch(host, segments=True)
            row = w.ask("start", 140003030, 2)
            for _ in range(8):
                row = w.ask("play", row["base"])
            self.assertEqual(row["ask"], "DeclareAttackers")
            outcomes = w.ask("formation", 157, 1, {})
            self.assertIsInstance(outcomes, list)
            self.assertGreaterEqual(len(outcomes), 3)
            self.assertGreaterEqual(len(outcomes[0]["steps"]), 2)
            self.assertEqual(
                outcomes[0]["state"], w.ask("conditioned", 157, [row["base"]], 1, {})[0]
            )
            self.assertEqual(outcomes, w.ask("formation", 157, 1, {}))
            for step in outcomes[-1]["steps"]:
                check_root(step["row"], row)
                self.assertNotIn("truth", step["row"])
                row = w.ask("play", step["pick"])
            self.assertNotIn("error", row)
        finally:
            host.close()

    @patch("jepa_combat.describe", lambda row, i, names: str(i))
    def test_attack_group_needs_all_choices_in_both_futures(self):
        from jepa_combat import evaluate
        from jepa_worlds import fingerprint
        from types import SimpleNamespace
        from collections import Counter

        row = dict(ask="DeclareAttackers", turn=3, actor=0, base=0, x="040000040200")
        follow = dict(row, x="04000004020001")
        policy = SimpleNamespace(
            cfg=dict(budget=1, margin=0.03),
            names=[],
            rater=SimpleNamespace(values=lambda xs, seat: np.array(xs)),
        )

        class Host:
            def __init__(self, changed):
                self.changed = changed
                self.n = 0

            def ask(self, cmd, salt, depth, prior):
                self.n += 1
                second = (
                    dict(follow, x="04000004020002")
                    if self.n == 2 and self.changed
                    else follow
                )
                return [
                    dict(
                        steps=[dict(row=row, pick=pick), dict(row=second, pick=pick)],
                        state=0.3 + 0.5 * pick,
                    )
                    for pick in (0, 1)
                ]

        for changed in (True, False):
            probe = dict(
                index=7,
                ask=row["ask"],
                turn=3,
                observation=fingerprint(row),
                horizon=1,
                choices=[0, 1],
                trials=[],
            )
            plan = evaluate(
                Host(changed), probe, policy, 0, random.Random(5), {}, Counter()
            )
            self.assertEqual(len(plan), 0 if changed else 2)
            if plan:
                agent = Pilot(policy, 0)
                agent.probes.append(plan[0])
                agent.formation.extend(plan[1:])
                self.assertFalse(agent.done())
                self.assertEqual(agent.decide(None, follow, None, 8), 1)
                self.assertTrue(agent.done())
                agent.formation.extend(plan[1:])
                self.assertEqual(
                    agent.decide(None, dict(follow, x="04000004020003"), None, 8), 0
                )
                self.assertEqual(agent.cost["discarded"], 1)

    def test_relative_gain(self):
        from jepa_turn import pressure_margin

        self.assertAlmostEqual(pressure_margin([[0.02, 0.03]], 0.04), 0.01)
        self.assertAlmostEqual(pressure_margin([[0.1, 0.5], [0.9, 0.5]], 0.04), 0.04)
        self.assertAlmostEqual(pressure_margin([[1.0, 0]], 0.04), 0.06)
        with self.assertRaises(ValueError):
            pressure_margin([[float("nan"), 0.5]], 0.03)

    def test_paired_models_flip_exactly_and_reject_live_input(self):
        import torch
        from jepa_dual import Opposed, DualRater

        net = Opposed(8)
        x = torch.randn(7, 2, 8)
        self.assertTrue(torch.allclose(net(x), -net(x.flip(1))))
        r = DualRater.__new__(DualRater)
        for sample in (
            dict(actor=0, node=0),
            dict(actor=0),
            dict(actor=0, truth=[]),
            dict(actor=0, sampled_opponent=dict(actor=0)),
        ):
            with self.assertRaises(ValueError):
                r.values([sample], 0)
        np.testing.assert_equal(r.values([dict(winner=0), dict(winner=1)], 0), [1, 0])

    def test_sequence_uses_only_proactive_plays_in_own_empty_main(self):
        from jepa_turn import CAST, STACK, sequence_options

        row = dict(ask="Priority", base=0, x="040000040600")
        data = dict(
            kind=np.zeros((1, 10), dtype=int),
            nums=np.zeros((1, 10, 20)),
            cats=np.zeros((1, 10, 9), dtype=int),
            ptrs=np.zeros((1, 10, 1), dtype=int),
        )
        c, n = data["cats"][0], data["nums"][0]
        c[0, 3], c[4:, 8] = 4, [1, 1, CAST, 3, 3, 0]
        n[1, 18:20] = 1
        data["ptrs"][0, 4:, 0] = [1, 2, 3, 4, 4, 255]
        baseline = [1]
        with patch("jepa_turn.unpack", return_value=data):
            self.assertEqual(sequence_options(row, baseline), [1, 2, 3])
            n[8, 11] = 0.125
            self.assertEqual(sequence_options(row, baseline), [1, 2, 3, 4])
            self.assertEqual(baseline, [1])
            c[4, 8] = CAST
            self.assertEqual(sequence_options(row, []), [1, 3, 4])
            c[0, 3] = 6
            self.assertEqual(sequence_options(row, []), [])
            c[0, 3], n[1, 19] = 10, 0
            self.assertEqual(sequence_options(row, []), [])
            n[1, 19], data["kind"][0, 3], c[3, 0] = 1, 3, STACK
            self.assertEqual(sequence_options(row, []), [])
            with self.assertRaises(ValueError):
                sequence_options(dict(row, truth=[]), [])

    def test_hold_requires_answer_and_legal_pass(self):
        from jepa_turn import CAST, PASS, hold_option

        row = dict(ask="Priority", base=0, x="040000040200")
        data = dict(
            cats=np.zeros((1, 6, 9), dtype=int),
            ptrs=np.zeros((1, 6, 1), dtype=int),
            card=np.zeros((1, 6), dtype=int),
        )
        c = data["cats"][0]
        c[0, 3], c[4, 8] = 4, CAST
        with patch("jepa_turn.unpack", return_value=data):
            self.assertIsNone(hold_option(row, ["type: instant"]))
            c[5, 7] = PASS
            self.assertEqual(hold_option(row, ["exile target creature"]), 1)
            self.assertIsNone(hold_option(row, ["type: creature"]))
            c[0, 3] = 11
            self.assertIsNone(hold_option(row, ["type: instant"]))

    def test_recovery_shortlist_and_long_evidence(self):
        class Study:
            cfg = {"margin": 0.03}

            def ask(self, cmd, salt, choices, horizon, weights):
                self.samples.append((cmd, salt, choices, horizon))
                return [dict(turn=10, value=z) for z in (0.3, next(self.futures))]

            def values(self, states, seat):
                return np.array([s["value"] for s in states])

        for second, action in ((0.29, 3), (0.42, 2)):
            study = Study()
            study.samples = []
            study.futures = iter([0.41, second])
            study.rater = study
            agent = Pilot(study, 0)
            probe = dict(
                choices=[3, 1, 2],
                chosen=3,
                horizon=0,
                trials=[],
                names=["v115", "worse", "equal"],
            )
            views = [dict(x=x) for x in ("a", "b", "c")]
            pick = agent.extend(
                study, probe, random.Random(1), {}, [[0.30, 0.15, 0.30]], views
            )
            self.assertEqual(pick, action)
            self.assertEqual(len(set(salt for _, salt, _, _ in study.samples)), 2)
            self.assertTrue(
                all(
                    cmd == "conditioned" and choices == [3, 2] and horizon == 3
                    for cmd, _, choices, horizon in study.samples
                )
            )
            if action == 2:
                self.assertEqual(probe["names"], ["v115", "equal"])
                self.assertEqual(len(probe["trials"]), 2)
                self.assertEqual(probe["screen"]["choices"], [3, 1, 2])
            self.assertEqual(
                agent.extend(
                    study, probe, random.Random(1), {}, [[0.30, 0.3]], views[:1] * 2
                ),
                3,
            )
            self.assertEqual(
                agent.extend(
                    study, probe, random.Random(1), {}, [[0.80, 0.8]], views[:2]
                ),
                3,
            )

    @patch("jepa_turn.tempo_options", return_value=[1])
    @patch("jepa_turn.describe", lambda r, i, names: ("CastSpell A", "Pass")[i])
    def test_contested_forecast(self, choices):
        class Policy:
            cfg = dict(
                profile="consensus",
                budget=1,
                first=1,
                asks=[],
                margin=0.03,
                horizon=0,
                width=0,
                legacy=False,
                condition=True,
            )
            names = []
            belief = None

            def values(self, states, seat):
                return np.array([s["score"] for s in states])

        row = dict(turn=8, actor=0, ask="Priority", x="00", base=0)
        for second, third, pick in (
            (0.5, 0.51, 0),
            (0.5, 0.53, 1),
            (0.5, None, 0),
            (0.54, None, 1),
        ):
            deltas = iter([0.6, second, third])

            class Engine:
                def ask(self, command, salt, moves, horizon, weights):
                    value = next(deltas)
                    if value is None:
                        return dict(error="missing")
                    return [dict(turn=10, score=x) for x in (0.5, value)]

            policy = Policy()
            policy.rater = policy
            player = Pilot(policy, 0)
            self.assertEqual(player.decide(Engine(), row, None, 0), pick)
            probe = player.probes[0]
            self.assertEqual("tie_break" in probe, second == 0.5)
            if "tie_break" in probe:
                self.assertEqual(probe["tie_break"]["horizon"], 1)
                self.assertNotIn(
                    probe["tie_break"]["salt"], [s["salt"] for s in probe["trials"]]
                )

    def test_resource_risk_uses_acting_field(self):
        data = dict(
            nums=np.zeros((2, 5, 12)), cats=np.zeros((2, 5, 3)), kind=np.full((2, 5), 3)
        )
        data["cats"][:, :, 0] = BATTLE
        data["cats"][:, :, 2] = 1
        data["nums"][:, :3, 8] = 1
        pair = [dict(actor=0, x="00"), dict(actor=0, x="01")]
        with patch("jepa_turn.unpack", return_value=data):
            self.assertFalse(resource_risk(pair, 0))
            data["nums"][1, 2, 8] = 0
            self.assertTrue(resource_risk(pair, 0))
            data["nums"][:, :, 8] = 0
            data["nums"][0, 0, 5] = 1
            self.assertTrue(resource_risk(pair, 0))
            data["cats"][:, 0, 2] = 2
            self.assertFalse(resource_risk(pair, 0))
        with self.assertRaises(ValueError):
            resource_risk(pair, 1)
        with self.assertRaises(ValueError):
            resource_risk([pair[0], dict(winner=0, truth=[])], 0)

    @patch("jepa_turn.tempo_options", return_value=[1])
    @patch("jepa_turn.describe", lambda r, i, names: ("CastSpell A", "CastSpell B")[i])
    def test_priority_reserves_final_search(self, choices):
        class Policy:
            cfg = dict(
                profile="priority",
                budget=4,
                first=1,
                asks=[],
                margin=0.03,
                horizon=0,
                width=2,
                legacy=False,
                condition=True,
            )
            names = []
            belief = None

        class Engine:
            count = 0

            def ask(self, *args):
                self.count += 1
                return dict(error="long priority window")

        agent = Pilot(Policy(), 0)
        agent.probes.extend([{}] * 3)
        h = Engine()
        row = dict(turn=7, actor=0, ask="Priority", x="00", base=0)
        self.assertEqual(agent.decide(h, row, None, 5), 0)
        self.assertEqual(h.count, 0)
        with patch("jepa_turn.unpack", return_value=dict(ptrs=np.full((1, 1, 4), 255))):
            self.assertEqual(agent.decide(h, dict(row, ask="ChooseTarget"), None, 6), 0)
        self.assertEqual(h.count, 1)
        self.assertTrue(agent.done())

    def test_exchange_and_reply(self):
        self.assertEqual(cascade_choice([0.4, 0.8, 0.4], [0.3, 0.1, 0.5], 0.03), 2)
        self.assertEqual(cascade_choice([0.4, 0.1], [0.3, 0.9], 0.03), 0)
        self.assertEqual(cascade_choice([0.4, 0.6], [0.3, 0.6], 0.03), 1)

    def test_color_assignment(self):
        white = mana("Type: Basic Land — Plains")
        dual = mana("Type: Land — Island Plains")
        self.assertTrue(affordable(["U", "W"], [white, dual]))
        self.assertFalse(affordable(["U", "U"], [white, dual]))
        self.assertFalse(affordable(["2", "W"], [white, dual]))
        self.assertTrue(affordable(["B/P", "W/U"], [white]))

    def test_cached_forecasts_respect_the_whole_prefix(self):
        from tempfile import TemporaryDirectory

        class Fake:
            def __init__(self):
                self.calls = 0

            def ask(self, cmd, *args):
                if cmd == "play":
                    return dict(x="00")
                self.calls += 1
                return [dict(winner=0)]

        engine = Fake()
        with TemporaryDirectory() as folder:
            for previous, salt in [(0, 7), (0, 7), (1, 7), (0, 9)]:
                h = CachedSearch(engine, Path(folder))
                h.ask("play", previous)
                h.ask("conditioned", salt, [0, 1], 1, {})
            self.assertEqual(engine.calls, 3)

    def test_auditor_rejects_unlogged_or_single_sample_move(self):
        m = dict(index=0, turn=2, ask="May", base=0, choice=1, observation="abc")
        p = dict(m, choices=[0, 1], chosen=1, trials=[dict(salt=1, values=[0, 1])])
        data = dict(
            seed=7, seat=1, changes=[m], prompts=1, probes=[p], end=dict(winner=1)
        )
        game = dict(seed=7, format="modern")
        with self.assertRaises(ValueError):
            audit(data, game, 1)
        p["trials"].append(dict(salt=2, values=[0, 1]))
        self.assertEqual(audit(data, game, 1)["changes"], 1)
        data["changes"].clear()
        with self.assertRaises(ValueError):
            audit(data, game, 1)

    def test_opposite_deal_same_context(self):
        keys = [(2, 1, 4), (2, 1, 5), (2, 0, 4), (2, 1, 4), (3, 1, 4), (2, 1, 4)]
        for i, j in enumerate(rivals(keys).tolist()):
            if keys.count(keys[i]) == 1:
                self.assertEqual(j, -1)
            else:
                self.assertNotEqual(i, j)
                self.assertEqual(keys[j], keys[i])

    def test_open_pool_features_exclude_labels(self):
        import gzip
        import json

        with gzip.open("teacher/0000.json.gz") as f:
            row = json.load(f)[0]["rows"][0]
        with self.assertRaises(ValueError):
            Posterior.weights(None, row)
        raw = [bytes.fromhex(row["x"])]
        _, j, _, x, rates, h = inputs(raw)
        self.assertTrue(set(j).issubset(dict(row["truth"])))
        self.assertTrue(np.isfinite(x).all() and np.all(rates > 0))
        self.assertGreater(h[0], 0)
        base = positions(raw)
        richer = race(raw)
        self.assertTrue(np.isfinite(richer).all())
        np.testing.assert_array_equal(richer[:, : base.shape[1]], base)
        np.testing.assert_array_equal(richer, race(raw * 2)[:1])

    def test_splits(self):
        train, valid, test = map(games, ("development", "validation", "confirm"))
        seeds = [r["seed"] for panel in (train, valid, test) for r in panel]
        self.assertEqual(len(seeds), len(set(seeds)))
        self.assertEqual(len(test), 118)
        self.assertEqual(len({r["format"] for r in test}), 5)
        self.assertTrue(all(r["file"] == "train.json" for r in train))
        pairs = [(r["file"], *r["pair"]) for r in valid + test]
        self.assertEqual(len(pairs), len(set(pairs)))
        second = games("confirm2")
        self.assertEqual(second, games("confirm2"))
        self.assertEqual(len(second), 118)
        self.assertFalse(set(seeds).intersection(g["seed"] for g in second))

        def player_pool(rows):
            return sorted((g["file"], g["format"], i) for g in rows for i in g["pair"])

        for panel in (second[:59], second[59:]):
            self.assertEqual(player_pool(panel), player_pool(valid))
        matchups = [(g["file"], *sorted(g["pair"])) for g in valid + test + second]
        self.assertEqual(len(matchups), len(set(matchups)))

    def test_win_denominator_and_seats(self):
        raw = [
            dict(seed=i // 2, seat=i % 2, winner=w, error=e)
            for i, (w, e) in enumerate(
                [(0, None), (0, None), (None, None), (None, "failed")]
            )
        ]
        report = score(raw)
        self.assertEqual(report["mean"], 0.25)
        self.assertEqual(report["outcomes"], dict(wins=1, losses=1, draws=1, errors=1))
        raw[2]["seat"] = 1
        with self.assertRaises(ValueError):
            score(raw)

    def test_robust_choice(self):
        self.assertEqual(choose([[0.5, 0.6, 0.9], [0.5, 0.62, 0.3]], 0.04), 1)
        self.assertEqual(choose([[0.5, 0.6], [0.5, 0.4]], 0.04), 0)
        with self.assertRaises(ValueError):
            choose([[0.5, 0.6]], 0.04)
        with self.assertRaises(ValueError):
            choose([[0.1, 0.2], [0, np.nan]], 0.04)
        with self.assertRaises(ValueError):
            options(dict(ask="Priority", truth=None))
        with self.assertRaises(ValueError):
            Rater.values(None, [dict(winner=1, truth=1)], 0)
        np.testing.assert_equal(
            Rater.values(None, [dict(winner=1), dict(winner=None)], 1), [1, 0.5]
        )

    def test_mulligan_is_permutation_invariant(self):
        class Judge:
            def values(self, states, seat):
                return np.array([0.2, 0.55])

        info = dict(actor=0, hand=list("abcdefg"), redraw=False)

        def assess(i):
            return opening(i, lambda salt, h: [{}, {}], Judge())

        a = assess(info)
        b = assess(dict(info, hand=info["hand"][::-1]))
        self.assertEqual(a["trials"], b["trials"])
        self.assertTrue(a["decision"])
        with self.assertRaises(ValueError):
            assess(dict(info, seed=4))

    def test_no_other_seat_or_hidden_information(self):
        pilot = Pilot(None, 0)
        with self.assertRaises(ValueError):
            pilot.decide(None, dict(actor=1), None, 0)
        with self.assertRaises(ValueError):
            pilot.decide(None, dict(actor=0, truth=[]), None, 0)
        with self.assertRaises(ValueError):
            pilot.decide(None, dict(actor=0, node=1), None, 0)

    @patch("jepa_turn.describe", lambda row, i, names: str(i))
    def test_same_land_different_payment(self):
        class Policy:
            cfg = dict(width=2, margin=0.03, budget=1)
            names = []

            @property
            def rater(self):
                return self

            def values(self, states, seat):
                return np.asarray(states)

        class Engine:
            row = dict(x="01", actor=0, base=0, turn=3, ask="May")

            def ask(self, cmd, *args):
                if cmd != "lines" or args[-1] is not True:
                    raise AssertionError("land arm missing")
                return [
                    dict(states=[0.5, 0.8], picks=[1], next=self.row),
                    dict(states=[0.6], picks=[]),
                ]

        pilot = Pilot(Policy(), 0)
        probe = dict(choices=[0, 1], trials=[], turn=3, index=6, horizon=1)
        pilot.probes.append(probe)
        host = Engine()
        self.assertEqual(
            pilot.lines(host, probe, random.Random(1), include_base=True), 0
        )
        self.assertFalse(pilot.done())
        self.assertEqual(pilot.decide(host, host.row, None, 7), 1)
        self.assertTrue(pilot.done())

    @patch("jepa_turn.describe", lambda row, i, names: str(i))
    def test_follow_up_requires_same_observation(self):
        class Policy:
            cfg = dict(width=2, margin=0.05, budget=1)
            names = []

            @property
            def rater(self):
                return self

            def values(self, states, seat):
                return np.asarray(states)

        class Engine:
            def __init__(self, changed):
                self.changed = changed
                self.row = dict(x="01", actor=0, base=0, turn=4, ask="ChooseTarget")

            def ask(self, *args):
                row = dict(self.row)
                if self.changed:
                    self.row["x"] = "02"
                return [
                    dict(states=[0.5], picks=[]),
                    dict(states=[0.4, 0.85], picks=[1], next=row),
                ]

        for changed in (False, True):
            pilot = Pilot(Policy(), 0)
            engine = Engine(changed)
            probe = dict(choices=[0, 1], trials=[], turn=4, index=4, horizon=0)
            pilot.probes.append(probe)
            result = pilot.lines(engine, probe, random.Random(1))
            self.assertEqual(result, 0 if changed else 1)
            if changed:
                self.assertIsNone(pilot.pending)
            else:
                self.assertFalse(pilot.done())
                self.assertEqual(pilot.decide(engine, engine.row, None, 5), 1)
                self.assertTrue(pilot.done())

    @unittest.skipUnless(os.getenv("JEPA_CAMPAIGN"), "native campaign actor")
    def test_native_visible_sampling_and_watch(self):
        new = Host(
            "train.json", [36, 39], "115", MODE, actor=os.environ["JEPA_CAMPAIGN"]
        )
        old = Host("train.json", [36, 39], "115", MODE)
        try:
            watch = Watch(new)
            seed = 131001616
            left = watch.ask("start", seed, 2)
            right = old.ask("start", seed, 2)
            for idx in range(48):
                check_root(right, left)
                left = watch.ask("play", left["base"])
                right = old.ask("finish" if not idx else "play", right["base"])
            check_root(right, left)
            picks = [left["base"], 1 - left["base"]]
            direct = watch.ask("conditioned", 47, picks, 0, {})
            self.assertIsInstance(direct, list)
            dual = watch.ask("opposed", 47, picks, 0, {})
            self.assertNotIn("sampled_opponent", left)
            self.assertIsInstance(dual, list)
            self.assertEqual(dual, watch.ask("opposed", 47, picks, 0, {}))
            for state in dual:
                if "winner" not in state:
                    sampled = state.pop("sampled_opponent")
                    self.assertNotIn("truth", sampled)
                    self.assertEqual(sampled["turn"], state["turn"])
                    self.assertEqual(sampled["actor"], 1 - state["actor"])
            self.assertEqual(dual, direct)
            self.assertEqual(direct, watch.ask("conditioned", 47, picks, 0, {}))
            lines = watch.ask("lines", 47, picks, 0, {}, 3)
            self.assertEqual([v["states"][0] for v in lines], direct)
            for state in direct:
                self.assertNotIn("truth", state)
                if "x" in state:
                    self.assertEqual(state["actor"], left["actor"])
                    self.assertTrue(
                        np.isfinite(positions([bytes.fromhex(state["x"])])).all()
                    )
            self.assertIn("error", watch.ask("lines", 47, picks, 0, {}, 9))
            self.assertIn("error", watch.ask("branch", 0, 0))
            left = watch.ask("play", left["base"])
            right = old.ask("play", right["base"])
            check_root(right, left)
        finally:
            new.close()
            old.close()

    @unittest.skipUnless(os.getenv("JEPA_CAMPAIGN"), "native campaign actor")
    def test_native_opening(self):
        old = Host("train.json", [36, 39], "115", MODE)
        new = Host(
            "train.json", [36, 39], "115", MODE, actor=os.environ["JEPA_CAMPAIGN"]
        )
        try:
            seed = 131001616
            info = new.ask("opening", seed, 1)
            self.assertEqual(set(info), {"actor", "hand", "redraw"})
            self.assertEqual(len(info["hand"]), 7)
            check_root(
                old.ask("start", seed, 2),
                new.ask("start_opening", seed, 1, info["redraw"]),
            )
            self.assertIn(
                "error", new.ask("start_opening", seed, 1, not info["redraw"])
            )
        finally:
            old.close()
            new.close()
