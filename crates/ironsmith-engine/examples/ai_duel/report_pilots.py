"""Audit complete fixed-opponent comparisons and group effects by pilot list."""

from collections import Counter, defaultdict
import argparse
import json
from pathlib import Path
from outcome_games import digest
from pilot_pairs import check, schedule
from report_outcome import sign_test


def outcome(game, seat):
    e = game["events"][seat]
    return Counter(
        games=1,
        fae_ninja_by_three=int(1 <= e.get("fae_ninja_turn", 99) <= 3),
        fae_open_by_three=int(1 <= e.get("fae_open_ninja", 99) <= 3),
        fae_flier_by_one=int(e.get("fae_flier_turn") == 1),
        burn_snack_by_three=int(1 <= e.get("burn_snack_turn", 99) <= 3),
        burn_ping_by_three=int(1 <= e.get("burn_ping_turn", 99) <= 3),
        ruby_five_spells=int(e.get("ruby_peak", 0) >= 5),
        ruby_ten_spells=int(e.get("ruby_peak", 0) >= 10),
        ruby_seize_by_six=int(1 <= e.get("ruby_first_token_spell", 99) <= 6),
        dimir_four_by_four=int(1 <= e.get("dimir_four", 99) <= 4),
        dimir_black_by_two=int(1 <= e.get("dimir_black", 99) <= 2),
        silenced_upkeeps=e.get("silenced_turns", 0),
        repeated_silence_games=int(e.get("silenced_turns", 0) >= 2),
        wins=int(game["winner"] == seat),
        undecided=int(game["winner"] is None),
        ready_by_three=int(1 <= e.get("grave_ready_turn", 99) <= 3),
        four_lands_by_three=int(1 <= e.get("four_lands_turn", 99) <= 3),
        chrysalis_by_four=int(1 <= e.get("chrysalis_turn", 99) <= 4),
        familiar_by_three=int(1 <= e.get("familiar_turn", 99) <= 3),
        large_by_four=int(1 <= e.get("large_body_turn", 99) <= 4),
        **{
            k + "_games": int(e.get(k, 0) > 0)
            for k in (
                "fae_response",
                "fae_swap",
                "fae_return",
                "fae_target",
                "fae_draw",
                "fae_body",
                "fae_disrupt",
                "fae_open_ninja",
                "fae_sprite",
                "fae_ninja",
                "fae_hacker",
                "fae_flier_turn",
                "fae_ninja_turn",
                "fae_counter",
                "fae_miscreant",
                "fae_seer",
                "fae_strix",
                "fae_snap",
                "fae_cam",
                "fae_snuff",
                "fae_down",
                "fae_brain",
                "fae_mind",
                "burn_pitch_snack",
                "burn_pitch_temper",
                "burn_land",
                "burn_body",
                "burn_outlet",
                "burn_grab",
                "burn_temper",
                "burn_rob",
                "burn_bolt",
                "burn_snipe",
                "burn_dart",
                "burn_loot",
                "burn_kessig",
                "burn_epic",
                "burn_fire",
                "burn_scored",
                "burn_redirect",
                "burn_swap",
                "burn_snack_turn",
                "burn_ping_turn",
                "ruby_colors",
                "ruby_land",
                "ruby_discount",
                "ruby_filter",
                "ruby_boost",
                "ruby_dig",
                "ruby_haste",
                "ruby_payoff",
                "ruby_discard",
                "ruby_seize",
                "ruby_haste_pair",
                "ruby_song",
                "ruby_ritual",
                "ruby_class",
                "ruby_morph",
                "ruby_familiar",
                "ruby_goblin",
                "ruby_glimpse",
                "ruby_resolve",
                "ruby_impulse",
                "ruby_cross",
                "camp_life",
                "camp_recycle",
                "islandcycle",
                "aqueduct_return",
                "aqueduct_wait",
                "select_counter",
                "save_counter",
                "save_tax",
                "mana_hold",
                "end_draw",
                "island_pick",
                "missing_cast_history",
                "discard_setup",
                "return_target",
                "skip_splice",
                "blink_save",
                "blink_protect",
                "self_target",
                "mulligans",
                "save_solitude",
                "save_force",
                "solitude_exile",
                "solitude_decline",
                "scepter_loaded",
                "scepter_activate",
                "scepter_copy",
                "hand_chant",
                "chant_target",
                "chant_kick",
                "silenced_turns",
                "narset_cast",
                "narset_dig",
                "narset_pick",
                "undoing",
                "sanitarium",
                "hall_animate",
                "hall_combat",
                "teferi_cast",
                "teferi_bounce",
                "teferi_target",
                "teferi_decline",
                "flurry_land",
                "flurry_cutter",
                "flurry_haste",
                "flurry_setup",
                "flurry_second",
                "flurry_attach",
                "draw_sac_land",
                "draw_sac_well",
                "draw_sac_spare",
                "draw_sac_other",
                "wild_land",
                "wild_cast",
                "wild_search",
                "wild_bridge",
                "wild_enemy",
                "wild_own_other",
                "shaman_toxin",
                "shaman_touch",
                "shaman_sweep",
                "shaman_sacrifice",
                "shaman_well",
                "shaman_target",
            )
        },
    )


def audit(data, rows, first, rounds, hashes):
    expected = {seed: pair for pair, seed in schedule(data, first, rounds)}
    arm = [Counter(), Counter()]
    pilots = defaultdict(int)
    styles = defaultdict(Counter)
    pilot_styles = defaultdict(Counter)
    flips = {"gained": [], "lost": []}
    for row in rows:
        if row["meta"] != hashes or expected.pop(row["seed"], None) != row["pair"]:
            raise ValueError("unexpected trial, duplicate, or mismatched inputs")
        check(row)
        i, j = row["pair"]
        st = styles[data["decks"][j]["style"]]
        for p in [0, 1]:
            old, new = [outcome(g, p) for g in row["games"][2 * p : 2 * p + 2]]
            arm[0].update(old)
            arm[1].update(new)
            delta = new["wins"] - old["wins"]
            pilots[i] += delta
            for tally in [st, pilot_styles[data["decks"][i]["style"]]]:
                tally.update(games=1, base=old["wins"], candidate=new["wins"])
            if delta:
                flips["gained" if delta > 0 else "lost"].append(row["seed"] + p)
    if expected:
        raise ValueError("missing matches")
    better = sum(x > 0 for x in pilots.values())
    worse = sum(x < 0 for x in pilots.values())
    return dict(
        hashes=hashes,
        first=first,
        rounds=rounds,
        baseline=arm[0],
        candidate=arm[1],
        gained=sorted(flips["gained"]),
        lost=sorted(flips["lost"]),
        pilot_net_wins=dict(sorted(pilots.items())),
        opponents=dict(styles),
        pilot_styles=dict(pilot_styles),
        better_lists=better,
        worse_lists=worse,
        paired_win_p=sign_test(len(flips["gained"]), len(flips["lost"])),
        list_sign_p=sign_test(better, worse),
    )


def report(pool, base, new, log, first, rounds, binary_hash):
    hashes = dict(
        pool=digest(pool), base=digest(base), new=digest(new), binary=binary_hash
    )
    with log.open() as source:
        return audit(
            json.loads(pool.read_bytes()),
            map(json.loads, source),
            first,
            rounds,
            hashes,
        )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for name in ("binary", "pool", "base", "new", "log"):
        p.add_argument(name, type=Path)
    p.add_argument("--first", type=int, required=True)
    p.add_argument("--rounds", type=int, required=True)
    a = p.parse_args()
    print(
        json.dumps(
            report(a.pool, a.base, a.new, a.log, a.first, a.rounds, digest(a.binary)),
            indent=2,
            sort_keys=True,
        )
    )
