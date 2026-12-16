"""Freeze the two-prior five-turn policy before comparing its decisions."""

from pathlib import Path
import sys
from jepa_features import digest
from jepa_frontier import load, check
from jepa_worlds import manifest
from jepa_path_player import MARGIN, FLOOR

HERE = Path(__file__).resolve().parent


def register(a):
    path = a / "pool"
    out = path / "settings.json"
    check(
        out.is_file() or not (a / "hand-panel/result.json").exists(),
        "register before hand results",
    )
    check((MARGIN, FLOOR) == (0.032, -0.01), "changed baseline")
    settings = [
        "resample-panel/deals/settings.json",
        "resample/settings.json",
        "resample/result.json",
        "resample-report/result.json",
        "hand-panel/settings.json",
        "hand-refit/result.json",
        "triage/predictions.npz",
        "path-fit-38/weights/settings.json",
        "actor-extend",
    ]
    cases = load(a / settings[0])["cases"]
    check(
        len(cases) == 123 and sum(len(c["queries"]) for c in cases) == 201,
        "wrong cases",
    )
    source = {
        f.name: digest(f)
        for f in sorted(HERE.glob("jepa_*.py"))
        if f.name
        not in ("jepa_pool_audit.py", "jepa_pool_report.py", "jepa_pool_replay.py")
    }
    manifest(
        path,
        dict(
            source=source,
            inputs={p: digest(a / p) for p in settings},
            limit=5,
            margin=MARGIN,
            floor=FLOOR,
            primary="Pooled minus uniform fixed-all net rescues with paired 95% interval over all 110 training matchup groups, 5000 bootstrap draws, seed 9221. Same breadth, same competing moves and 201 outcome changes. All 2187 ties count zero.",
            rule="Use v115 unless at least one fixed five-turn search approves the move over two samples. Within each shared salt average its available advantages. Include all successes through each search's own stopping time. Require at least two unique salts, every salt at least -0.01 and mean at least 0.032. No invented second draw. Reuse the uniform path on fallback.",
            secondary="History only, either, both and history contrast. Count rescued and lost deals, missing samples, disagreements and work over scored draws. The pooled player's second search costs extra. No estimates of average game cost or playing strength from this selected sample.",
            replay="Native five-turn policy on the first broad decision in each of the first three eligible cases, in the frozen input order. Check both priors, prefix, traces and pooled votes before joining labels.",
        ),
    )
    return cases


if __name__ == "__main__":
    a = Path(sys.argv[1])
    print(len(register(a)), digest(a / "pool/settings.json"))
