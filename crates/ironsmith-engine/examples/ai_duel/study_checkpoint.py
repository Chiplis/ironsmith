"""Validate a full human-study checkpoint against the compact Lobby parameters.

The manifest and checkpoint bytes are frozen at assignment time. A real game
record and a human observer are still required. This tool cannot identify the
person playing a deck or establish their experience.
"""

import argparse
import csv
import json
from pathlib import Path
from human_panel import assignments, audit, make
from outcome_games import digest
from strategy_pool import identity

FIELDS = {
    27: {"opening", "impact", "sequences", "outcome_version"},
    73: {
        "grave_plan",
        "outcome_version",
        "ramp",
        "pitch",
        "prison",
        "wildfire",
        "control",
        "storm",
        "burn",
        "faeries",
    },
    74: {"human_opening", "outcome_version"},
    84: {"combo", "opening", "outcome_version", "redraw_value", "venture"},
}


def read(path):
    return json.loads(path.read_bytes())


def reconstruct(assets, version):
    if version == 115:
        data = reconstruct(assets, 84)
        patch = read(assets / "duel-v115-direct.json")
        planner = patch.get("planner", {})
        if (
            set(patch) != {"removal", "planner"}
            or patch["removal"] != "roles-v2"
            or set(planner) != {
                "schema", "direct", "allocation", "blend", "checks", "value", "joint", "joint_checks"
            }
            or planner["schema"] != "ironsmith-planner-v3"
            or planner["direct"] != "agreement-v1"
            or planner["allocation"] != "variable-v2"
        ):
            raise ValueError("unexpected v115 direct patch")
        data["planner"].update(planner)
        data["removal"] = patch["removal"]
        return data
    if version == 95:
        data = reconstruct(assets, 84)
        patch = read(assets / "duel-v95-search.json")
        if (
            set(patch) != {"schema", "value", "checks", "simulations"}
            or patch["schema"] != "ironsmith-planner-v2"
            or patch["simulations"] != 4
        ):
            raise ValueError("unexpected v95 search patch")
        data["planner"].update(patch)
        return data
    if version not in (73, 74, 84):
        raise ValueError("unsupported study version")
    data = read(assets / "duel-v18.json")
    data["planner"] = read(assets / "duel-v24-planner.json")
    if data["planner"]["simulations"] != 0:
        raise ValueError("expected the distilled planner")
    for v in (27, 73, version):
        suffix = "pilot" if v == 27 else "study"
        patch = read(assets / f"duel-v{v}-{suffix}.json")
        if patch.get("outcome_version") != v or set(patch) != FIELDS[v]:
            raise ValueError(f"unexpected v{v} patch")
        data.update(patch)
        if v == version:
            return data


def verify(assets, checkpoint, manifest, excluded):
    saved = read(checkpoint)
    v = saved["outcome_version"]
    if v == 84:
        schema = saved.get("planner", {}).get("schema")
        v = {"ironsmith-planner-v2": 95, "ironsmith-planner-v3": 115}.get(schema, v)
    rebuilt = reconstruct(assets, v)
    if json.dumps(saved, sort_keys=True) != json.dumps(rebuilt, sort_keys=True):
        raise ValueError("Lobby checkpoint differs from the specified model")
    decks = read(manifest)["decks"]
    if len(set(d["id"] for d in decks)) != len(decks) or any(
        sum(d["main"].values()) != 60 or min(d["main"].values()) <= 0 for d in decks
    ):
        raise ValueError("invalid or duplicated study decks")
    if set(map(identity, decks)) & set(map(identity, read(excluded)["decks"])):
        raise ValueError("study overlaps the comparison pool")
    return dict(
        level={95: "search95", 115: "v115"}.get(v, f"study{v}"),
        checkpoint=digest(checkpoint),
        pool=digest(manifest),
        excluded=digest(excluded),
    )


def score(args):
    bundle = verify(args.assets, args.checkpoint, args.manifest, args.excluded)
    if read(args.folder / "lobby.json") != bundle:
        raise ValueError("changed study identity")
    plan = read(args.folder / "plan.json")
    if not plan.get("paired") or any(
        plan[k] != bundle[k] for k in ("checkpoint", "pool")
    ):
        raise ValueError("incompatible panel plan")
    data = read(args.manifest)
    schedule = assignments(
        data, plan["checkpoint"], plan["pool"], plan["players"], plan["seed"], True
    )
    indices = {d["id"]: d for d in data["decks"]}
    # Verify the actual files pasted into each deck slot, including quantities.
    for key in {r[s] for r in schedule for s in ("ai_deck", "human_deck")}:
        if Path(key).name != key:
            raise ValueError("invalid deck identifier")
        expected = "".join(
            f"{quantity} {n}\n" for n, quantity in sorted(indices[key]["main"].items())
        )
        if (args.folder / "lists" / (key + ".txt")).read_text() != expected:
            raise ValueError("changed list")
    with (args.folder / "matches.csv").open() as f:
        results = audit(csv.DictReader(f), schedule, args.folder)
    return dict(plan=plan, bundle=bundle, results=results)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("mode", choices=["prepare", "report"])
    for k in ["assets", "manifest", "excluded", "checkpoint", "folder"]:
        p.add_argument(k, type=Path)
    p.add_argument("--seed", type=int, default=76013)
    p.add_argument("--players", type=int, default=24)
    p.add_argument("--cohort", default="regular local tournament players")
    p.set_defaults(paired=True)
    args = p.parse_args()
    if args.mode == "prepare":
        certificate = verify(args.assets, args.checkpoint, args.manifest, args.excluded)
        make(args)
        (args.folder / "lobby.json").write_text(json.dumps(certificate, indent=2))
    print(json.dumps(score(args), indent=2))


if __name__ == "__main__":
    main()
