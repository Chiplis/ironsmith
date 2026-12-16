"""Check independent forecast accounting against the archived native player on development deals."""

from pathlib import Path
import hashlib, json, sys, random
from jepa_worlds import Host, MODE, read, fingerprint, check_root
from jepa_match import Watch
from jepa_turn import tempo_options
from jepa_features import digest

DEALS = (46, 0)
LIMIT = 65536
ERROR = {"error": "mana forecast work limit"}


def encode(obj):
    return json.dumps(
        obj, sort_keys=True, allow_nan=False, separators=(",", ":")
    ).encode()


def identify(obj):
    return hashlib.sha256(encode(obj)).hexdigest()


def enforce(ok, *detail):
    if not ok:
        raise ValueError(detail)


def put(path, data):
    if path.exists():
        enforce(json.loads(path.read_text()) == data, "changed result", path)
    else:
        with path.open("x") as f:
            json.dump(data, f, sort_keys=True, indent=2)


def requests(ref):
    cases = []
    for i, row in enumerate(ref["rows"]):
        if row["ask"] != "Priority":
            continue
        opts = tempo_options(row, True)
        if not opts:
            continue
        choices = [row["base"], int(opts[0])]
        enforce(len(set(choices)) == 2, choices)
        salt = random.Random("meter96:" + fingerprint(row)).getrandbits(56)
        cases.append(dict(prompt=i, request=["conditioned", salt, choices, 0, {}]))
        cases.append(dict(prompt=i, request=["lines", salt, choices, 0, {}, 3, True]))
        if len(cases) == 6:
            break
    enforce(len(cases) >= 2, "no samples")
    return cases


def test_case(h, request, expected):
    def measure(n):
        r = h.ask("measure", n, request)
        enforce(set(r) == {"reply", "exhausted", "activations"}, r.keys())
        enforce(
            type(r["exhausted"]) is bool
            and type(r["activations"]) is int
            and 0 <= r["activations"] <= n,
            "bad counter",
        )
        if r["exhausted"]:
            enforce(
                r["reply"] == ERROR and r["activations"] == n,
                "partial forecast escaped",
            )
        return r

    enforce(identify(h.ask(*request)) == expected, "plain request mismatch")
    result = measure(LIMIT)
    enforce(
        not result["exhausted"] and identify(result["reply"]) == expected,
        "measured request mismatch",
    )
    cost = result["activations"]
    if cost:
        for n in sorted({0, cost - 1}):
            enforce(measure(n)["exhausted"], "accepted insufficient work", cost, n)
    enforce(measure(cost) == result, "wrong exact boundary", cost)
    enforce(identify(h.ask(*request)) == expected, "meter leaked")
    return cost


def run(a, stage):
    out = a / "work-check-96"
    out.mkdir(exist_ok=True)
    original = a / "actor-extend"
    binary = original if stage == "reference" else a / "actor-work"
    ref_paths = [a / "dev" / f"{i:03}.json.gz" for i in DEALS]
    plan = {
        "deals": list(DEALS),
        "cap": LIMIT,
        "dev": [digest(p) for p in ref_paths],
        "code": digest(Path(__file__)),
        "original": digest(original),
        "v115": digest(Path("v115.json")),
        "decks": digest(Path("train.json")),
        "cases": [requests(read(p)) for p in ref_paths],
    }
    put(out / "settings.json", plan)
    prior = (
        []
        if stage == "reference"
        else json.loads((out / "reference.json").read_text())["games"]
    )
    games = []
    for j, p in enumerate(ref_paths):
        ref = read(p)
        g = ref["game"]
        enforce(g["file"] == "train.json", "not a development list")
        native = Host(g["file"], g["pair"], "115", MODE, actor=binary)
        h = Watch(native, segments=True)
        tests = []
        try:
            row = h.ask("start", g["seed"], 2)
            for i, root in enumerate(ref["rows"]):
                check_root(root, row)
                if stage == "pilot" and i == 0:
                    for invalid in (
                        ["start", 11, 2],
                        ["play", root["base"]],
                        ["checkpoint"],
                        ["world", 1, {}],
                        ["path_begin"],
                    ):
                        enforce(
                            h.ask("measure", 0, invalid)
                            == {"error": "independent simulation required"},
                            "accepted state change",
                        )
                for k, case in enumerate(plan["cases"][j]):
                    if case["prompt"] != i:
                        continue
                    req = case["request"]
                    info = {"prompt": i, "cmd": req[0]}
                    if stage == "reference":
                        reply = h.ask(*req)
                        info.update(
                            sha=identify(reply),
                            error=(
                                reply.get("error") if isinstance(reply, dict) else None
                            ),
                        )
                    else:
                        prev = prior[j]["tests"][k]
                        cost = test_case(h, req, prev["sha"])
                        info.update(
                            sha=prev["sha"], error=prev["error"], activations=cost
                        )
                    print(
                        stage,
                        DEALS[j],
                        i,
                        req[0],
                        info.get("activations"),
                        info["error"],
                        flush=True,
                    )
                    tests.append(info)
                row = h.ask("play", root["base"])
            end = {k: row.get(k) for k in ("life", "winner", "turn")}
            enforce(
                "error" not in row and end == {k: ref["end"][k] for k in end},
                "end mismatch",
                end,
            )
            enforce(len(tests) == len(plan["cases"][j]), "missing forecast")
            games.append(
                dict(deal=DEALS[j], prompts=len(ref["rows"]), end=end, tests=tests)
            )
            print("verified", DEALS[j], len(ref["rows"]), end, flush=True)
        finally:
            native.close()
    if stage == "pilot":
        for cmd in ("lines", "conditioned"):
            enforce(
                any(
                    test["cmd"] == cmd and test["activations"] > 0 and not test["error"]
                    for game in games
                    for test in game["tests"]
                ),
                "no positive boundary tested",
                cmd,
            )
    put(
        out / (stage + ".json"),
        dict(actor=digest(binary), settings=digest(out / "settings.json"), games=games),
    )


if __name__ == "__main__":
    enforce(sys.argv[2] in ("reference", "pilot"))
    run(Path(sys.argv[1]), sys.argv[2])
