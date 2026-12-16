import unittest
from pilot_pairs import schedule
from report_pilots import outcome
from faerie_reference import compare, MATCHES, REQUIRED


class FaerieTests(unittest.TestCase):
    def setUp(self):
        def deck(name, cards, style):
            return dict(
                name=name,
                main={**dict.fromkeys(cards, 1), "Mountain": 60 - len(cards)},
                style=style,
                split="test",
                format="pauper",
            )

        self.pool = dict(
            pilot_styles=["tempo"],
            decks=[deck("Dimir Control", REQUIRED + ["Swamp", "Snuff Out"], "tempo")]
            + [deck(n, m[0], "control") for n, m in MATCHES.items()],
        )
        self.rows = []
        for pair, seed in schedule(self.pool, 2, 5):
            games = []
            for p in (0, 1):
                for s in (2, p):
                    events = [{"fae_ninja": 1}, {"fae_ninja": 1}]
                    events[p] = {"fae_sprite": 1} if s == p else {}
                    games.append(
                        dict(
                            seed=seed + p,
                            pair=pair,
                            seat=s,
                            probe=0,
                            error=None,
                            winner=0,
                            events=events,
                        )
                    )
            self.rows.append(dict(pair=pair, seed=seed, error=None, games=games))

    def test_condition_on_pilot_cast_in_both_seats(self):
        result = compare(self.pool, self.rows, 2)
        self.assertEqual(
            result["cards"]["Spellstutter Sprite"]["ai"], dict(new_games=10, new_wins=5)
        )
        self.assertFalse(result["cards"]["Ninja of the Deep Hours"]["ai"])
        self.assertEqual(
            result["matchups"]["Dimir Control"]["ai"],
            dict(new_games=2, new_wins=1, base_games=2, base_wins=1),
        )

    def test_missing_records_stay_unknown(self):
        with self.assertRaises(ValueError):
            compare(self.pool, self.rows, 2, blue=True)
        d = self.pool["decks"][0]
        d["name"] = "Mono Blue Faeries"
        d["main"]["Faerie Miscreant"] = d["main"].pop("Swamp")
        d["main"]["Of One Mind"] = d["main"].pop("Snuff Out")
        r = compare(self.pool, self.rows, 2, blue=True)
        self.assertIsNone(r["matchups"]["Grixis Affinity"]["human_match_wins"])
        self.assertEqual(r["matchups"]["Ruby Storm"]["human_match_wins"], 11)

    def test_exchange_attempt_is_neither_cast_nor_unblocked_ninja(self):
        g = dict(winner=0, events=[dict(fae_swap=1), dict(fae_open_ninja=3)])
        self.assertEqual(outcome(g, 0)["fae_swap_games"], 1)
        self.assertEqual(outcome(g, 0)["fae_open_by_three"], 0)
        self.assertEqual(outcome(g, 1)["fae_open_by_three"], 1)
        self.assertEqual(outcome(g, 1)["fae_ninja_games"], 0)
