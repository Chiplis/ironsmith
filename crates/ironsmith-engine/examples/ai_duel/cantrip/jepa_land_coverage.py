"""Where does the recorded resources player already elect to pay for the land?"""

from pathlib import Path
from collections import Counter
import sys
from jepa_features import digest
from jepa_frontier import check, load
from jepa_land_payment import evaluate
from jepa_worlds import fingerprint, manifest


def overlap(record, index, obs, base):
    earlier = any(r["index"] < index for r in record["changes"])
    if earlier:
        return dict(status="different_prefix")
    probes = [p for p in record["probes"] if p["index"] == index]
    changed = [r for r in record["changes"] if r["index"] == index]
    check(
        len(probes) <= 1 and len(changed) <= 1 and (probes or not changed),
        "invalid comparison",
    )
    if not probes:
        return dict(status="kept_without_probe", choice=base)
    p = probes[0]
    check(
        p["ask"] == "May"
        and p["observation"] == obs
        and p["choices"] == [base, 1 - base]
        and p["chosen"] == (changed[0]["choice"] if changed else base),
        "misaligned decision",
    )
    return dict(
        status="changed" if changed else "kept_after_probe",
        choice=p["chosen"],
        samples=sum("values" in q for q in p["trials"]),
    )


def run(a):
    references = [
        "dev/settings.json",
        "resources-segments/settings.json",
        "resources-segments/audit.json",
        "land-payment/settings.json",
        "land-payment/votes/settings.json",
        "v125/jepa_land_payment.py",
    ]
    panel = load(a / references[0])
    check(
        panel["split"] == "development"
        and len(panel["games"]) == 48
        and load(a / references[2])["config"] == digest(a / references[1]),
        "wrong panel",
    )
    cfg = load(a / references[3])
    check(
        digest(a / references[5]) == cfg["code"]["jepa_land_payment.py"]
        and all(digest(k) == cfg["native"][k] for k in ("texts.json", "names.json")),
        "wrong model",
    )
    db = load(Path("texts.json"))
    texts = [""] + [db.get(name, "") for name in load(Path("names.json"))]
    out = []
    for i, g in enumerate(panel["games"]):
        f = f"dev/{i:03}.json.gz"
        references.append(f)
        data = load(a / f)
        check(
            g["file"] == "train.json"
            and g == data["game"]
            and g["seed"] == 140000000 + 101 * i,
            "wrong game",
        )
        for s in (0, 1):
            fn = f"resources-segments/{i:03}-{s}.json.gz"
            references.append(fn)
            control = load(a / fn)
            check(
                control["seed"] == g["seed"] and control["seat"] == s, "wrong control"
            )
            for j, r in enumerate(data["rows"]):
                if r["actor"] != s or r["ask"] != "May":
                    continue
                v = evaluate(bytes.fromhex(r["x"]), s, texts)
                if v:
                    obs = fingerprint(r)
                    out.append(
                        dict(
                            deal=i,
                            seat=s,
                            index=j,
                            observation=obs,
                            base=r["base"],
                            vote=v,
                            control=overlap(control, j, obs, r["base"]),
                        )
                    )

    def summary(rows):
        return dict(
            count=len(rows),
            seats=len({(r["deal"], r["seat"]) for r in rows}),
            shared=sum("choice" in r["control"] for r in rows),
            control_pay=sum(r["control"].get("choice") == 1 for r in rows),
            status=dict(Counter(r["control"]["status"] for r in rows)),
        )

    missed = [r for r in out if r["vote"]["choice"] and r["control"].get("choice") == 0]
    counts = dict(
        all=summary(out),
        would_pay=summary([r for r in out if r["vote"]["choice"]]),
        missed=summary(missed),
    )
    manifest(
        a / "land-payment/coverage",
        dict(
            code=digest(__file__),
            inputs={k: digest(a / k) for k in references},
            scope="Development coverage only. Use exact common prefixes. No attribution of wins. Different prefixes are not disagreements.",
            panel=out,
            summary=counts,
        ),
    )
    print(counts)


if __name__ == "__main__":
    run(Path(sys.argv[1]))
