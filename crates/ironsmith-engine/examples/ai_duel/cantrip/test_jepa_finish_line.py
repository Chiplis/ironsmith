"""Reproduce a known two-move development win with the native simulator and v115."""

import os
import unittest
from pathlib import Path

from jepa_frontier import digest, load
from jepa_worlds import Host, MODE, read
from jepa_match import Watch, partial
from jepa_finish_trial import duel


@unittest.skipUnless(os.getenv("JEPA_FINISH"), "requires native development archive")
class FinishLine(unittest.TestCase):
    def test_activation_and_target_from_opening(self):
        a = Path(os.environ["JEPA_FINISH"])
        plan = load(a / "finish-trial/settings.json")
        self.assertEqual(plan["actor"], digest(a / "actor-extend"))
        self.assertEqual(plan["original"], digest(Path("actor")))
        self.assertEqual(plan["schedule"], digest(a / "dev/settings.json"))
        game = load(a / "dev/settings.json")["games"][25]
        ref = read(a / "dev/025.json.gz")
        self.assertEqual(ref["game"], game)
        self.assertEqual(ref["end"]["winner"], 1)
        host = Host(game["file"], game["pair"], "115", MODE, actor=a / "actor-extend")
        try:
            result = duel(
                Watch(host, segments=True),
                ref,
                0,
                0,
                ["unknown"] + load(Path("names.json")),
            )
        finally:
            host.close()
        self.assertEqual(
            [(m["index"], m["alternative"]) for m in result["changes"]],
            [(96, "ActivateAbility Inventor's Axe"), (97, "Pick Voldaren Epicure")],
        )
        move = next(p for p in result["probes"] if p["index"] == 96)
        self.assertGreaterEqual(
            len({t["salt"] for t in move["trials"] if "wins" in t}), 2
        )
        self.assertEqual(move["pick"]["first"], result["changes"][0]["choice"])
        second = result["changes"][1]
        self.assertEqual(
            list(move["pick"]["second"]),
            [second["observation"], second["ask"], second["base"], second["choice"]],
        )
        self.assertEqual(partial(game, result, 1)["winner"], 1)
        for end in (result["end"], partial(game, result, 2)):
            self.assertEqual((end["winner"], end["turn"], end["life"]), (0, 11, [1, 0]))


if __name__ == "__main__":
    unittest.main()
