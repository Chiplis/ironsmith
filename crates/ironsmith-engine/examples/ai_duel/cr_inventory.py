"""Index Wizards' plain text Comprehensive Rules, without redistributing rules text."""
import argparse
from collections import Counter
import csv
import hashlib
import json
from pathlib import Path
import re

# Only claim a scenario link on the revision reviewed. An updated CR can
# renumber or change the meaning of a rule while retaining the same number.
REVIEWED = "524f5195a1e5f54bb13c735edf399ac717a4458e2713f398d1a3e6877186b829"
COMBAT = "multiple deathtouch trample combined"
LINKS = {
    "117.7": ("", "pump_responds_to_lethal_damage"),
    "304.1": ("", "pump_after_blocks_wins_trade_then_expires"),
    "509.2": ("", "pump_after_blocks_wins_trade_then_expires"),
    "608.2b": ("", "removal_in_response_denies_pump"),
    "611.2a": ("", "pump_after_blocks_wins_trade_then_expires"),
    "704.5g": ("", "pump_responds_to_lethal_damage"),
    "509.1a": (COMBAT, "paired_keyword_controls"),
    "510.1c": (COMBAT, "paired_keyword_controls"),
    "510.1d": (COMBAT, "paired_keyword_controls"),
    "702.2b": ("deathtouch combined", "paired_keyword_controls"),
    "702.2c": ("combined", "paired_keyword_controls"),
    "702.3b": ("", "defender_stays_home"),
    "702.28b": ("", "shadow_blocks_both_directions"),
    "702.31b": ("", "horsemanship_blocks_one_direction"),
    "702.4b": ("double_strike", "double_strike_respects_blocked_status"),
    "702.7b": ("first_strike", "first_strike_prevents_retaliation"),
    "702.12b": ("indestructible", "indestructible_survives_lethal_and_deathtouch"),
    "702.111b": ("menace", "menace_needs_a_pair"),
    "702.9b": ("flying_reach", "airborne_blockers"),
    "702.10b": ("", "haste_vigilance_lifelink"),
    "702.15b": ("", "haste_vigilance_lifelink"),
    "702.17b": ("flying_reach", "airborne_blockers"),
    "702.20b": ("", "haste_vigilance_lifelink"),
    "702.19b": ("trample combined", "paired_keyword_controls"),
    "118.9": ("alternative warp beam", "alternate_price"),
    "118.9b": ("alternative warp", "alternate_price"),
    "702.185a": ("warp recast", "warp_exile_then_cast_normally"),
    "702.196a": ("beam", "beam_pays_with_selected_creature"),
    "702.196b": ("", "beam_requires_an_eligible_creature_and_mana"),
}
# A public occurrence in an actual game is weaker evidence than an
# assertion about the rule. For example a hasty creature may attack later.
EVENTS = {
    "117.7": "save_response removal_response",
    "304.1": "surge_casts flare_casts",
    "509.2": "combat_removal combat_trick pump_lethal_attempt",
    "608.2b": "removal_response",
    "702.3b": "defender_blocks",
    "702.28b": "shadow_attacks shadow_blocks",
    "702.31b": "horsemanship_attacks horsemanship_blocks",
    "702.4b": "double_strike_attacks", "702.7b": "first_strike_attacks",
    "702.12b": "indestructible_attacks", "702.111b": "menace_attacks menace_pairs",
    "509.1a": "double_blocks", "702.2b": "deathtouch_attacks",
    "702.9b": "flying_attacks", "702.10b": "haste_attacks",
    "702.15b": "lifelink_attacks", "702.17b": "reach_vs_flying",
    "702.19b": "trample_attacks", "702.20b": "vigilance_attacks",
    "118.9": "life", "702.185a": "warp recast", "702.196a": "beam",
}
ENTRY = re.compile(r"^(\d{3}\.\d*[a-z]*)\.?[ \t]+(.+)$", re.M)


def parse(text):
    effective = re.search(r"^These rules are effective as of (.+)\.$", text, re.M)
    starts = list(re.finditer(r"^100\. General$", text, re.M))
    if not effective or len(starts) != 2:
        raise ValueError("unrecognized CR revision or table of contents")
    body, end, _ = text[starts[-1].start():].partition("\nGlossary\n")
    if not end or any(re.match(r"^\d{3}\b", line) and not ENTRY.match(line)
                      for line in body.splitlines()):
        raise ValueError("missing glossary or unparsed rule number")
    headings = re.compile(r"^\d{3}\. .+$", re.M)
    if headings.findall(text[:starts[-1].start()]) != headings.findall(body):
        raise ValueError("section list differs from the table of contents")
    matches = list(ENTRY.finditer(body))
    entries = {}
    for i, m in enumerate(matches):
        key = m[1].rstrip(".")
        if key in entries:
            raise ValueError(f"duplicate rule {key}")
        boundary = matches[i + 1].start() if i + 1 < len(matches) else len(body)
        block = body[m.start():boundary].split("\n\n", 1)[0].strip()
        entries[key] = (m[2], hashlib.sha256(block.encode()).hexdigest())
    for key in entries:
        parent = re.sub("[a-z]+$", "", key)
        if parent not in entries or key.split(".")[0] not in entries:
            raise ValueError(f"missing parent for {key}")
    for section in ("701", "702"):
        numbers = [int(k[4:]) for k in entries if k.startswith(section + ".") and k[-1].isdigit()]
        if not numbers or numbers != list(range(1, len(numbers) + 1)):
            raise ValueError(f"incomplete keyword list in {section}")
    words = re.search(r"The ability words are (.+)\.$", entries["207.2c"][0])
    if not words:
        raise ValueError("ability word list changed")
    return effective[1], entries, words[1].replace(", and ", ", ").split(", ")


def inventory(raw, weights=None, arena=None, flight=None):
    sha = hashlib.sha256(raw).hexdigest()
    date, entries, words = parse(raw.decode("utf-8-sig").replace("\r\n", "\n"))
    reviewed = sha == REVIEWED
    # Attack-head agreement is measured against a fitted evaluator.
    # Keep it separate from the small tactical lessons' one-turn rewards.
    attack = {}
    if weights and "combat" in weights:
        planner = weights["combat"]["planner"]
        if planner["schema"] != "ironsmith-keyword-attack-v1":
            raise ValueError("incompatible attack planner")
        attack = planner["training"]["by_keyword"]
    if weights and "mechanics" in weights:
        weights = weights["mechanics"]
    if weights and weights["schema"] != "ironsmith-mechanics-v1":
        raise ValueError("incompatible model")
    metrics = dict(weights["training"]["held_out"]) if weights else {}
    if flight:
        metrics["flying_reach"] = flight["flying_reach"]
    if arena and not arena["mixed_decks"]:
        raise ValueError("supply results from the mixed deck arena")
    rows = []
    for key, (_, digest) in entries.items():
        section = key.split(".")[0]
        parent = re.sub("[a-z]+$", "", key)
        keyword = section in ("701", "702") and "." in key and parent != section + ".1"
        name = entries[parent if keyword else section][0]
        kind = "section" if "." not in key else "subrule" if key[-1].isalpha() else "rule"
        if keyword and parent == key:
            kind = "keyword action" if section == "701" else "keyword ability"
        lessons, test = LINKS.get(key, ("", "")) if reviewed else ("", "")
        results = {l: [metrics[l]["n"], metrics[l]["optimal"]] for l in lessons.split()
                   if l in metrics and metrics[l].get("n")}
        agreement = {name: [attack[name]["final"]["menus"], attack[name]["previous"]["agreement"],
                            attack[name]["final"]["agreement"]]
                     for name in lessons.split() if name in attack}
        observed = {}
        if arena and reviewed:
            for event in EVENTS.get(key, "").split():
                observed[event] = arena["events"]["candidate"].get(event, 0)
        rows.append(dict(rule=key, kind=kind, topic=name, sha256=digest,
                         status="scenario" if lessons else "regression" if test else "indexed", lessons=lessons,
                         regression=test, lesson_n_and_accuracy=json.dumps(results) if results else "",
                         attack_n_v7_v8_agreement=json.dumps(agreement) if agreement else "",
                         candidate_events=json.dumps(observed) if observed else ""))
    for word in words:
        rows.append(dict(rule="207.2c", kind="ability word", topic=word, status="needs card text"))
    return dict(effective=date, sha256=sha, reviewed=reviewed, numbered=len(entries),
                kinds=dict(Counter(r["kind"] for r in rows)),
                status=dict(Counter(r["status"] for r in rows))), rows


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("rules", type=Path)
    ap.add_argument("csv", type=Path)
    ap.add_argument("--model", type=Path)
    ap.add_argument("--arena", type=Path, help="mixed duel_mechanics.py report")
    ap.add_argument("--flight", type=Path, help="flying/reach challenge results")
    ap.add_argument("--previous", type=Path, help="compare with a previous CSV")
    args = ap.parse_args()
    weights = json.loads(args.model.read_text()) if args.model else None
    arena = json.loads(args.arena.read_text()) if args.arena else None
    flight = json.loads(args.flight.read_text()) if args.flight else None
    report, rows = inventory(args.rules.read_bytes(), weights, arena, flight)
    if args.previous:
        def ids(data):
            return {r["rule"]: r["sha256"] for r in data if r["kind"] != "ability word"}
        with args.previous.open(encoding="utf-8-sig") as f:
            prev = ids(csv.DictReader(f))
        now = ids(rows)
        report.update(added=sorted(now.keys() - prev.keys()), removed=sorted(prev.keys() - now.keys()),
                      changed=[k for k in now if k in prev and now[k] != prev[k]])
    with args.csv.open("w", newline="", encoding="utf-8") as f:
        writer = csv.DictWriter(f, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
