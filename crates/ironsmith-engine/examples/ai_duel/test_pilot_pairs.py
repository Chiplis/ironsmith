"""Protect paired comparisons against contaminated controls and missing games."""

import copy
import unittest
from pilot_pairs import schedule
from report_pilots import audit


class PilotTest(unittest.TestCase):
    def setUp(self):
        self.data = dict(
            decks=[
                dict(style=s, main={s: 60}, split="test", format="modern")
                for s in ("combo", "tempo")
            ]
        )
        ((pair, seed),) = schedule(self.data, 1, 1)
        games = [
            dict(
                pair=pair,
                seed=seed + p,
                seat=seat,
                probe=0,
                error=None,
                winner=1,
                events=[{"large_body_turn": 8}, {"large_body_turn": 4}],
            )
            for p in (0, 1)
            for seat in (2, p)
        ]
        games[1]["winner"] = 0
        self.row = dict(
            pair=pair, seed=seed, games=games, meta={"version": 1}, error=None
        )

    def report(self, *rows):
        return audit(self.data, rows, 1, 1, {"version": 1})

    def test_deck_stays_with_pilot_on_draw(self):
        r = self.report(self.row)
        self.assertEqual(r["candidate"]["wins"], 2)
        self.assertEqual(r["baseline"]["wins"], 1)
        self.assertEqual(r["candidate"]["large_by_four"], 1)
        self.assertEqual(r["pilot_net_wins"], {0: 1})
        self.assertEqual(r["gained"], [self.row["seed"]])
        self.assertEqual(r["opponents"]["tempo"]["games"], 2)

    def test_rejects_missing_repeated_or_corrupted_games(self):
        with self.assertRaises(ValueError):
            self.report()
        with self.assertRaises(ValueError):
            self.report(self.row, self.row)
        for key, value in (
            ("seat", 1),
            ("probe", 1),
            ("error", "timeout"),
            ("seed", 4),
        ):
            row = copy.deepcopy(self.row)
            row["games"][0][key] = value
            with self.assertRaises(ValueError):
                self.report(row)
        self.row["meta"] = {}
        with self.assertRaises(ValueError):
            self.report(self.row)

    def test_disjoint_test_lists(self):
        self.data["decks"][0]["split"] = "train"
        with self.assertRaises(ValueError):
            self.report(self.row)
        self.data["decks"][0].update(split="test", main={"tempo": 60})
        with self.assertRaises(ValueError):
            self.report(self.row)

    def test_declared_pilot_styles_play_only_external_opponents(self):
        self.data["decks"] += [
            dict(style="control", main={"control": 60}, split="test", format="modern")
        ]
        self.data["pilot_styles"] = ["control", "tempo"]
        self.assertEqual(
            [pair for pair, _ in schedule(self.data, 10, 1)], [[1, 0], [2, 0]]
        )
        for wrong in [["aggro"], ["invalid"], ["tempo", "tempo"], [], "tempo"]:
            self.data["pilot_styles"] = wrong
            with self.assertRaises(ValueError):
                schedule(self.data, 10, 1)

    def test_reference_checks_card_contents_seed_and_complete_schedule(self):
        from strategy_reference import compare

        deck = dict(
            style="combo",
            format="modern",
            name="Esper Goryo",
            split="test",
            id="test",
            main={"Goryo's Vengeance": 4, "Atraxa, Grand Unifier": 4, "Plains": 52},
        )
        data = {"decks": [deck]}
        row = dict(
            index=0,
            id="test",
            format="modern",
            name=deck["name"],
            kept=9,
            reanimator=6,
            samples=10,
            seed=50,
        )
        self.assertEqual(compare(data, [row], 50, 10)["combo"]["candidate_rate"], 0.6)
        for rows in ([], [row, row], [dict(row, seed=51)], [dict(row, reanimator=11)]):
            with self.assertRaises(ValueError):
                compare(data, rows, 50, 10)
        deck["main"] = {"Plains": 60}
        with self.assertRaises(ValueError):
            compare(data, [row], 50, 10)

    def test_prowess_keeps_must_be_a_subset_in_every_land_bucket(self):
        from strategy_reference import prowess_reference

        deck = dict(
            style="aggro",
            format="modern",
            name="UR Cutter Prowess",
            split="test",
            id="a",
            main={"Monastery Swiftspear": 4, "Cori-Steel Cutter": 4, "Mountain": 52},
        )
        row = dict(
            index=0,
            id="a",
            format="modern",
            name=deck["name"],
            samples=10,
            seed=1,
            kept=8,
            prowess=6,
            kept_by_lands=[0, 2, 5, 1, 0, 0, 0, 0],
            prowess_by_lands=[0, 1, 4, 1, 0, 0, 0, 0],
        )

        def report(r):
            return prowess_reference({"decks": [deck]}, [r], 1, 10)

        self.assertEqual(report(row)["candidate_rate"], 0.6)
        for bad in (
            dict(row, prowess=8),
            dict(row, prowess_by_lands=[0, 3, 3, 0, 0, 0, 0, 0]),
        ):
            with self.assertRaises(ValueError):
                report(bad)
        del deck["main"]["Monastery Swiftspear"]
        deck["main"]["Mountain"] += 4
        with self.assertRaises(ValueError):
            report(row)

    def test_lock_counts_upkeeps_and_only_observes_the_pilot(self):
        self.row["games"][1]["events"] = [
            {"silenced_turns": 3, "silenced_last": 9, "scepter_loaded": 1},
            {"silenced_turns": 8},
        ]
        self.row["games"][3]["events"] = [
            {},
            {"silenced_turns": 1, "silenced_last": 19},
        ]
        candidate = self.report(self.row)["candidate"]
        self.assertEqual(candidate["silenced_turns_games"], 2)
        self.assertEqual(candidate["silenced_upkeeps"], 4)
        self.assertEqual(candidate["repeated_silence_games"], 1)
        self.assertEqual(candidate["scepter_loaded_games"], 1)

    def test_wildfire_payments_and_development_count_once_per_pilot_game(self):
        self.row["games"][1]["events"] = [
            {"draw_sac_land": 3, "wild_bridge": 2, "four_lands_turn": 3},
            {"draw_sac_well": 1},
        ]
        self.row["games"][3]["events"] = [
            {"draw_sac_land": 3, "four_lands_turn": 2},
            {"chrysalis_turn": 4, "four_lands_turn": 4, "familiar_turn": 5},
        ]
        c = self.report(self.row)["candidate"]
        self.assertEqual(c["draw_sac_land_games"], 1)
        self.assertEqual(c["draw_sac_well_games"], 0)
        self.assertEqual(c["wild_bridge_games"], 1)
        self.assertEqual(c["four_lands_by_three"], 1)
        self.assertEqual(c["chrysalis_by_four"], 1)
        self.assertEqual(c["familiar_by_three"], 0)

    def test_jund_reference_checks_curve_buckets_and_required_cards(self):
        from strategy_reference import wildfire_reference

        d = dict(
            id="x",
            name="Jund Wildfire",
            format="pauper",
            style="midrange",
            split="test",
            main={
                "Cleansing Wildfire": 4,
                "Ichor Wellspring": 4,
                "Writhing Chrysalis": 4,
                "Mountain": 48,
            },
        )
        line = dict(
            id="x",
            name=d["name"],
            format=d["format"],
            index=0,
            seed=55,
            samples=10,
            kept=8,
            wildfire=6,
            kept_by_lands=[0, 1, 4, 2, 1, 0, 0, 0],
            wildfire_by_lands=[0, 0, 3, 2, 1, 0, 0, 0],
        )

        def checked(rows):
            return wildfire_reference({"decks": [d]}, rows, 55, 10)

        self.assertEqual(checked([line])["wildfire"]["rate"], 0.6)
        for rows in [
            [],
            [line, line],
            [dict(line, seed=54)],
            [dict(line, wildfire_by_lands=[0, 1, 2, 2, 1, 0, 0, 0])],
        ]:
            with self.assertRaises(ValueError):
                checked(rows)
        d["main"]["Forest"] = d["main"].pop("Ichor Wellspring")
        with self.assertRaises(ValueError):
            checked([line])
