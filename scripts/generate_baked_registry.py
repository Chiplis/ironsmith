#!/usr/bin/env python3
"""Generate Rust source with parser-backed card registry entries from SQLite."""

from __future__ import annotations

import argparse
import json
import os
import re
import sqlite3
import struct
import unicodedata
from pathlib import Path
from typing import Dict, Iterable, List, Tuple

from stream_scryfall_blocks import (
    build_block,
    format_color_indicator_line,
    has_digital_only_oracle_marker,
    is_non_paper_print,
    is_non_playable,
    iter_cards,
)


ROOT = Path(__file__).resolve().parents[1]
DEFAULT_DB_PATH = ROOT / "reports" / "engine-status.sqlite3"
OUT_FILE = ROOT / "src" / "cards" / "generated_registry.rs"
PAYLOAD_FILE_NAME = "generated_registry_payload.bin"
REGISTRY_DB_PATH_ENV = "IRONSMITH_REGISTRY_DB_PATH"
# Dungeon cards (CR 309) are filtered out of cards.json as nontraditional
# cards; their printed text is kept in this data file instead.
DUNGEON_SOURCE_PATH = ROOT / "crates" / "ironsmith-card-source" / "data" / "dungeons.json"
FRONTEND_CARD_ASSET_VERSION = 1


def current_print_names(cards_file: Path) -> dict[str, set[str]]:
    names: dict[str, set[str]] = {}
    for card in iter_cards(cards_file):
        if card.get("id") and card.get("name"):
            names.setdefault(card["id"], set()).add(card["name"])
    return names


def iter_registry_cards(db_path: Path, print_names: dict[str, set[str]] | None = None):
    conn = sqlite3.connect(db_path)
    try:
        seen_any = False
        for (raw_card_json,) in conn.execute(
            "SELECT raw_card_json FROM registry_card ORDER BY card_name COLLATE NOCASE ASC"
        ):
            seen_any = True
            card = json.loads(raw_card_json)
            # The history database keeps provisional names after a printing
            # receives its Oracle name. Only its current name is a card choice.
            current_names = (print_names or {}).get(card.get("id"))
            if current_names is None or card.get("name") in current_names:
                yield card
        if not seen_any:
            raise RuntimeError(
                f"[generate_baked_registry] no registry_card rows found in {db_path}; run sync_registry_db first"
            )
    finally:
        conn.close()

def card_oracle_text(card: dict) -> str | None:
    oracle_text = card.get("oracle_text")
    if isinstance(oracle_text, str):
        return oracle_text
    faces = card.get("card_faces")
    if isinstance(faces, list) and faces:
        first = faces[0]
        if isinstance(first, dict):
            face_oracle = first.get("oracle_text")
            if isinstance(face_oracle, str):
                return face_oracle
    return None


def rust_raw_literal(value: str) -> str:
    """Return a Rust string literal (raw when possible)."""
    for hashes in range(0, 12):
        marks = "#" * hashes
        end = f'"{marks}'
        if end not in value:
            return f'r{marks}"{value}"{marks}'
    return json.dumps(value)


def load_latest_semantic_scores(db_path: Path) -> Dict[str, float]:
    """Load independently validated face scores (never infer a back-face score)."""
    conn = sqlite3.connect(db_path)
    score_map: Dict[str, float] = {}

    def coerce_score(raw: object) -> float | None:
        try:
            score = float(raw)  # type: ignore[arg-type]
        except (TypeError, ValueError):
            return None
        return max(0.0, min(1.0, score))

    def maybe_insert(name_raw: object, score_raw: object) -> None:
        if not isinstance(name_raw, str):
            return
        name = name_raw.strip()
        score = coerce_score(score_raw)
        if not name or score is None:
            return
        key = name.casefold()
        prev = score_map.get(key)
        if prev is None or score < prev:
            score_map[key] = score

    try:
        for name, score in conn.execute(
            """
            SELECT face_name, similarity_score
            FROM latest_card_face_compilation
            WHERE parse_status = 'strict_compiled'
              AND parse_error IS NULL
              AND has_unimplemented = 0
              AND normalized_oracle_text IS NOT NULL
              AND compiled_text IS NOT NULL
            """
        ):
            maybe_insert(name, score)
    except sqlite3.OperationalError as error:
        raise RuntimeError(
            f"[generate_baked_registry] latest compiled scores are unavailable in {db_path}; "
            "run sync_card_status_db first"
        ) from error
    finally:
        conn.close()

    return score_map


UNSCORED_SENTINEL = -1.0

SingleEntry = Tuple[str, str, float, dict]
FlipPair = Tuple[str, str, float, str, str, float, str, dict]
SplitPair = Tuple[str, str, float, str, str, float, str, bool, dict]
AliasEntry = Tuple[str, str]


def frontend_card_route_key(name: str) -> str:
    normalized = unicodedata.normalize("NFKD", name.strip().casefold())
    without_marks = "".join(
        char for char in normalized if not unicodedata.combining(char)
    )
    slug = re.sub(r"[^a-z0-9_]+", "-", without_marks).strip("-")
    # A doubled hyphen cannot occur in a normalized name. Reserve index.json for the manifest.
    return "index--card" if slug == "index" else slug or "card"


def collect_unique_blocks(
    db_path: Path,
    semantic_scores: Dict[str, float],
    print_names: dict[str, set[str]] | None = None,
) -> Tuple[
    Dict[str, SingleEntry], List[FlipPair], List[FlipPair], List[SplitPair], List[AliasEntry]
]:
    unique: Dict[str, SingleEntry] = {}
    flips: List[FlipPair] = []
    prepares: List[FlipPair] = []
    splits: List[SplitPair] = []
    missing_scores: List[str] = []
    aliases_by_key: Dict[str, AliasEntry] = {}
    ambiguous_aliases: set[str] = set()

    def resolve_score(*candidates: str) -> float | None:
        for name in candidates:
            key = (name or "").strip().casefold()
            if not key:
                continue
            score = semantic_scores.get(key)
            if score is not None:
                return score
        return None

    def require_score(display_name: str, *candidates: str) -> float:
        score = resolve_score(*candidates)
        if score is None:
            missing_scores.append(display_name)
            return UNSCORED_SENTINEL
        return score

    def parse_block_for_face(card: dict, face: dict, *, strip_fuse: bool) -> Tuple[str, str] | None:
        name = (face.get("name") or "").strip()
        mana_cost = face.get("mana_cost")
        type_line = face.get("type_line")
        oracle_text = face.get("oracle_text")
        power = face.get("power")
        toughness = face.get("toughness")
        loyalty = face.get("loyalty")
        defense = face.get("defense")
        attraction_lights = face.get("attraction_lights") or card.get(
            "attraction_lights"
        )
        # A face's color indicator (CR 204) sets its color; back faces of
        # double-faced cards usually have no mana cost, so this is their only
        # source of color (CR 712.8e).
        color_indicator = face.get("color_indicator")

        if not name or not type_line:
            return None

        if strip_fuse:
            oracle_lines = [
                line
                for line in oracle_text.splitlines()
                if not line.strip().startswith("Fuse ")
            ]
            oracle_text = "\n".join(oracle_lines).strip()
            if not oracle_text:
                return None

        if is_non_playable(card, type_line, oracle_text):
            return None

        lines = []
        if mana_cost:
            lines.append(f"Mana cost: {mana_cost}")
        lines.append(f"Type: {type_line}")
        color_indicator_line = format_color_indicator_line(color_indicator)
        if color_indicator_line:
            lines.append(color_indicator_line)
        if isinstance(attraction_lights, list) and attraction_lights:
            lines.append(
                "Attraction lights: "
                + ", ".join(str(light) for light in attraction_lights)
            )
        if power is not None and toughness is not None:
            lines.append(f"Power/Toughness: {power}/{toughness}")
        if loyalty is not None:
            lines.append(f"Loyalty: {loyalty}")
        if defense is not None:
            lines.append(f"Defense: {defense}")
        if oracle_text:
            lines.append(oracle_text)
        return (name, "\n".join(lines).strip())

    def maybe_register_alias(alias: object, canonical: str) -> None:
        if not isinstance(alias, str):
            return
        alias = alias.strip()
        canonical = canonical.strip()
        if not alias or not canonical or alias.casefold() == canonical.casefold():
            return

        alias_key = alias.casefold()
        if alias_key in ambiguous_aliases:
            return

        existing = aliases_by_key.get(alias_key)
        if existing is None:
            aliases_by_key[alias_key] = (alias, canonical)
            return

        _, existing_canonical = existing
        if existing_canonical.casefold() == canonical.casefold():
            return

        ambiguous_aliases.add(alias_key)
        del aliases_by_key[alias_key]

    def register_root_print_aliases(card: dict, canonical: str) -> None:
        lang = (card.get("lang") or "").strip().lower()
        if lang not in {"", "en"}:
            return

        maybe_register_alias(card.get("flavor_name"), canonical)
        maybe_register_alias(card.get("printed_name"), canonical)

    def register_face_print_aliases(card: dict, faces: list[dict]) -> None:
        lang = (card.get("lang") or "").strip().lower()
        if lang not in {"", "en"}:
            return

        for face in faces:
            if not isinstance(face, dict):
                continue
            canonical = (face.get("name") or "").strip()
            if not canonical:
                continue
            maybe_register_alias(face.get("printed_name"), canonical)

    for card in iter_registry_cards(db_path, print_names):
        oracle_text = card_oracle_text(card)
        if (
            oracle_text
            and has_digital_only_oracle_marker(oracle_text)
            and is_non_paper_print(card)
        ):
            continue

        layout = (card.get("layout") or "").strip().lower()
        faces = card.get("card_faces") or []

        if layout == "split" and isinstance(faces, list) and len(faces) >= 2:
            front = faces[0]
            back = faces[1]
            combined_name = (card.get("name") or "").strip()
            if not isinstance(front, dict) or not isinstance(back, dict) or not combined_name:
                continue
            has_fuse = any(
                "Fuse" in (face.get("oracle_text") or "") for face in (front, back)
            )

            front_pair = parse_block_for_face(card, front, strip_fuse=has_fuse)
            back_pair = parse_block_for_face(card, back, strip_fuse=has_fuse)
            if not front_pair or not back_pair:
                continue

            front_name, front_parse_block = front_pair
            back_name, back_parse_block = back_pair

            front_score = require_score(front_name, front_name)
            back_score = require_score(back_name, back_name)

            splits.append(
                (
                    front_name,
                    front_parse_block,
                    front_score,
                    back_name,
                    back_parse_block,
                    back_score,
                    combined_name,
                    has_fuse,
                    compact_linked_scryfall_metadata(card, front, back),
                )
            )
            register_root_print_aliases(card, front_name)
            register_face_print_aliases(card, [front, back])
            continue

        # Multi-face layouts need both faces available at runtime. We treat
        # transform/adventure-style cards the same as flip cards in the baked
        # payload so front-face lookups still resolve even when the root card
        # has no strict parser block of its own. Prepare cards share the
        # shape but are kept apart: their spell face copies an existing card,
        # so it must never claim a name or route of its own.
        if layout in {
            "flip",
            "transform",
            "modal_dfc",
            "adventure",
            "prepare",
        } and isinstance(faces, list) and len(faces) >= 2:
            front = faces[0]
            back = faces[1]
            combined_name = (card.get("name") or "").strip()
            if not isinstance(front, dict) or not isinstance(back, dict) or not combined_name:
                continue

            front_pair = parse_block_for_face(card, front, strip_fuse=False)
            back_pair = parse_block_for_face(card, back, strip_fuse=False)
            if not front_pair or not back_pair:
                continue

            front_name, front_parse_block = front_pair
            back_name, back_parse_block = back_pair

            front_score = require_score(front_name, front_name)
            back_score = require_score(back_name, back_name)

            (prepares if layout == "prepare" else flips).append(
                (
                    front_name,
                    front_parse_block,
                    front_score,
                    back_name,
                    back_parse_block,
                    back_score,
                    combined_name,
                    compact_linked_scryfall_metadata(card, front, back),
                )
            )
            register_root_print_aliases(card, front_name)
            register_face_print_aliases(card, [front, back])
            continue

        block = build_block(card)
        if not block:
            continue
        lines = block.splitlines()
        first_line = lines[0] if lines else ""
        if not first_line.startswith("Name: "):
            continue
        name = first_line.removeprefix("Name: ").strip()
        if not name:
            continue
        # Keep metadata + oracle text only. Name is provided by the Rust builder.
        # Leaving "Name:" inside the parse input causes strict parser failures.
        parse_block = "\n".join(lines[1:]).strip()
        key = name.casefold()
        score = require_score(name, name)
        metadata = compact_scryfall_metadata(card)
        existing = unique.get(key)
        if existing is None or (
            existing[3].get("full_art") is True
            and metadata.get("full_art") is not True
        ):
            unique[key] = (name, parse_block, score, metadata)
        register_root_print_aliases(card, name)

    if missing_scores:
        unique_missing = sorted(set(missing_scores))
        preview = ", ".join(unique_missing[:12])
        suffix = "" if len(unique_missing) <= 12 else f", ... (+{len(unique_missing) - 12} more)"
        print(
            f"[generate_baked_registry] included {len(unique_missing)} card(s) without semantic scores: "
            f"{preview}{suffix}"
        )

    aliases = sorted(aliases_by_key.values(), key=lambda pair: pair[0].casefold())
    return unique, flips, prepares, splits, aliases


def write_generated_source(
    cards: Dict[str, SingleEntry],
    flips: List[FlipPair],
    splits: List[SplitPair],
    aliases: List[AliasEntry],
    output_path: Path,
) -> None:
    ordered = sorted(cards.values(), key=lambda pair: pair[0].casefold())
    flips_ordered = sorted(flips, key=lambda pair: pair[0].casefold())
    splits_ordered = sorted(splits, key=lambda pair: pair[0].casefold())
    aliases_ordered = sorted(aliases, key=lambda pair: pair[0].casefold())
    payload_path = output_path.parent / PAYLOAD_FILE_NAME
    write_generated_payload(
        ordered, flips_ordered, splits_ordered, aliases_ordered, payload_path
    )

    lines = []
    lines.append("// @generated by scripts/generate_baked_registry.py")
    lines.append("// Do not edit manually.")
    lines.append("")
    lines.append("use super::{CardDefinition, CardDefinitionBuilder, CardRegistry};")
    lines.append("use crate::ids::CardId;")
    lines.append("use std::collections::HashMap;")
    lines.append("use std::sync::{Mutex, OnceLock};")
    lines.append("")
    lines.append(
        f"pub const GENERATED_PARSER_CARD_SOURCE_COUNT: usize = {len(ordered) + 2 * len(flips_ordered) + 2 * len(splits_ordered)};"
    )
    lines.append("")
    lines.append(
        f'const GENERATED_REGISTRY_PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/{PAYLOAD_FILE_NAME}"));'
    )
    lines.append(f"const UNSCORED_SENTINEL: f32 = {UNSCORED_SENTINEL};")
    lines.append("")
    lines.append("#[derive(Clone)]")
    lines.append("struct SingleCardText {")
    lines.append("    name: String,")
    lines.append("    block: String,")
    lines.append("    score: f32,")
    lines.append("}")
    lines.append("")
    lines.append("#[derive(Clone)]")
    lines.append("struct FlipCardText {")
    lines.append("    front_name: String,")
    lines.append("    front_block: String,")
    lines.append("    front_score: f32,")
    lines.append("    back_name: String,")
    lines.append("    back_block: String,")
    lines.append("    back_score: f32,")
    lines.append("    combined_name: String,")
    lines.append("    // 0 = modal DFC / adventure, 1 = flip card, 2 = transforming DFC.")
    lines.append("    layout_kind: u32,")
    lines.append("}")
    lines.append("")
    lines.append("#[derive(Clone)]")
    lines.append("struct SplitCardText {")
    lines.append("    front_name: String,")
    lines.append("    front_block: String,")
    lines.append("    front_score: f32,")
    lines.append("    back_name: String,")
    lines.append("    back_block: String,")
    lines.append("    back_score: f32,")
    lines.append("    combined_name: String,")
    lines.append("    has_fuse: bool,")
    lines.append("}")
    lines.append("")
    lines.append("struct GeneratedCardTexts {")
    lines.append("    singles: Vec<SingleCardText>,")
    lines.append("    flips: Vec<FlipCardText>,")
    lines.append("    splits: Vec<SplitCardText>,")
    lines.append("    aliases: Vec<(String, String)>,")
    lines.append("}")
    lines.append("")
    lines.append("fn read_u32(bytes: &[u8], cursor: &mut usize) -> Option<u32> {")
    lines.append("    let end = cursor.checked_add(4)?;")
    lines.append("    let chunk = bytes.get(*cursor..end)?;")
    lines.append("    let value = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);")
    lines.append("    *cursor = end;")
    lines.append("    Some(value)")
    lines.append("}")
    lines.append("")
    lines.append("fn read_string(bytes: &[u8], cursor: &mut usize) -> Option<String> {")
    lines.append("    let length = read_u32(bytes, cursor)? as usize;")
    lines.append("    let end = cursor.checked_add(length)?;")
    lines.append("    let chunk = bytes.get(*cursor..end)?;")
    lines.append("    let text = std::str::from_utf8(chunk).ok()?.to_string();")
    lines.append("    *cursor = end;")
    lines.append("    Some(text)")
    lines.append("}")
    lines.append("")
    lines.append("fn read_f32(bytes: &[u8], cursor: &mut usize) -> Option<f32> {")
    lines.append("    let end = cursor.checked_add(4)?;")
    lines.append("    let chunk = bytes.get(*cursor..end)?;")
    lines.append("    let value = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);")
    lines.append("    *cursor = end;")
    lines.append("    Some(value)")
    lines.append("}")
    lines.append("")
    lines.append("fn decode_generated_registry_payload() -> GeneratedCardTexts {")
    lines.append("    let bytes = GENERATED_REGISTRY_PAYLOAD;")
    lines.append('    assert!(bytes.starts_with(b"MGR1"), "invalid generated registry payload magic");')
    lines.append("")
    lines.append("    let mut cursor = 4usize;")
    lines.append('    let singles_count = read_u32(bytes, &mut cursor).expect("missing singles count");')
    lines.append("    let mut singles = Vec::with_capacity(singles_count as usize);")
    lines.append("    for _ in 0..singles_count {")
    lines.append('        let name = read_string(bytes, &mut cursor).expect("missing single-card name");')
    lines.append('        let block = read_string(bytes, &mut cursor).expect("missing single-card block");')
    lines.append('        let score = read_f32(bytes, &mut cursor).expect("missing single-card score");')
    lines.append("        singles.push(SingleCardText { name, block, score });")
    lines.append("    }")
    lines.append("")
    lines.append('    let flips_count = read_u32(bytes, &mut cursor).expect("missing flip-card count");')
    lines.append("    let mut flips = Vec::with_capacity(flips_count as usize);")
    lines.append("    for _ in 0..flips_count {")
    lines.append('        let front_name = read_string(bytes, &mut cursor).expect("missing flip front name");')
    lines.append(
        '        let front_block = read_string(bytes, &mut cursor).expect("missing flip front block");'
    )
    lines.append(
        '        let front_score = read_f32(bytes, &mut cursor).expect("missing flip front score");'
    )
    lines.append('        let back_name = read_string(bytes, &mut cursor).expect("missing flip back name");')
    lines.append(
        '        let back_block = read_string(bytes, &mut cursor).expect("missing flip back block");'
    )
    lines.append(
        '        let back_score = read_f32(bytes, &mut cursor).expect("missing flip back score");'
    )
    lines.append(
        '        let combined_name = read_string(bytes, &mut cursor).expect("missing flip combined name");'
    )
    lines.append('        let layout_kind = read_u32(bytes, &mut cursor).expect("missing flip layout flag");')
    lines.append("        flips.push(FlipCardText {")
    lines.append("            front_name,")
    lines.append("            front_block,")
    lines.append("            front_score,")
    lines.append("            back_name,")
    lines.append("            back_block,")
    lines.append("            back_score,")
    lines.append("            combined_name,")
    lines.append("            layout_kind,")
    lines.append("        });")
    lines.append("    }")
    lines.append("")
    lines.append('    let splits_count = read_u32(bytes, &mut cursor).expect("missing split-card count");')
    lines.append("    let mut splits = Vec::with_capacity(splits_count as usize);")
    lines.append("    for _ in 0..splits_count {")
    lines.append('        let front_name = read_string(bytes, &mut cursor).expect("missing split front name");')
    lines.append(
        '        let front_block = read_string(bytes, &mut cursor).expect("missing split front block");'
    )
    lines.append(
        '        let front_score = read_f32(bytes, &mut cursor).expect("missing split front score");'
    )
    lines.append('        let back_name = read_string(bytes, &mut cursor).expect("missing split back name");')
    lines.append(
        '        let back_block = read_string(bytes, &mut cursor).expect("missing split back block");'
    )
    lines.append(
        '        let back_score = read_f32(bytes, &mut cursor).expect("missing split back score");'
    )
    lines.append(
        '        let combined_name = read_string(bytes, &mut cursor).expect("missing split combined name");'
    )
    lines.append('        let has_fuse = read_u32(bytes, &mut cursor).expect("missing split fuse flag") != 0;')
    lines.append("        splits.push(SplitCardText {")
    lines.append("            front_name,")
    lines.append("            front_block,")
    lines.append("            front_score,")
    lines.append("            back_name,")
    lines.append("            back_block,")
    lines.append("            back_score,")
    lines.append("            combined_name,")
    lines.append("            has_fuse,")
    lines.append("        });")
    lines.append("    }")
    lines.append("")
    lines.append('    let aliases_count = read_u32(bytes, &mut cursor).expect("missing alias count");')
    lines.append("    let mut aliases = Vec::with_capacity(aliases_count as usize);")
    lines.append("    for _ in 0..aliases_count {")
    lines.append('        let alias = read_string(bytes, &mut cursor).expect("missing alias name");')
    lines.append(
        '        let canonical = read_string(bytes, &mut cursor).expect("missing alias canonical name");'
    )
    lines.append("        aliases.push((alias, canonical));")
    lines.append("    }")
    lines.append("")
    lines.append("    assert_eq!(")
    lines.append("        cursor,")
    lines.append("        bytes.len(),")
    lines.append('        "generated registry payload has trailing bytes"')
    lines.append("    );")
    lines.append("")
    lines.append("    GeneratedCardTexts {")
    lines.append("        singles,")
    lines.append("        flips,")
    lines.append("        splits,")
    lines.append("        aliases,")
    lines.append("    }")
    lines.append("}")
    lines.append("")
    lines.append("fn generated_card_texts() -> &'static GeneratedCardTexts {")
    lines.append("    static TEXTS: OnceLock<GeneratedCardTexts> = OnceLock::new();")
    lines.append("    TEXTS.get_or_init(decode_generated_registry_payload)")
    lines.append("}")
    lines.append("")
    lines.append("fn generated_alias_map() -> &'static HashMap<String, String> {")
    lines.append("    static MAP: OnceLock<HashMap<String, String>> = OnceLock::new();")
    lines.append("    MAP.get_or_init(|| {")
    lines.append("        let texts = generated_card_texts();")
    lines.append("        let mut aliases = HashMap::new();")
    lines.append("        for (alias, canonical) in &texts.aliases {")
    lines.append("            aliases.insert(alias.trim().to_lowercase(), canonical.clone());")
    lines.append("        }")
    lines.append("        aliases")
    lines.append("    })")
    lines.append("}")
    lines.append("")
    lines.append("fn resolve_generated_alias_name(name: &str) -> Option<String> {")
    lines.append("    let normalized = name.trim().to_lowercase();")
    lines.append("    if normalized.is_empty() {")
    lines.append("        return None;")
    lines.append("    }")
    lines.append("    generated_alias_map().get(&normalized).cloned()")
    lines.append("}")
    lines.append("")
    lines.append("fn register_generated_aliases(registry: &mut CardRegistry) {")
    lines.append("    let texts = generated_card_texts();")
    lines.append("    for entry in &texts.flips {")
    lines.append(
        "        registry.register_alias(entry.combined_name.as_str(), entry.front_name.as_str());"
    )
    lines.append("    }")
    lines.append("    for entry in &texts.splits {")
    lines.append(
        "        registry.register_alias(entry.combined_name.as_str(), entry.front_name.as_str());"
    )
    lines.append("    }")
    lines.append("    for (alias, canonical) in &texts.aliases {")
    lines.append("        registry.register_alias(alias.as_str(), canonical.as_str());")
    lines.append("    }")
    lines.append("}")
    lines.append("")
    lines.append("struct GeneratedSemanticData {")
    lines.append("    scores_by_name: HashMap<String, f32>,")
    lines.append("    threshold_counts: [usize; 100],")
    lines.append("}")
    lines.append("")
    lines.append("fn generated_semantic_data() -> &'static GeneratedSemanticData {")
    lines.append("    static DATA: OnceLock<GeneratedSemanticData> = OnceLock::new();")
    lines.append("    DATA.get_or_init(|| {")
    lines.append("        let texts = generated_card_texts();")
    lines.append("        let mut scores_by_name: HashMap<String, f32> = HashMap::new();")
    lines.append("        for entry in &texts.singles {")
    lines.append("            if entry.score > UNSCORED_SENTINEL {")
    lines.append("                scores_by_name")
    lines.append("                    .entry(entry.name.to_lowercase())")
    lines.append("                    .and_modify(|score| *score = (*score).max(entry.score))")
    lines.append("                    .or_insert(entry.score);")
    lines.append("            }")
    lines.append("        }")
    lines.append("        for entry in &texts.flips {")
    lines.append("            if entry.front_score > UNSCORED_SENTINEL {")
    lines.append("                scores_by_name")
    lines.append("                    .entry(entry.front_name.to_lowercase())")
    lines.append("                    .and_modify(|score| *score = (*score).max(entry.front_score))")
    lines.append("                    .or_insert(entry.front_score);")
    lines.append("            }")
    lines.append("            if entry.back_score > UNSCORED_SENTINEL {")
    lines.append("                scores_by_name")
    lines.append("                    .entry(entry.back_name.to_lowercase())")
    lines.append("                    .and_modify(|score| *score = (*score).max(entry.back_score))")
    lines.append("                    .or_insert(entry.back_score);")
    lines.append("            }")
    lines.append("            let combined_score = entry.front_score.max(entry.back_score);")
    lines.append("            if combined_score > UNSCORED_SENTINEL {")
    lines.append("                scores_by_name")
    lines.append("                    .entry(entry.combined_name.to_lowercase())")
    lines.append("                    .and_modify(|score| *score = (*score).max(combined_score))")
    lines.append("                    .or_insert(combined_score);")
    lines.append("            }")
    lines.append("        }")
    lines.append("        for entry in &texts.splits {")
    lines.append("            if entry.front_score > UNSCORED_SENTINEL {")
    lines.append("                scores_by_name")
    lines.append("                    .entry(entry.front_name.to_lowercase())")
    lines.append("                    .and_modify(|score| *score = (*score).max(entry.front_score))")
    lines.append("                    .or_insert(entry.front_score);")
    lines.append("            }")
    lines.append("            if entry.back_score > UNSCORED_SENTINEL {")
    lines.append("                scores_by_name")
    lines.append("                    .entry(entry.back_name.to_lowercase())")
    lines.append("                    .and_modify(|score| *score = (*score).max(entry.back_score))")
    lines.append("                    .or_insert(entry.back_score);")
    lines.append("            }")
    lines.append("            let combined_score = entry.front_score.max(entry.back_score);")
    lines.append("            if combined_score > UNSCORED_SENTINEL {")
    lines.append("                scores_by_name")
    lines.append("                    .entry(entry.combined_name.to_lowercase())")
    lines.append("                    .and_modify(|score| *score = (*score).max(combined_score))")
    lines.append("                    .or_insert(combined_score);")
    lines.append("            }")
    lines.append("        }")
    lines.append("")
    lines.append("        let mut threshold_counts = [0usize; 100];")
    lines.append("        for score in scores_by_name.values().copied() {")
    lines.append("            let clamped = score.clamp(0.0, 1.0);")
    lines.append("            for threshold_index in 0..100usize {")
    lines.append("                let threshold = (threshold_index + 1) as f32 / 100.0;")
    lines.append("                if clamped >= threshold {")
    lines.append("                    threshold_counts[threshold_index] += 1;")
    lines.append("                }")
    lines.append("            }")
    lines.append("        }")
    lines.append("")
    lines.append("        GeneratedSemanticData {")
    lines.append("            scores_by_name,")
    lines.append("            threshold_counts,")
    lines.append("        }")
    lines.append("    })")
    lines.append("}")
    lines.append("")
    lines.append("pub fn generated_parser_semantic_score(name: &str) -> Option<f32> {")
    lines.append("    let normalized = name.trim().to_lowercase();")
    lines.append("    if normalized.is_empty() {")
    lines.append("        return None;")
    lines.append("    }")
    lines.append("    generated_semantic_data().scores_by_name.get(&normalized).copied()")
    lines.append("}")
    lines.append("")
    lines.append("pub fn generated_parser_semantic_threshold_counts() -> [usize; 100] {")
    lines.append("    generated_semantic_data().threshold_counts")
    lines.append("}")
    lines.append("")
    lines.append("pub fn generated_parser_semantic_scored_count() -> usize {")
    lines.append("    generated_semantic_data().scores_by_name.len()")
    lines.append("}")
    lines.append("")
    lines.append("fn parse_generated_card_result(name: &str, block: &str) -> Result<Vec<CardDefinition>, String> {")
    lines.append("    let builder = CardDefinitionBuilder::new(CardId::new(), name);")
    lines.append("    let definition = builder")
    lines.append("        .parse_text(block.to_string())")
    lines.append("        .map_err(|e| format!(\"{e:?}\"))?;")
    lines.append("    if let Some(detail) = super::generated_definition_unsupported_mechanics_message(&definition) {")
    lines.append("        return Err(detail);")
    lines.append("    }")
    lines.append("    Ok(vec![definition])")
    lines.append("}")
    lines.append("")
    lines.append("fn parse_generated_card(cards: &mut Vec<CardDefinition>, name: &str, block: &str) {")
    lines.append("    if let Ok(mut parsed) = parse_generated_card_result(name, block) {")
    lines.append("        cards.append(&mut parsed);")
    lines.append("    }")
    lines.append("}")
    lines.append("")
    lines.append("fn parse_generated_flip_card(")
    lines.append("    cards: &mut Vec<CardDefinition>,")
    lines.append("    front_name: &str,")
    lines.append("    front_block: &str,")
    lines.append("    back_name: &str,")
    lines.append("    back_block: &str,")
    lines.append("    layout_kind: u32,")
    lines.append(") {")
    lines.append("    if let Ok(mut parsed) = parse_generated_flip_card_result(front_name, front_block, back_name, back_block, layout_kind) {")
    lines.append("        cards.append(&mut parsed);")
    lines.append("    }")
    lines.append("}")
    lines.append("")
    lines.append("fn parse_generated_flip_card_result(")
    lines.append("    front_name: &str,")
    lines.append("    front_block: &str,")
    lines.append("    back_name: &str,")
    lines.append("    back_block: &str,")
    lines.append("    layout_kind: u32,")
    lines.append(") -> Result<Vec<CardDefinition>, String> {")
    lines.append("    let is_flip = layout_kind == 1;")
    lines.append("    let front_id = CardId::new();")
    lines.append("    let back_id = CardId::new();")
    lines.append("    let front_builder = CardDefinitionBuilder::new(front_id, front_name);")
    lines.append("    let back_builder = CardDefinitionBuilder::new(back_id, back_name);")
    lines.append("    let mut front = front_builder")
    lines.append("        .parse_text(front_block.to_string())")
    lines.append("        .map_err(|e| format!(\"front face: {e:?}\"))?;")
    lines.append("    let mut back = back_builder")
    lines.append("        .parse_text(back_block.to_string())")
    lines.append("        .map_err(|e| format!(\"back face: {e:?}\"))?;")
    lines.append("    front.card.other_face = Some(back_id);")
    lines.append("    back.card.other_face = Some(front_id);")
    lines.append('    front.card.other_face_name = Some(back_name.to_string());')
    lines.append('    back.card.other_face_name = Some(front_name.to_string());')
    lines.append("    // A flip card is not double-faced, so it can flip but not transform.")
    lines.append("    let layout = if is_flip {")
    lines.append("        crate::card::LinkedFaceLayout::Flip")
    lines.append("    } else {")
    lines.append("        crate::card::LinkedFaceLayout::TransformLike")
    lines.append("    };")
    lines.append("    front.card.linked_face_layout = layout;")
    lines.append("    back.card.linked_face_layout = layout;")
    lines.append("    // CR 712.1: only a transforming DFC transforms; a modal DFC played as")
    lines.append("    // a land may be put onto the battlefield with either land face (712.12).")
    lines.append("    front.card.transforming_dfc = layout_kind == 2;")
    lines.append("    back.card.transforming_dfc = layout_kind == 2;")
    lines.append("    if let Some(detail) = super::generated_definition_unsupported_mechanics_message(&front) {")
    lines.append("        return Err(detail);")
    lines.append("    }")
    lines.append("    if let Some(detail) = super::generated_definition_unsupported_mechanics_message(&back) {")
    lines.append("        return Err(detail);")
    lines.append("    }")
    lines.append("    Ok(vec![front, back])")
    lines.append("}")
    lines.append("")
    lines.append("fn parse_generated_split_card(")
    lines.append("    cards: &mut Vec<CardDefinition>,")
    lines.append("    front_name: &str,")
    lines.append("    front_block: &str,")
    lines.append("    back_name: &str,")
    lines.append("    back_block: &str,")
    lines.append("    has_fuse: bool,")
    lines.append(") {")
    lines.append("    if let Ok(mut parsed) = parse_generated_split_card_result(front_name, front_block, back_name, back_block, has_fuse) {")
    lines.append("        cards.append(&mut parsed);")
    lines.append("    }")
    lines.append("}")
    lines.append("")
    lines.append("fn parse_generated_split_card_result(")
    lines.append("    front_name: &str,")
    lines.append("    front_block: &str,")
    lines.append("    back_name: &str,")
    lines.append("    back_block: &str,")
    lines.append("    has_fuse: bool,")
    lines.append(") -> Result<Vec<CardDefinition>, String> {")
    lines.append("    let front_id = CardId::new();")
    lines.append("    let back_id = CardId::new();")
    lines.append("    let front_builder = CardDefinitionBuilder::new(front_id, front_name);")
    lines.append("    let back_builder = CardDefinitionBuilder::new(back_id, back_name);")
    lines.append("    let mut front = front_builder")
    lines.append("        .parse_text(front_block.to_string())")
    lines.append("        .map_err(|e| format!(\"front face: {e:?}\"))?;")
    lines.append("    let mut back = back_builder")
    lines.append("        .parse_text(back_block.to_string())")
    lines.append("        .map_err(|e| format!(\"back face: {e:?}\"))?;")
    lines.append("    front.card.other_face = Some(back_id);")
    lines.append("    back.card.other_face = Some(front_id);")
    lines.append('    front.card.other_face_name = Some(back_name.to_string());')
    lines.append('    back.card.other_face_name = Some(front_name.to_string());')
    lines.append("    front.card.linked_face_layout = crate::card::LinkedFaceLayout::Split;")
    lines.append("    back.card.linked_face_layout = crate::card::LinkedFaceLayout::Split;")
    lines.append("    front.has_fuse = has_fuse;")
    lines.append("    back.has_fuse = has_fuse;")
    lines.append("    if let Some(detail) = super::generated_definition_unsupported_mechanics_message(&front) {")
    lines.append("        return Err(detail);")
    lines.append("    }")
    lines.append("    if let Some(detail) = super::generated_definition_unsupported_mechanics_message(&back) {")
    lines.append("        return Err(detail);")
    lines.append("    }")
    lines.append("    Ok(vec![front, back])")
    lines.append("}")
    lines.append("")
    lines.append("fn generated_definition_group_cache() -> &'static Mutex<HashMap<String, Result<Vec<CardDefinition>, String>>> {")
    lines.append("    static CACHE: OnceLock<Mutex<HashMap<String, Result<Vec<CardDefinition>, String>>>> = OnceLock::new();")
    lines.append("    CACHE.get_or_init(|| Mutex::new(HashMap::new()))")
    lines.append("}")
    lines.append("")
    lines.append("fn parse_generated_definition_group(resolved: &str) -> Result<Vec<CardDefinition>, String> {")
    lines.append("    let texts = generated_card_texts();")
    lines.append("    for entry in &texts.singles {")
    lines.append("        if entry.name.eq_ignore_ascii_case(resolved) {")
    lines.append("            return parse_generated_card_result(entry.name.as_str(), entry.block.as_str());")
    lines.append("        }")
    lines.append("    }")
    lines.append("    for entry in &texts.flips {")
    lines.append("        if entry.front_name.eq_ignore_ascii_case(resolved)")
    lines.append("            || entry.back_name.eq_ignore_ascii_case(resolved)")
    lines.append("            || entry.combined_name.eq_ignore_ascii_case(resolved)")
    lines.append("        {")
    lines.append("            return parse_generated_flip_card_result(")
    lines.append("                entry.front_name.as_str(),")
    lines.append("                entry.front_block.as_str(),")
    lines.append("                entry.back_name.as_str(),")
    lines.append("                entry.back_block.as_str(),")
    lines.append("                entry.layout_kind,")
    lines.append("            );")
    lines.append("        }")
    lines.append("    }")
    lines.append("    for entry in &texts.splits {")
    lines.append("        if entry.front_name.eq_ignore_ascii_case(resolved)")
    lines.append("            || entry.back_name.eq_ignore_ascii_case(resolved)")
    lines.append("            || entry.combined_name.eq_ignore_ascii_case(resolved)")
    lines.append("        {")
    lines.append("            return parse_generated_split_card_result(")
    lines.append("                entry.front_name.as_str(),")
    lines.append("                entry.front_block.as_str(),")
    lines.append("                entry.back_name.as_str(),")
    lines.append("                entry.back_block.as_str(),")
    lines.append("                entry.has_fuse,")
    lines.append("            );")
    lines.append("        }")
    lines.append("    }")
    lines.append("    Err(format!(\"card '{}' not found in card database\", resolved))")
    lines.append("}")
    lines.append("")
    lines.append("fn cached_generated_definition_group(resolved: &str) -> Result<Vec<CardDefinition>, String> {")
    lines.append("    let key = resolved.trim().to_lowercase();")
    lines.append("    if key.is_empty() {")
    lines.append("        return Err(\"card name cannot be empty\".to_string());")
    lines.append("    }")
    lines.append("    if let Some(cached) = generated_definition_group_cache()")
    lines.append("        .lock()")
    lines.append("        .expect(\"generated definition cache mutex poisoned\")")
    lines.append("        .get(&key)")
    lines.append("        .cloned()")
    lines.append("    {")
    lines.append("        return cached;")
    lines.append("    }")
    lines.append("    let parsed = parse_generated_definition_group(resolved);")
    lines.append("    generated_definition_group_cache()")
    lines.append("        .lock()")
    lines.append("        .expect(\"generated definition cache mutex poisoned\")")
    lines.append("        .insert(key, parsed.clone());")
    lines.append("    parsed")
    lines.append("}")
    lines.append("")
    lines.append("fn parsed_generated_cards() -> &'static Vec<CardDefinition> {")
    lines.append("    static PARSED: OnceLock<Vec<CardDefinition>> = OnceLock::new();")
    lines.append("    PARSED.get_or_init(|| {")
    lines.append("        let mut cards = Vec::new();")
    lines.append("        let texts = generated_card_texts();")
    lines.append("        for entry in &texts.singles {")
    lines.append("            parse_generated_card(&mut cards, entry.name.as_str(), entry.block.as_str());")
    lines.append("        }")
    lines.append("        for entry in &texts.flips {")
    lines.append(
        "            parse_generated_flip_card(&mut cards, entry.front_name.as_str(), entry.front_block.as_str(), entry.back_name.as_str(), entry.back_block.as_str(), entry.layout_kind);"
    )
    lines.append("        }")
    lines.append("        for entry in &texts.splits {")
    lines.append(
        "            parse_generated_split_card(&mut cards, entry.front_name.as_str(), entry.front_block.as_str(), entry.back_name.as_str(), entry.back_block.as_str(), entry.has_fuse);"
    )
    lines.append("        }")
    lines.append("        cards")
    lines.append("    })")
    lines.append("}")
    lines.append("")
    lines.append("fn register_parsed_cards(registry: &mut CardRegistry, parsed: Vec<CardDefinition>) {")
    lines.append("    for definition in parsed {")
    lines.append("        if registry.get(definition.card.name.as_str()).is_none() {")
    lines.append("            registry.register(definition);")
    lines.append("        }")
    lines.append("    }")
    lines.append("}")
    lines.append("")
    lines.append("pub fn register_generated_parser_cards(registry: &mut CardRegistry) {")
    lines.append("    register_parsed_cards(registry, parsed_generated_cards().clone());")
    lines.append("    register_generated_aliases(registry);")
    lines.append("}")
    lines.append("")
    lines.append("pub fn generated_parser_entry_count() -> usize {")
    lines.append("    let texts = generated_card_texts();")
    lines.append("    texts.singles.len() + texts.flips.len() + texts.splits.len()")
    lines.append("}")
    lines.append("")
    lines.append("pub fn generated_parser_card_names() -> Vec<String> {")
    lines.append("    let texts = generated_card_texts();")
    lines.append("    let mut names = Vec::with_capacity(texts.singles.len() + texts.flips.len() + texts.splits.len());")
    lines.append("    for entry in &texts.singles {")
    lines.append("        names.push(entry.name.clone());")
    lines.append("    }")
    lines.append("    for entry in &texts.flips {")
    lines.append("        names.push(entry.front_name.clone());")
    lines.append("    }")
    lines.append("    for entry in &texts.splits {")
    lines.append("        names.push(entry.front_name.clone());")
    lines.append("    }")
    lines.append("    names")
    lines.append("}")
    lines.append("")
    lines.append("#[cfg(test)]")
    lines.append("pub fn generated_parser_card_aliases() -> Vec<(String, String)> {")
    lines.append("    generated_card_texts().aliases.clone()")
    lines.append("}")
    lines.append("")
    lines.append(
        "pub fn register_generated_parser_cards_chunk(registry: &mut CardRegistry, cursor: usize, chunk_size: usize) -> usize {"
    )
    lines.append("    let texts = generated_card_texts();")
    lines.append("    let singles_len = texts.singles.len();")
    lines.append("    let flips_len = texts.flips.len();")
    lines.append("    let total = singles_len + flips_len + texts.splits.len();")
    lines.append("    if total == 0 {")
    lines.append("        return 0;")
    lines.append("    }")
    lines.append("    let mut index = cursor.min(total);")
    lines.append("    if index >= total {")
    lines.append("        return total;")
    lines.append("    }")
    lines.append("    let step = chunk_size.max(1);")
    lines.append("    let end = index.saturating_add(step).min(total);")
    lines.append("    while index < end {")
    lines.append("        if index < singles_len {")
    lines.append("            let entry = &texts.singles[index];")
    lines.append("            if let Ok(parsed) = cached_generated_definition_group(entry.name.as_str()) {")
    lines.append("                register_parsed_cards(registry, parsed);")
    lines.append("            }")
    lines.append("        } else if index < singles_len + flips_len {")
    lines.append("            let entry = &texts.flips[index - singles_len];")
    lines.append("            if let Ok(parsed) = cached_generated_definition_group(entry.front_name.as_str()) {")
    lines.append("                register_parsed_cards(registry, parsed);")
    lines.append("            }")
    lines.append(
        "            register_generated_aliases(registry);"
    )
    lines.append("        } else {")
    lines.append("            let entry = &texts.splits[index - singles_len - flips_len];")
    lines.append("            if let Ok(parsed) = cached_generated_definition_group(entry.front_name.as_str()) {")
    lines.append("                register_parsed_cards(registry, parsed);")
    lines.append("            }")
    lines.append(
        "            register_generated_aliases(registry);"
    )
    lines.append("        }")
    lines.append("        index += 1;")
    lines.append("    }")
    lines.append("    index")
    lines.append("}")
    lines.append("")
    lines.append("pub fn register_generated_parser_cards_if_name<F>(")
    lines.append("    registry: &mut CardRegistry,")
    lines.append("    mut include_name: F,")
    lines.append(") where")
    lines.append("    F: FnMut(&str) -> bool,")
    lines.append("{")
    lines.append("    let texts = generated_card_texts();")
    lines.append("    for entry in &texts.singles {")
    lines.append("        if !include_name(entry.name.as_str()) {")
    lines.append("            continue;")
    lines.append("        }")
    lines.append("        if let Ok(parsed) = cached_generated_definition_group(entry.name.as_str()) {")
    lines.append("            register_parsed_cards(registry, parsed);")
    lines.append("        }")
    lines.append("    }")
    lines.append("    for entry in &texts.flips {")
    lines.append("        if !include_name(entry.front_name.as_str())")
    lines.append("            && !include_name(entry.back_name.as_str())")
    lines.append("            && !include_name(entry.combined_name.as_str())")
    lines.append("        {")
    lines.append("            continue;")
    lines.append("        }")
    lines.append("        if let Ok(parsed) = cached_generated_definition_group(entry.front_name.as_str()) {")
    lines.append("            register_parsed_cards(registry, parsed);")
    lines.append("        }")
    lines.append(
        "        register_generated_aliases(registry);"
    )
    lines.append("    }")
    lines.append("    for entry in &texts.splits {")
    lines.append("        if !include_name(entry.front_name.as_str())")
    lines.append("            && !include_name(entry.back_name.as_str())")
    lines.append("            && !include_name(entry.combined_name.as_str())")
    lines.append("        {")
    lines.append("            continue;")
    lines.append("        }")
    lines.append("        if let Ok(parsed) = cached_generated_definition_group(entry.front_name.as_str()) {")
    lines.append("            register_parsed_cards(registry, parsed);")
    lines.append("        }")
    lines.append(
        "        register_generated_aliases(registry);"
    )
    lines.append("    }")
    lines.append("}")
    lines.append("")
    lines.append(
        "pub fn generated_parser_card_parse_source(name: &str) -> Option<(String, String)> {"
    )
    lines.append("    let texts = generated_card_texts();")
    lines.append("    let normalized = name.trim();")
    lines.append("    let resolved = resolve_generated_alias_name(normalized)")
    lines.append("        .unwrap_or_else(|| normalized.to_string());")
    lines.append("")
    lines.append("    for entry in &texts.singles {")
    lines.append("        if entry.name.eq_ignore_ascii_case(resolved.as_str()) {")
    lines.append("            return Some((entry.name.clone(), entry.block.clone()));")
    lines.append("        }")
    lines.append("    }")
    lines.append("")
    lines.append("    for entry in &texts.flips {")
    lines.append("        if entry.front_name.eq_ignore_ascii_case(resolved.as_str()) {")
    lines.append(
        "            return Some((entry.front_name.clone(), entry.front_block.clone()));"
    )
    lines.append("        }")
    lines.append("        if entry.back_name.eq_ignore_ascii_case(resolved.as_str()) {")
    lines.append(
        "            return Some((entry.back_name.clone(), entry.back_block.clone()));"
    )
    lines.append("        }")
    lines.append("        if entry.combined_name.eq_ignore_ascii_case(resolved.as_str()) {")
    lines.append(
        "            return Some((entry.front_name.clone(), entry.front_block.clone()));"
    )
    lines.append("        }")
    lines.append("    }")
    lines.append("")
    lines.append("    for entry in &texts.splits {")
    lines.append("        if entry.front_name.eq_ignore_ascii_case(resolved.as_str()) {")
    lines.append(
        "            return Some((entry.front_name.clone(), entry.front_block.clone()));"
    )
    lines.append("        }")
    lines.append("        if entry.back_name.eq_ignore_ascii_case(resolved.as_str()) {")
    lines.append(
        "            return Some((entry.back_name.clone(), entry.back_block.clone()));"
    )
    lines.append("        }")
    lines.append("        if entry.combined_name.eq_ignore_ascii_case(resolved.as_str()) {")
    lines.append(
        "            return Some((entry.front_name.clone(), entry.front_block.clone()));"
    )
    lines.append("        }")
    lines.append("    }")
    lines.append("")
    lines.append("    None")
    lines.append("}")
    lines.append("")
    lines.append("pub fn try_compile_card_by_name(name: &str) -> Result<CardDefinition, String> {")
    lines.append("    let normalized = name.trim();")
    lines.append("    let resolved = resolve_generated_alias_name(normalized)")
    lines.append("        .unwrap_or_else(|| normalized.to_string());")
    lines.append("    let definitions = cached_generated_definition_group(resolved.as_str())?;")
    lines.append("    definitions")
    lines.append("        .iter()")
    lines.append("        .find(|definition| definition.card.name.eq_ignore_ascii_case(resolved.as_str()))")
    lines.append("        .or_else(|| definitions.first())")
    lines.append("        .cloned()")
    lines.append("        .ok_or_else(|| format!(\"card '{}' not found in card database\", name))")
    lines.append("}")
    lines.append("")

    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text("\n".join(lines), encoding="utf-8")


def append_u32(buffer: bytearray, value: int) -> None:
    buffer.extend(struct.pack("<I", value))


def append_string(buffer: bytearray, value: str) -> None:
    encoded = value.encode("utf-8")
    append_u32(buffer, len(encoded))
    buffer.extend(encoded)


def append_f32(buffer: bytearray, value: float) -> None:
    buffer.extend(struct.pack("<f", value))


def write_generated_payload(
    ordered: List[SingleEntry],
    flips_ordered: List[FlipPair],
    splits_ordered: List[SplitPair],
    aliases_ordered: List[AliasEntry],
    payload_path: Path,
) -> None:
    payload = bytearray()
    payload.extend(b"MGR1")
    append_u32(payload, len(ordered))
    for name, block, score, _metadata in ordered:
        append_string(payload, name)
        append_string(payload, block)
        append_f32(payload, score)

    append_u32(payload, len(flips_ordered))
    for (
        front_name,
        front_block,
        front_score,
        back_name,
        back_block,
        back_score,
        combined_name,
        metadata,
    ) in flips_ordered:
        append_string(payload, front_name)
        append_string(payload, front_block)
        append_f32(payload, front_score)
        append_string(payload, back_name)
        append_string(payload, back_block)
        append_f32(payload, back_score)
        append_string(payload, combined_name)
        # Layout kind: 1 = flip card, 2 = transforming DFC (Scryfall
        # `transform`), 0 = modal DFC / other linked layouts.
        linked_layout = metadata.get("layout")
        append_u32(
            payload,
            1 if linked_layout == "flip" else 2 if linked_layout == "transform" else 0,
        )

    append_u32(payload, len(splits_ordered))
    for (
        front_name,
        front_block,
        front_score,
        back_name,
        back_block,
        back_score,
        combined_name,
        has_fuse,
        _metadata,
    ) in splits_ordered:
        append_string(payload, front_name)
        append_string(payload, front_block)
        append_f32(payload, front_score)
        append_string(payload, back_name)
        append_string(payload, back_block)
        append_f32(payload, back_score)
        append_string(payload, combined_name)
        append_u32(payload, 1 if has_fuse else 0)

    append_u32(payload, len(aliases_ordered))
    for alias, canonical in aliases_ordered:
        append_string(payload, alias)
        append_string(payload, canonical)

    payload_path.write_bytes(payload)


def frontend_score(score: float) -> float | None:
    if score <= UNSCORED_SENTINEL:
        return None
    return max(0.0, min(1.0, float(score)))


def is_full_art_print(card: dict) -> bool:
    return bool(card.get("full_art"))


def is_standard_printing(card: dict) -> bool:
    """Mirror the UI's standard-printing policy in generated card metadata."""
    if not isinstance(card, dict):
        return False
    if card.get("full_art") is True or card.get("textless") is True:
        return False
    if card.get("border_color") == "borderless":
        return False
    return not any(
        effect in {"showcase", "extendedart", "borderless"}
        for effect in (card.get("frame_effects") or [])
    )


def compact_image_uris(raw: object) -> dict:
    if not isinstance(raw, dict):
        return {}
    # Scryfall drops the old JPEG versions after January 1, 2027. Fall back to
    # them only for a cards.json that predates the WebP keys; the UI upgrades
    # those URLs when it reads them.
    for keys in (
        ("thumb", "grid", "display", "crop", "art"),
        ("small", "normal", "large", "border_crop", "art_crop"),
    ):
        out = {
            key: raw[key].strip()
            for key in keys
            if isinstance(raw.get(key), str) and raw[key].strip()
        }
        if out:
            return out
    return {}


def compact_scryfall_metadata(card: dict, *, face: dict | None = None) -> dict:
    source = face if isinstance(face, dict) else card
    metadata = {
        "full_art": is_full_art_print(card),
        "standard_printing": is_standard_printing(card),
        "frame": card.get("frame") if isinstance(card.get("frame"), str) else None,
        "image_uris": compact_image_uris(
            source.get("image_uris") or card.get("image_uris")
        ),
        "mana_cost": source.get("mana_cost") if isinstance(source.get("mana_cost"), str) else None,
        "oracle_text": source.get("oracle_text") if isinstance(source.get("oracle_text"), str) else "",
        "produced_mana": source.get("produced_mana") if isinstance(source.get("produced_mana"), list) else [],
    }
    if face is not None:
        name = face.get("name")
        if isinstance(name, str) and name.strip():
            metadata["name"] = name.strip()
    return metadata


def compact_linked_scryfall_metadata(card: dict, front: dict, back: dict) -> dict:
    metadata = compact_scryfall_metadata(card)
    # The Scryfall layout keeps flip cards apart from double-faced cards: a
    # flip card can flip but not transform (CR 712.9).
    layout = card.get("layout")
    if isinstance(layout, str) and layout.strip():
        metadata["layout"] = layout.strip().lower()
    metadata["faces"] = [
        compact_scryfall_metadata(card, face=front),
        compact_scryfall_metadata(card, face=back),
    ]
    return metadata


def frontend_aliases_for(
    aliases_by_canonical: Dict[str, List[str]],
    *canonical_names: str,
) -> List[dict]:
    out: List[dict] = []
    seen: set[tuple[str, str]] = set()
    for canonical in canonical_names:
        for alias in aliases_by_canonical.get(canonical.casefold(), []):
            key = (alias.casefold(), canonical.casefold())
            if key in seen:
                continue
            seen.add(key)
            out.append({"alias": alias, "canonical": canonical})
    out.sort(key=lambda entry: entry["alias"].casefold())
    return out


def frontend_asset_payload_for_single(
    entry: SingleEntry,
    aliases_by_canonical: Dict[str, List[str]],
) -> dict:
    name, block, score, metadata = entry
    return {
        "version": FRONTEND_CARD_ASSET_VERSION,
        "canonicalName": name,
        "aliases": frontend_aliases_for(aliases_by_canonical, name),
        "scryfall": metadata,
        "group": {
            "kind": "single",
            "name": name,
            "block": block,
            "score": frontend_score(score),
        },
    }


def frontend_asset_payload_for_linked(
    *,
    layout: str,
    front_name: str,
    front_block: str,
    front_score: float,
    back_name: str,
    back_block: str,
    back_score: float,
    combined_name: str,
    has_fuse: bool,
    metadata: dict,
    aliases_by_canonical: Dict[str, List[str]],
) -> dict:
    aliases = frontend_aliases_for(aliases_by_canonical, front_name, back_name)
    aliases.append({"alias": combined_name, "canonical": front_name})
    aliases.sort(key=lambda entry: (entry["alias"].casefold(), entry["canonical"].casefold()))
    deduped_aliases = []
    seen: set[tuple[str, str]] = set()
    for alias in aliases:
        key = (alias["alias"].casefold(), alias["canonical"].casefold())
        if key in seen:
            continue
        seen.add(key)
        deduped_aliases.append(alias)

    return {
        "version": FRONTEND_CARD_ASSET_VERSION,
        "canonicalName": front_name,
        "aliases": deduped_aliases,
        "scryfall": metadata,
        "group": {
            "kind": "linked",
            "layout": layout,
            "combinedName": combined_name,
            "hasFuse": has_fuse,
            "faces": [
                {
                    "name": front_name,
                    "block": front_block,
                    "score": frontend_score(front_score),
                },
                {
                    "name": back_name,
                    "block": back_block,
                    "score": frontend_score(back_score),
                },
            ],
        },
    }


def frontend_payload_key(payload: dict) -> str:
    return json.dumps(payload, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def frontend_source_group_matches(existing: object, generated: object) -> bool:
    if isinstance(existing, dict) and isinstance(generated, dict):
        if existing.keys() != generated.keys():
            return False
        return all(
            (
                struct.pack("!f", float(existing[key]))
                == struct.pack("!f", float(generated[key]))
                if key == "score"
                and isinstance(existing[key], (int, float))
                and isinstance(generated[key], (int, float))
                else frontend_source_group_matches(existing[key], generated[key])
            )
            for key in existing
        )
    if isinstance(existing, list) and isinstance(generated, list):
        return len(existing) == len(generated) and all(
            frontend_source_group_matches(old, new)
            for old, new in zip(existing, generated)
        )
    return existing == generated


def add_frontend_route(
    routes: Dict[str, dict],
    route_name: str,
    payload: dict,
) -> None:
    slug = frontend_card_route_key(route_name)
    existing = routes.get(slug)
    if existing is None:
        routes[slug] = payload
        return
    if frontend_payload_key(existing) == frontend_payload_key(payload):
        return
    raise RuntimeError(
        "[generate_baked_registry] frontend card route collision for "
        f"{slug!r}: {existing.get('canonicalName')!r} vs {payload.get('canonicalName')!r}"
    )


def load_dungeon_sources(path: Path = DUNGEON_SOURCE_PATH) -> List[dict]:
    payload = json.loads(path.read_text(encoding="utf-8"))
    dungeons = payload.get("dungeons")
    if not isinstance(dungeons, list):
        raise RuntimeError(f"[generate_baked_registry] {path} has no dungeons list")
    return dungeons


def frontend_asset_payload_for_dungeon(dungeon: dict) -> dict:
    """A dungeon route. The artifact baker compiles `block` like a single
    card; the engine files the result in its dungeon catalog (CR 309.2), not
    the deck-building registry. Room abilities compile from the printed
    "Room — effect. (Leads to: ...)" lines (CR 309.4c, 309.5a)."""
    name = dungeon["name"]
    block = f"Type: {dungeon['type_line']}\n{dungeon['oracle_text']}"
    return {
        "version": FRONTEND_CARD_ASSET_VERSION,
        "canonicalName": name,
        "aliases": [],
        "scryfall": {"oracle_id": dungeon.get("oracle_id")},
        "group": {
            "kind": "dungeon",
            "name": name,
            "block": block,
        },
    }


CARDS_JSON_PATH = ROOT / "cards.json"
STICKER_TICKET_ROW = re.compile(r"^((?:\{TK\})+) — (.+)$")
STICKER_PT_ROW = re.compile(r"^(\d+)/(\d+)$")
# Ability rows compile in the context of a generic permanent, so "this
# creature" and "this permanent" both resolve the way they will on the
# stickered object.
STICKER_ROW_BLOCK_PREFIX = "Type: Artifact Creature\nPower/Toughness: 1/1\n"
# Name stickers are the words of the sheet's name (CR 123.6); these
# multi-word stickers stay whole.
MULTI_WORD_NAME_STICKERS = ("Hot Dog",)
# Every Unfinity sticker sheet carries one art sticker; the oracle data
# lists only the ticket rows.
ART_STICKERS_PER_SHEET = 1


def load_sticker_sheet_sources(path: Path = CARDS_JSON_PATH) -> List[dict]:
    """Unfinity sticker sheets (CR 123.2). They are not cards; cards.json
    carries each as a "Stickers" entry whose oracle lines are its ticket rows."""
    try:
        payload = json.loads(path.read_text(encoding="utf-8"))
    except FileNotFoundError:
        return []
    entries = payload.values() if isinstance(payload, dict) else payload
    sheets = [
        entry
        for entry in entries
        if isinstance(entry, dict) and entry.get("type_line") == "Stickers"
    ]
    sheets.sort(key=lambda entry: entry["name"].casefold())
    return sheets


def sticker_sheet_name_stickers(name: str) -> List[str]:
    words: List[str] = []
    remaining = name.split()
    while remaining:
        for phrase in MULTI_WORD_NAME_STICKERS:
            parts = phrase.split()
            if remaining[: len(parts)] == parts:
                words.append(phrase)
                remaining = remaining[len(parts):]
                break
        else:
            words.append(remaining.pop(0))
    return words


def sticker_sheet_route_name(name: str) -> str:
    return f"{name} (sticker sheet)"


def frontend_asset_payload_for_sticker_sheet(sheet: dict) -> dict:
    """A sticker sheet route. The artifact baker compiles each ability row's
    block; the engine files the sheet in its sticker-sheet catalog, from which
    a player's chosen sheets become accessible (CR 103.2d, 123.2c)."""
    name = sheet["name"]
    rows = []
    for index, line in enumerate(str(sheet.get("oracle_text") or "").splitlines()):
        match = STICKER_TICKET_ROW.match(line.strip())
        if not match:
            continue
        ticket_cost = len(match.group(1)) // len("{TK}")
        text = match.group(2).strip()
        pt = STICKER_PT_ROW.match(text)
        row = {"index": index, "ticketCost": ticket_cost, "text": text}
        if pt:
            row["power"] = int(pt.group(1))
            row["toughness"] = int(pt.group(2))
        else:
            row["block"] = STICKER_ROW_BLOCK_PREFIX + text
        rows.append(row)
    return {
        "version": FRONTEND_CARD_ASSET_VERSION,
        "canonicalName": name,
        "aliases": [],
        "scryfall": {"oracle_id": sheet.get("oracle_id")},
        "group": {
            "kind": "sticker_sheet",
            "name": name,
            "nameStickers": sticker_sheet_name_stickers(name),
            "artStickers": ART_STICKERS_PER_SHEET,
            "rows": rows,
        },
    }


def threshold_counts_for_scores(scores: Iterable[float]) -> List[int]:
    threshold_counts = [0] * 100
    for raw_score in scores:
        score = max(0.0, min(1.0, float(raw_score)))
        for idx in range(100):
            threshold = (idx + 1) / 100.0
            if score >= threshold:
                threshold_counts[idx] += 1
    return threshold_counts


def write_frontend_card_assets(
    cards: Dict[str, SingleEntry],
    flips: List[FlipPair],
    prepares: List[FlipPair],
    splits: List[SplitPair],
    aliases: List[AliasEntry],
    cards_dir: Path,
) -> None:
    ordered = sorted(cards.values(), key=lambda pair: pair[0].casefold())
    flips_ordered = sorted(flips, key=lambda pair: pair[0].casefold())
    splits_ordered = sorted(splits, key=lambda pair: pair[0].casefold())
    aliases_ordered = sorted(aliases, key=lambda pair: pair[0].casefold())

    aliases_by_canonical: Dict[str, List[str]] = {}
    for alias, canonical in aliases_ordered:
        aliases_by_canonical.setdefault(canonical.casefold(), []).append(alias)

    routes: Dict[str, dict] = {}
    index_cards: List[dict] = []

    for entry in ordered:
        name, _block, score, _metadata = entry
        payload = frontend_asset_payload_for_single(entry, aliases_by_canonical)
        add_frontend_route(routes, name, payload)
        for alias in aliases_by_canonical.get(name.casefold(), []):
            add_frontend_route(routes, alias, payload)
        index_cards.append(
            {
                "name": name,
                "route": frontend_card_route_key(name),
                "score": frontend_score(score),
            }
        )

    for entry in flips_ordered:
        (
            front_name,
            front_block,
            front_score,
            back_name,
            back_block,
            back_score,
            combined_name,
            metadata,
        ) = entry
        payload = frontend_asset_payload_for_linked(
            layout=(
                "flip"
                if metadata.get("layout") == "flip"
                else "transform"
                if metadata.get("layout") == "transform"
                else "transform_like"
            ),
            front_name=front_name,
            front_block=front_block,
            front_score=front_score,
            back_name=back_name,
            back_block=back_block,
            back_score=back_score,
            combined_name=combined_name,
            has_fuse=False,
            metadata=metadata,
            aliases_by_canonical=aliases_by_canonical,
        )
        for route_name in (front_name, back_name, combined_name):
            add_frontend_route(routes, route_name, payload)
        for alias in aliases_by_canonical.get(front_name.casefold(), []):
            add_frontend_route(routes, alias, payload)
        for alias in aliases_by_canonical.get(back_name.casefold(), []):
            add_frontend_route(routes, alias, payload)
        index_cards.append(
            {
                "name": front_name,
                "route": frontend_card_route_key(front_name),
                "score": frontend_score(front_score),
            }
        )

    # A prepare card claims only its creature face (plus the combined name):
    # the spell face is a copy of an existing card, and 18 of them share a
    # name with a real card, so routing or aliasing it would shadow that card.
    for entry in sorted(prepares, key=lambda pair: pair[0].casefold()):
        (
            front_name,
            front_block,
            front_score,
            back_name,
            back_block,
            back_score,
            combined_name,
            metadata,
        ) = entry
        payload = frontend_asset_payload_for_linked(
            layout="prepare",
            front_name=front_name,
            front_block=front_block,
            front_score=front_score,
            back_name=back_name,
            back_block=back_block,
            back_score=back_score,
            combined_name=combined_name,
            has_fuse=False,
            metadata=metadata,
            aliases_by_canonical=aliases_by_canonical,
        )
        payload["aliases"] = [
            alias
            for alias in payload["aliases"]
            if alias["canonical"].casefold() != back_name.casefold()
        ]
        for route_name in (front_name, combined_name):
            add_frontend_route(routes, route_name, payload)
        for alias in aliases_by_canonical.get(front_name.casefold(), []):
            add_frontend_route(routes, alias, payload)
        index_cards.append(
            {
                "name": front_name,
                "route": frontend_card_route_key(front_name),
                "score": frontend_score(front_score),
            }
        )

    for entry in splits_ordered:
        (
            front_name,
            front_block,
            front_score,
            back_name,
            back_block,
            back_score,
            combined_name,
            has_fuse,
            metadata,
        ) = entry
        payload = frontend_asset_payload_for_linked(
            layout="split",
            front_name=front_name,
            front_block=front_block,
            front_score=front_score,
            back_name=back_name,
            back_block=back_block,
            back_score=back_score,
            combined_name=combined_name,
            has_fuse=has_fuse,
            metadata=metadata,
            aliases_by_canonical=aliases_by_canonical,
        )
        for route_name in (front_name, back_name, combined_name):
            add_frontend_route(routes, route_name, payload)
        for alias in aliases_by_canonical.get(front_name.casefold(), []):
            add_frontend_route(routes, alias, payload)
        for alias in aliases_by_canonical.get(back_name.casefold(), []):
            add_frontend_route(routes, alias, payload)
        index_cards.append(
            {
                "name": front_name,
                "route": frontend_card_route_key(front_name),
                "score": frontend_score(front_score),
            }
        )

    index_dungeons: List[dict] = []
    for dungeon in load_dungeon_sources():
        add_frontend_route(routes, dungeon["name"], frontend_asset_payload_for_dungeon(dungeon))
        index_dungeons.append(
            {"name": dungeon["name"], "route": frontend_card_route_key(dungeon["name"])}
        )

    index_sticker_sheets: List[dict] = []
    for sheet in load_sticker_sheet_sources():
        route_name = sticker_sheet_route_name(sheet["name"])
        add_frontend_route(routes, route_name, frontend_asset_payload_for_sticker_sheet(sheet))
        index_sticker_sheets.append(
            {"name": sheet["name"], "route": frontend_card_route_key(route_name)}
        )

    cards_dir.mkdir(parents=True, exist_ok=True)

    retained_artifact_routes = 0
    for route, payload in sorted(routes.items()):
        route_path = cards_dir / f"{route}.json"
        payload_to_write = dict(payload)
        try:
            existing = json.loads(route_path.read_text(encoding="utf-8"))
        except (FileNotFoundError, OSError, json.JSONDecodeError):
            existing = None
        if (
            isinstance(existing, dict)
            and frontend_source_group_matches(
                existing.get("group"), payload.get("group")
            )
            and isinstance(existing.get("artifacts"), list)
        ):
            # The Rust baker validates format, engine schema, payload checksum,
            # and each source checksum before accepting these. Carrying the
            # candidate forward makes interrupted and metadata-only rebuilds
            # resumable without trusting Python to validate compiler output.
            payload_to_write["artifacts"] = existing["artifacts"]
            retained_artifact_routes += 1
        route_path.write_text(
            json.dumps(payload_to_write, ensure_ascii=False, separators=(",", ":")),
            encoding="utf-8",
        )

    live_route_files = {f"{route}.json" for route in routes}
    for stale_path in cards_dir.glob("*.json"):
        if stale_path.name != "index.json" and stale_path.name not in live_route_files:
            stale_path.unlink()

    index_cards.sort(key=lambda entry: entry["name"].casefold())
    scored_scores = [
        entry["score"]
        for entry in index_cards
        if isinstance(entry.get("score"), (int, float))
    ]
    index_payload = {
        "version": FRONTEND_CARD_ASSET_VERSION,
        "routeFormat": "ironsmith-card-route-key-v1",
        "cardCount": len(index_cards),
        "routeCount": len(routes),
        "scoredCount": len(scored_scores),
        "thresholdCounts": threshold_counts_for_scores(scored_scores),
        "cards": index_cards,
        "dungeons": index_dungeons,
        "stickerSheets": index_sticker_sheets,
    }
    (cards_dir / "index.json").write_text(
        json.dumps(index_payload, ensure_ascii=False, separators=(",", ":")),
        encoding="utf-8",
    )
    if retained_artifact_routes:
        print(
            "[generate_baked_registry] retained compiled artifacts for "
            f"{retained_artifact_routes} unchanged route(s)"
        )


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Generate baked parser registry source from the registry SQLite DB"
    )
    parser.add_argument(
        "--out",
        dest="out",
        default=str(OUT_FILE),
        help="Output Rust source file path",
    )
    parser.add_argument(
        "--db-path",
        dest="db_path",
        default=os.environ.get(REGISTRY_DB_PATH_ENV, str(DEFAULT_DB_PATH)),
        help="Path to the registry SQLite DB",
    )
    parser.add_argument(
        "--cards",
        type=Path,
        help="Current Scryfall bulk file used to resolve renamed printings",
    )
    parser.add_argument(
        "--frontend-cards-dir",
        dest="frontend_cards_dir",
        default=None,
        help="Optional output directory for browser-loaded per-card compilation JSON assets",
    )
    return parser.parse_args()


def main() -> None:
    args = parse_args()
    output_path = Path(args.out)
    db_path = Path(args.db_path)
    if not db_path.exists():
        raise FileNotFoundError(
            f"[generate_baked_registry] registry DB not found: {db_path}"
        )
    semantic_scores = load_latest_semantic_scores(db_path)
    print_names = current_print_names(args.cards) if args.cards is not None else None
    cards, flips, prepares, splits, aliases = collect_unique_blocks(db_path, semantic_scores, print_names)
    write_generated_source(cards, flips, splits, aliases, output_path)
    if args.frontend_cards_dir:
        write_frontend_card_assets(
            cards,
            flips,
            prepares,
            splits,
            aliases,
            Path(args.frontend_cards_dir),
        )
    print(
        f"wrote {output_path} with {len(cards) + 2 * len(flips) + 2 * len(splits)} source cards "
        f"(semantic scores loaded from DB: {len(semantic_scores)})"
    )
    if args.frontend_cards_dir:
        print(f"wrote frontend card assets to {Path(args.frontend_cards_dir)}")


if __name__ == "__main__":
    main()
