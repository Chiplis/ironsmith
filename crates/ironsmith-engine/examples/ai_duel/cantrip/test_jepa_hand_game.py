import os, unittest
from copy import deepcopy
from pathlib import Path
from types import SimpleNamespace
from jepa_hand_game import compare, Replay, CODE
from jepa_frontier import load
from jepa_match import Watch, verify, play
from jepa_turn import TurnPlanner
from jepa_worlds import MODE, Host, read, fingerprint


def menu():
    return dict(turn=3, actor=1, base=1, x="aa", ask="Priority")


class Match(unittest.TestCase):
    def setUp(self):
        self.cfg = dict(
            value="both",
            profile="resources",
            segments=True,
            watch=True,
            condition=True,
            actor_sha256="same",
            position_sha256="same",
            code_sha256={},
            budget=64,
            margin=0.029,
        )
        self.model = dict(
            self.cfg,
            hand_history=True,
            code_sha256=dict.fromkeys(CODE, "sha"),
            history_sha256="123",
            history_fit_sha256="125",
            history_report_sha256="456",
            texts_sha256="789",
        )

    def pair(self, **change):
        return [dict(cfg=dict(self.model, **change)), dict(cfg=self.cfg.copy())]

    def test_control(self):
        self.assertEqual(compare(self.pair()), ["four-turn hand prior", "uniform"])
        for change in [
            dict(segments=False),
            dict(profile="guide"),
            dict(legacy=True),
            dict(posterior=True),
            dict(windows=True),
            dict(formation=True),
            dict(value="mix"),
            dict(budget=63),
            dict(margin=0.021),
            dict(history_sha256=None),
            dict(hand_history=False),
            dict(actor_sha256="new"),
        ]:
            with self.assertRaises(ValueError):
                compare(self.pair(**change))

    def test_replay(self):
        obs = fingerprint(menu())
        valid = dict(mode="model", weights=dict(Swamp=0.9), frames=[obs])
        model = SimpleNamespace(predict=lambda m, row: deepcopy(valid))
        entry = dict(index=2, hand_history=deepcopy(valid), observation=obs)
        data = dict(seat=1, probes=[entry])
        replay = Replay(data, model)
        replay.check(2, menu())
        replay.finish()
        with self.assertRaises(ValueError):
            Replay(data, model).finish()
        for change in [
            dict(weights={"Swamp": 1.1}),
            dict(frames=["wrong"]),
            dict(weights={}),
            dict(mode="empty"),
        ]:
            entry["hand_history"] = dict(valid, **change)
            with self.assertRaises(ValueError):
                Replay(data, model).check(2, menu())

    @unittest.skipUnless(os.getenv("JEPA_HAND"), "native search")
    def test_native(self):
        a = Path(os.environ["JEPA_HAND"])
        ref = read(a / "dev/000.json.gz")
        game = ref["game"]
        cfg = load(a / "resources-segments/settings.json")["cfg"]
        control = TurnPlanner(a, cfg)
        self.assertIsNone(control.new(0).hand_memory)
        candidate = TurnPlanner(a, dict(cfg, hand_history=True, budget=1))
        # Allow only one probe in this plumbing check. The tournament uses the full budget.
        player = candidate.new(0)
        self.assertIsNot(player.hand_memory, candidate.new(0).hand_memory)
        original = Host(
            game["file"], game["pair"], "115", MODE, actor=a / "actor-segments"
        )
        sent = []

        class Traced:
            def ask(self, cmd, *args):
                if cmd == "conditioned":
                    sent.append(args[3])
                return host.ask(cmd, *args)

        try:
            host = Watch(original, segments=True)
            data = play(Traced(), game["seed"], 0, player, ref)
        finally:
            original.close()
        self.assertIn("winner", data["end"])
        self.assertTrue(sent and sent[0])
        stored = data["probes"][0]["hand_history"]["weights"]
        self.assertTrue(all(w == stored for w in sent))
        verify(game, data, candidate.history)
        print("native hand test", len(sent), len(stored), data["prompts"], flush=True)
