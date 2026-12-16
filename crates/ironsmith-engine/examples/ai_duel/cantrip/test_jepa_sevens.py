"""Exercise London data integrity and the native training-only boundary."""

from pathlib import Path
import os, subprocess, copy, unittest, json
from jepa_sevens import requests, validate, PROGRAM, load, schedule


class Seven(unittest.TestCase):
    def setUp(self):
        self.job = dict(pair=[0, 1], format="legacy", seeds=[1])
        self.lists = [dict(main={k: 7}, format="legacy", split="train") for k in "ab"]
        seats = [
            dict(initial=dict(actor=i, hand=[k] * 7, redraw=i == 1), kept=[k] * (7 - i))
            for i, k in enumerate("ba")
        ]
        self.item = dict(pair=[0, 1], games=[dict(seed=1, seats=seats)])

    def test_parity(self):
        validate(self.item, self.job, self.lists)
        with self.assertRaises(ValueError):
            validate(self.item, self.job, self.lists[::-1])

    def test_leaks(self):
        for key in ("library", "seed", "label", "winner"):
            r = copy.deepcopy(self.item)
            r["games"][0]["seats"][0]["initial"][key] = 0
            with self.assertRaises(ValueError):
                validate(r, self.job, self.lists)

    def test_mulligan(self):
        self.item["games"][0]["seats"][1]["initial"]["redraw"] = False
        with self.assertRaises(ValueError):
            validate(self.item, self.job, self.lists)

    def test_splits(self):
        jobs = schedule(4)
        bulk = [dict(row, seeds=[s + 1000000 for s in row["seeds"]]) for row in jobs]
        result = requests(jobs, bulk)
        self.assertEqual(sum(len(j["seeds"]) for j in result), 3648)
        self.assertEqual(len({tuple(sorted(j["pair"])) for j in result}), 304)
        jobs[396] = jobs[0]
        with self.assertRaises(ValueError):
            requests(jobs, bulk)

    @unittest.skipUnless(os.environ.get("SEVENS_RUN"), "native reader required")
    def test_reject_nontraining(self):
        decks = load(Path("train.json"))["decks"]
        train = next(
            i
            for i, d in enumerate(decks)
            if d["split"] == "train" and d["format"] == "modern"
        )
        other = next(
            i
            for i, d in enumerate(decks)
            if d["split"] != "train" and d["format"] == "modern"
        )
        p = subprocess.run(
            [Path(os.environ["SEVENS_RUN"]) / PROGRAM, "opening-training"],
            input=json.dumps([[train, other], [1]]) + "\n",
            text=True,
            capture_output=True,
        )
        self.assertNotEqual(p.returncode, 0)
        self.assertIn("training lists", p.stderr)
        self.assertFalse(p.stdout)
