#!/usr/bin/env bash
# Parse the complete rebuild before starting long-running commands. Bash otherwise
# reads later sections from disk after a build, which breaks if this file is edited
# in the meantime.
rebuild_wasm_main() {
set -euo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PKG_DIR="$ROOT_DIR/pkg"
DEMO_PKG_DIR="$ROOT_DIR/web/wasm_demo/pkg"
DEFAULT_CARDS_FILE="$ROOT_DIR/cards.json"
DEFAULT_DB_PATH="$ROOT_DIR/reports/engine-status.sqlite3"
DEFAULT_FRONTEND_SCORES_FILE="$ROOT_DIR/web/ui/public/ironsmith_semantic_scores.json"
DEFAULT_FRONTEND_CARDS_DIR="$ROOT_DIR/web/ui/public/cards"
FRONTEND_CARDS_CACHE_MANIFEST_NAME=".ironsmith_frontend_cards_checksum"

FEATURES="wasm-lean"
XMAGE_FIXTURES=0
OPTIMIZE_WASM=0
CARDS_FILE="${IRONSMITH_CARDS_FILE:-$DEFAULT_CARDS_FILE}"
if [[ -n "${IRONSMITH_SCRYFALL_METADATA_FILE:-}" ]]; then
  SCRYFALL_METADATA_FILE="$IRONSMITH_SCRYFALL_METADATA_FILE"
  SCRYFALL_METADATA_FILE_SET=1
else
  SCRYFALL_METADATA_FILE="${CARDS_FILE}.scryfall-bulk-data.json"
  SCRYFALL_METADATA_FILE_SET=0
fi
DB_PATH="${IRONSMITH_REGISTRY_DB_PATH:-$DEFAULT_DB_PATH}"
FRONTEND_SCORES_FILE="${IRONSMITH_FRONTEND_SEMANTIC_SCORES_FILE:-$DEFAULT_FRONTEND_SCORES_FILE}"
FRONTEND_CARDS_DIR="${IRONSMITH_FRONTEND_CARDS_DIR:-$DEFAULT_FRONTEND_CARDS_DIR}"
SYNC_SCRYFALL_CARDS="${IRONSMITH_SYNC_SCRYFALL_CARDS:-1}"
NO_DEFAULT_FEATURES=1
WASM_OPT_LEVEL="${IRONSMITH_WASM_OPT_LEVEL:--Oz}"
WASM_CARGO_PROFILE="wasm-release"
ARTIFACT_COMPILER_FINGERPRINT=""

require_cmd() {
  command -v "$1" >/dev/null 2>&1 || {
    echo "missing required command: $1" >&2
    exit 1
  }
}

cargo_locked_version() {
  python3 - "$ROOT_DIR/Cargo.lock" "$1" <<'PY'
import re
import sys
from pathlib import Path

lock = Path(sys.argv[1]).read_text(encoding="utf-8")
name = re.escape(sys.argv[2])
match = re.search(
    rf'^\[\[package\]\]\nname = "{name}"\nversion = "([^"]+)"',
    lock,
    re.MULTILINE,
)
print(match.group(1) if match else "")
PY
}

# The artifact fingerprint resolves the workspace with `cargo metadata --offline`,
# which a checkout whose cargo cache has never seen these registry and git
# dependencies cannot answer. Fetch them once so a first run gets that far.
ensure_cargo_dependencies_available() {
  if cargo metadata --locked --offline --format-version 1 >/dev/null 2>&1; then
    return 0
  fi
  echo "[INFO] fetching pinned cargo dependencies for this checkout..."
  cargo fetch --locked
}

ensure_wasm_target() {
  if ! command -v rustup >/dev/null 2>&1; then
    if ! rustc --print target-libdir --target wasm32-unknown-unknown >/dev/null 2>&1; then
      cat >&2 <<EOF
[ERROR] the wasm32-unknown-unknown Rust target is not installed and rustup is not on PATH.
Install it with your Rust toolchain manager, for example:
  rustup target add wasm32-unknown-unknown
EOF
      exit 1
    fi
    return 0
  fi
  if rustup target list --installed 2>/dev/null | grep -qx "wasm32-unknown-unknown"; then
    return 0
  fi
  echo "[INFO] installing the wasm32-unknown-unknown Rust target..."
  rustup target add wasm32-unknown-unknown
}

# wasm-bindgen refuses to bind a module built against a different version of its
# crate, so the CLI is pinned to whatever Cargo.lock resolves for the workspace.
ensure_wasm_bindgen_cli() {
  local pinned
  local installed
  pinned="$(cargo_locked_version wasm-bindgen)"
  if [[ -z "$pinned" ]]; then
    echo "[ERROR] could not read the pinned wasm-bindgen version from Cargo.lock" >&2
    exit 1
  fi
  if ! command -v wasm-bindgen >/dev/null 2>&1; then
    echo "[INFO] installing wasm-bindgen-cli $pinned..."
    cargo install wasm-bindgen-cli --version "$pinned" --locked
  fi
  installed="$(wasm-bindgen --version 2>/dev/null | awk '{print $2}')"
  if [[ "$installed" != "$pinned" ]]; then
    cat >&2 <<EOF
[ERROR] wasm-bindgen CLI $installed cannot bind modules built with wasm-bindgen $pinned.
Install the matching CLI, replacing the one on PATH:
  cargo install wasm-bindgen-cli --version $pinned --locked
EOF
    exit 1
  fi
}

feature_enabled() {
  local normalized
  normalized="$(printf '%s' "$FEATURES" | tr -d '[:space:]')"
  [[ ",$normalized," == *",$1,"* ]]
}

usage() {
  cat <<USAGE
Usage: ./rebuild-wasm.sh [--features <csv>] [--xmage-fixtures] [--cards-file <path>] [--scryfall-metadata-file <path>] [--frontend-scores-file <path>] [--frontend-cards-dir <path>] [--skip-scryfall-sync]

Examples:
  ./rebuild-wasm.sh
  ./rebuild-wasm.sh --release
  ./rebuild-wasm.sh --skip-scryfall-sync
  ./rebuild-wasm.sh --frontend-scores-file web/ui/public/ironsmith_semantic_scores.json
  ./rebuild-wasm.sh --features wasm,generated-registry --default-features

Notes:
  - A fresh checkout needs nothing but cargo, rustup, and python3: the wasm32-unknown-unknown
    target, the pinned wasm-bindgen CLI, the cargo dependency cache, the Scryfall card list,
    the registry DB, and the frontend card assets are all created on the first run.
  - Cargo builds WASM with the fast-to-compile wasm-release profile; --release uses the
    size-optimized wasm-dist profile (opt-level "z", fat LTO, one codegen unit) instead.
  - The WASM cargo build starts right after the dependency check and runs in the background
    (its lines are prefixed with [wasm]) while the Scryfall sync, card bake, and catalogue
    build run in the foreground. The catalogue is appended to the packaged engine afterwards
    (scripts/inject-wasm-card-catalog.py), so the Rust build never waits for the bake.
  - Native corpus tools use the optimized release profile; the card baker uses the
    artifact-bake profile (see Cargo.toml), and starts building early ([baker] lines) when the
    card assets were baked by a different compiler.
  - Development builds run wasm-opt -O1 on the engine so source compilation fits browser worker stacks.
  - --release optimizes all three modules at IRONSMITH_WASM_OPT_LEVEL.
  - Scryfall Default Cards are downloaded to $DEFAULT_CARDS_FILE when Scryfall publishes a newer bulk-data updated_at.
    Paper cards legal in a supported format are kept, plus unreleased paper cards Scryfall already previews
    (marked "ironsmith_unreleased"; lobbies can opt into them with "Allow unreleased cards").
  - The lobby format catalog (web/ui/src/lib/relay/format-catalog.generated.json) is rebuilt when cards.json changed.
  - Registry DB rows are inserted for new cards and rewritten when a card's compile-relevant text (oracle text, type line, P/T, ...) changed in cards.json; changed cards are recompiled. Rows are never pruned during this rebuild preflight.
  - Cards without compilation status rows are compiled before frontend assets are generated.
  - Canonical card data and per-card semantic scores are loaded from the registry SQLite DB (default: $DEFAULT_DB_PATH).
  - Frontend cache file defaults to $DEFAULT_FRONTEND_SCORES_FILE and stores only compact threshold stats.
  - Frontend card assets default to $DEFAULT_FRONTEND_CARDS_DIR and are copied by Vite into dist/cards/.
  - Frontend JSON assets are skipped when their checksum manifest matches the registry DB and generator inputs.
  - Default features are "wasm-lean" with crate default features disabled. The full card catalogue is embedded as indexed Brotli chunks in engine_bg.wasm; card definitions, source text, and metadata load locally on demand.
  - The package contains separate engine, compiler, and verifier modules behind one JavaScript facade.
  - --xmage-fixtures writes the test package to target/xmage-wasm-pkg and skips copying it to the web app.
  - Custom-card compilation is always enabled in the engine, including lean builds with default features disabled.
  - IRONSMITH_WASM_OPT_LEVEL selects the shipped optimizer level (-O1, -O2, -Os, or -Oz; default -Oz).
  - Packaging uses a pinned, checksum-verified native Binaryen wasm-opt (see scripts/lib/wasm-opt.sh), downloaded once into the tools cache; IRONSMITH_WASM_OPT overrides the binary.
USAGE
}

write_frontend_cards_cache_manifest() {
  local target="$1"
  python3 - "$ROOT_DIR" "$DB_PATH" "$target" "$ARTIFACT_COMPILER_FINGERPRINT" "$CARDS_FILE" <<'PY'
import hashlib
import json
import sqlite3
import sys
from pathlib import Path

root = Path(sys.argv[1]).resolve()
db_path = Path(sys.argv[2]).resolve()
target = Path(sys.argv[3])
artifact_compiler_fingerprint = sys.argv[4]
cards_file = Path(sys.argv[5])


def file_sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def registry_content_sha256(path: Path) -> str:
    """Digest exactly the rows generate_baked_registry.py reads.

    The DB file itself is tens of gigabytes and its bytes change on every sync
    (status history, page reuse) even when no card does, so hashing the file
    made this cache miss on every run.
    """
    digest = hashlib.sha256()
    conn = sqlite3.connect(f"file:{path}?mode=ro", uri=True)
    try:
        queries = (
            "SELECT card_name, raw_card_json FROM registry_card ORDER BY card_name",
            """
            SELECT card_name, similarity_score
            FROM latest_card_compilation
            WHERE parse_status = 'strict_compiled'
              AND parse_error IS NULL
              AND has_unimplemented = 0
              AND normalized_oracle_text IS NOT NULL
              AND compiled_text IS NOT NULL
            ORDER BY card_name
            """,
        )
        for query in queries:
            digest.update(b"\x00query")
            for row in conn.execute(query):
                digest.update(json.dumps(row, separators=(",", ":")).encode("utf-8"))
                digest.update(b"\n")
    finally:
        conn.close()
    return digest.hexdigest()


inputs = [
    ("rebuild-wasm.sh", root / "rebuild-wasm.sh"),
    ("scripts/generate_baked_registry.py", root / "scripts" / "generate_baked_registry.py"),
    ("scripts/stream_scryfall_blocks.py", root / "scripts" / "stream_scryfall_blocks.py"),
    ("dungeon-sources", root / "crates" / "ironsmith-card-source" / "data" / "dungeons.json"),
    ("artifact-baker", root / "crates" / "ironsmith-artifact-baker" / "src" / "main.rs"),
    ("artifact-compiler-fingerprint", root / "scripts" / "artifact_compiler_fingerprint.py"),
]

payload = {
    "schemaVersion": 2,
    "artifactCompilerFingerprint": artifact_compiler_fingerprint,
    "inputs": [
        {
            "label": label,
            "path": str(path.relative_to(root) if path.is_relative_to(root) else path),
            "sha256": file_sha256(path),
        }
        for label, path in inputs
    ]
    + [
        {
            "label": "registry-db-content",
            "path": str(db_path.relative_to(root) if db_path.is_relative_to(root) else db_path),
            "sha256": registry_content_sha256(db_path),
        }
    ],
}
if cards_file.is_file():
    sys.path.insert(0, str(root / "scripts"))
    from generate_baked_registry import current_print_names

    names = sorted((printing, sorted(names)) for printing, names in current_print_names(cards_file).items())
    payload["printNamesChecksum"] = hashlib.sha256(json.dumps(names).encode("utf-8")).hexdigest()
checksum_payload = json.dumps(payload, sort_keys=True, separators=(",", ":")).encode("utf-8")
payload["checksum"] = hashlib.sha256(checksum_payload).hexdigest()
target.write_text(json.dumps(payload, sort_keys=True, separators=(",", ":")), encoding="utf-8")
PY
}

frontend_cards_cache_matches() {
  local expected_manifest="$1"
  local existing_manifest="$2"
  local cards_dir="$3"
  local scores_file="$4"
  python3 - "$expected_manifest" "$existing_manifest" "$cards_dir" "$scores_file" <<'PY'
import json
import sys
from pathlib import Path

expected_path = Path(sys.argv[1])
existing_path = Path(sys.argv[2])
cards_dir = Path(sys.argv[3])
scores_file = Path(sys.argv[4])

try:
    expected = json.loads(expected_path.read_text(encoding="utf-8"))
    existing = json.loads(existing_path.read_text(encoding="utf-8"))
except (FileNotFoundError, json.JSONDecodeError):
    sys.exit(1)

if expected.get("checksum") != existing.get("checksum"):
    sys.exit(1)

index_path = cards_dir / "index.json"
if not index_path.is_file():
    sys.exit(1)
if not scores_file.is_file():
    sys.exit(1)

try:
    index = json.loads(index_path.read_text(encoding="utf-8"))
except (OSError, json.JSONDecodeError):
    sys.exit(1)

cards = index.get("cards")
if not isinstance(cards, list):
    sys.exit(1)

expected_route_count = index.get("routeCount")
if not isinstance(expected_route_count, int) or expected_route_count < 0:
    sys.exit(1)

route_files = [
    path
    for path in cards_dir.glob("*.json")
    if path.name != "index.json"
]

reserved_manifest_routes = {"index"}
reserved_route_count = sum(
    1
    for card in cards
    if isinstance(card, dict)
    and str(card.get("route") or "").strip() in reserved_manifest_routes
)
if len(route_files) != expected_route_count - reserved_route_count:
    sys.exit(1)

for card in cards:
    if not isinstance(card, dict):
        sys.exit(1)
    route = str(card.get("route") or "").strip()
    if not route:
        sys.exit(1)
    if route in reserved_manifest_routes:
        continue
    if not (cards_dir / f"{route}.json").is_file():
        sys.exit(1)

sys.exit(0)
PY
}

report_frontend_card_coverage() {
  python3 - "$DB_PATH" "$FRONTEND_CARDS_DIR" <<'PY'
import json
import sqlite3
import sys
from pathlib import Path

db_path = Path(sys.argv[1])
cards_dir = Path(sys.argv[2])
index_path = cards_dir / "index.json"

if not index_path.is_file():
    sys.exit(f"[ERROR] no frontend card index was written: {index_path}")

try:
    index = json.loads(index_path.read_text(encoding="utf-8"))
except (OSError, json.JSONDecodeError) as error:
    sys.exit(f"[ERROR] unreadable frontend card index {index_path}: {error}")

cards = index.get("cards")
if not isinstance(cards, list) or not cards:
    sys.exit(f"[ERROR] frontend card index holds no cards: {index_path}")

# "index" is the manifest's own route, so a card that slugs to it has no file.
reserved_routes = {"index"}
missing = [
    route
    for route in (str(card.get("route") or "").strip() for card in cards)
    if route not in reserved_routes and not (cards_dir / f"{route}.json").is_file()
]
if missing:
    shown = ", ".join(missing[:5])
    sys.exit(
        f"[ERROR] {len(missing)} card(s) in {index_path} have no compiled asset: {shown}"
    )

conn = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
try:
    registered = conn.execute("SELECT COUNT(*) FROM registry_card").fetchone()[0]
finally:
    conn.close()

scored = index.get("scoredCount")
scored_note = f", {scored} scored" if isinstance(scored, int) else ""
filtered = max(0, registered - len(cards))
print(
    f"[INFO] playable card assets: {len(cards)} of {registered} registered cards"
    f" ({filtered} filtered as non-playable{scored_note})"
)
PY
}

# Run work that does not gate the browser build at utility QoS. On Apple
# silicon the scheduler then prefers the efficiency cores for it, so the
# browser build's single-threaded engine compile and LTO links keep the
# performance cores. (Background QoS would starve it outright under load.)
off_critical_path() {
  if [[ "$(uname -s)" == "Darwin" ]] && command -v taskpolicy >/dev/null 2>&1; then
    taskpolicy -c utility "$@"
  else
    "$@"
  fi
}

scryfall_sync_enabled() {
  case "$SYNC_SCRYFALL_CARDS" in
    1|true|TRUE|yes|YES|on|ON)
      return 0
      ;;
    *)
      return 1
      ;;
  esac
}

count_lines() {
  local path="$1"
  python3 - "$path" <<'PY'
import sys
from pathlib import Path

path = Path(sys.argv[1])
try:
    print(sum(1 for line in path.read_text(encoding="utf-8").splitlines() if line.strip()))
except FileNotFoundError:
    print(0)
PY
}

write_registry_cards_missing_status_rows() {
  local target="$1"
  python3 - "$DB_PATH" "$target" <<'PY'
import sqlite3
import sys
from pathlib import Path

db_path = Path(sys.argv[1])
target = Path(sys.argv[2])

conn = sqlite3.connect(db_path)
try:
    names = [
        row[0]
        for row in conn.execute(
            """
            SELECT registry.card_name
            FROM registry_card registry
            LEFT JOIN latest_card_compilation latest
              ON latest.card_name = registry.card_name
            WHERE latest.card_name IS NULL
            ORDER BY registry.card_name COLLATE NOCASE ASC
            """
        )
    ]
finally:
    conn.close()

target.write_text("".join(f"{name}\n" for name in names), encoding="utf-8")
PY
}

# The lobby's card-legality catalog (and its unreleased-card flags) is derived
# from cards.json; rebuild it whenever cards.json changed since the last build.
refresh_lobby_format_catalog() {
  local catalog="$ROOT_DIR/web/ui/src/lib/relay/format-catalog.generated.json"
  if ! command -v node >/dev/null 2>&1; then
    echo "[WARN] node not found; lobby format catalog not refreshed: $catalog"
    return 0
  fi
  if python3 - "$CARDS_FILE" "$catalog" <<'PY'
import hashlib
import json
import sys
from pathlib import Path

cards, catalog = Path(sys.argv[1]), Path(sys.argv[2])
try:
    recorded = json.loads(catalog.read_text(encoding="utf-8")).get("sha256")
except (OSError, json.JSONDecodeError):
    sys.exit(1)
sys.exit(0 if recorded == hashlib.sha256(cards.read_bytes()).hexdigest() else 1)
PY
  then
    echo "[INFO] lobby format catalog already matches $CARDS_FILE"
    return 0
  fi
  echo "[INFO] rebuilding lobby format catalog from $CARDS_FILE..."
  (cd "$ROOT_DIR/web/ui" && IRONSMITH_CARDS_FILE="$CARDS_FILE" node scripts/build-format-catalog.mjs)
}

sync_scryfall_cards_for_rebuild() {
  local download_status_file
  local inserted_names_file
  local missing_status_names_file
  local download_status
  local inserted_count
  local missing_status_count

  if ! scryfall_sync_enabled; then
    echo "[INFO] skipped Scryfall card sync by request"
    return 0
  fi

  if [[ ! -f "$DB_PATH" ]]; then
    cat <<EOF
[INFO] no registry DB yet: $DB_PATH
[INFO] this first run downloads the Scryfall card list, registers every supported
[INFO] card, and compiles a snapshot for each one. Expect it to take a while; later
[INFO] runs only pick up new cards and cards whose oracle text changed.
EOF
  fi

  download_status_file="$(mktemp "$ROOT_DIR/target/scryfall-download-status.XXXXXX")"
  inserted_names_file="$(mktemp "$ROOT_DIR/target/scryfall-inserted-card-names.XXXXXX")"
  changed_names_file="$(mktemp "$ROOT_DIR/target/scryfall-changed-card-names.XXXXXX")"
  missing_status_names_file="$(mktemp "$ROOT_DIR/target/registry-cards-missing-status.XXXXXX")"

  echo "[INFO] checking Scryfall Default Cards freshness..."
  python3 "$ROOT_DIR/scripts/download_scryfall_cards.py" \
    --out "$CARDS_FILE" \
    --metadata-out "$SCRYFALL_METADATA_FILE" \
    --status-out "$download_status_file"

  download_status="unknown"
  if [[ -s "$download_status_file" ]]; then
    IFS= read -r download_status < "$download_status_file"
  fi
  case "$download_status" in
    downloaded)
      echo "[INFO] downloaded latest Scryfall card list: $CARDS_FILE"
      ;;
    skipped)
      echo "[INFO] Scryfall card list already current: $CARDS_FILE"
      ;;
    *)
      echo "[INFO] Scryfall card list status: $download_status"
      ;;
  esac

  echo "[INFO] syncing registry DB with new cards and oracle text changes from $CARDS_FILE..."
  off_critical_path cargo run --release -p ironsmith-registry-sync --bin sync_registry_db -- \
    --cards "$CARDS_FILE" \
    --db-path "$DB_PATH" \
    --text-changes-only \
    --inserted-names-out "$inserted_names_file" \
    --changed-names-out "$changed_names_file"

  inserted_count="$(count_lines "$inserted_names_file")"
  changed_count="$(count_lines "$changed_names_file")"
  updated_count=$((changed_count - inserted_count))
  if [[ "$inserted_count" -gt 0 ]]; then
    echo "[INFO] registered $inserted_count new card(s) in the DB"
  else
    echo "[INFO] no new registry cards found"
  fi
  if [[ "$updated_count" -gt 0 ]]; then
    echo "[INFO] updated oracle text for $updated_count existing card(s) from $CARDS_FILE"
  fi

  # Cards whose registry text changed keep their old status rows, so they need
  # recompiling alongside any card that never had a status row.
  write_registry_cards_missing_status_rows "$missing_status_names_file"
  cat "$changed_names_file" >> "$missing_status_names_file"
  sort -u -o "$missing_status_names_file" "$missing_status_names_file"
  missing_status_count="$(count_lines "$missing_status_names_file")"
  if [[ "$missing_status_count" -gt 0 ]]; then
    echo "[INFO] compiling semantic snapshots for $missing_status_count new, changed, or unscored card(s)..."
    cargo run --release -p ironsmith-tools --bin sync_card_status_db -- \
      --db-path "$DB_PATH" \
      --names-file "$missing_status_names_file"
  else
    echo "[INFO] all registry cards already have current compilation status rows"
  fi

  rm -f "$download_status_file" "$inserted_names_file" "$changed_names_file" "$missing_status_names_file"
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --features)
      [[ $# -ge 2 ]] || { echo "missing value for --features" >&2; exit 1; }
      FEATURES="$2"
      shift 2
      ;;
    --xmage-fixtures)
      XMAGE_FIXTURES=1
      shift
      ;;
    --dev)
      OPTIMIZE_WASM=0
      WASM_CARGO_PROFILE="wasm-release"
      shift
      ;;
    --release)
      OPTIMIZE_WASM=1
      WASM_CARGO_PROFILE="wasm-dist"
      shift
      ;;
    --cards-file)
      [[ $# -ge 2 ]] || { echo "missing value for --cards-file" >&2; exit 1; }
      CARDS_FILE="$2"
      if [[ "$SCRYFALL_METADATA_FILE_SET" -eq 0 ]]; then
        SCRYFALL_METADATA_FILE="${CARDS_FILE}.scryfall-bulk-data.json"
      fi
      shift 2
      ;;
    --scryfall-metadata-file)
      [[ $# -ge 2 ]] || { echo "missing value for --scryfall-metadata-file" >&2; exit 1; }
      SCRYFALL_METADATA_FILE="$2"
      SCRYFALL_METADATA_FILE_SET=1
      shift 2
      ;;
    --frontend-scores-file)
      [[ $# -ge 2 ]] || { echo "missing value for --frontend-scores-file" >&2; exit 1; }
      FRONTEND_SCORES_FILE="$2"
      shift 2
      ;;
    --frontend-cards-dir)
      [[ $# -ge 2 ]] || { echo "missing value for --frontend-cards-dir" >&2; exit 1; }
      FRONTEND_CARDS_DIR="$2"
      shift 2
      ;;
    --default-features)
      NO_DEFAULT_FEATURES=0
      shift
      ;;
    --no-default-features)
      NO_DEFAULT_FEATURES=1
      shift
      ;;
    --skip-scryfall-sync)
      SYNC_SCRYFALL_CARDS=0
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "unknown argument: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

if [[ "$XMAGE_FIXTURES" -eq 1 ]]; then
  FEATURES="${FEATURES:+$FEATURES,}xmage-fixtures"
  PKG_DIR="$ROOT_DIR/target/xmage-wasm-pkg"
fi

case "$WASM_OPT_LEVEL" in
  -O1|-O2|-Os|-Oz) ;;
  *) echo "IRONSMITH_WASM_OPT_LEVEL must be -O1, -O2, -Os, or -Oz" >&2; exit 1 ;;
esac

report_wasm_build_settings() {
  if feature_enabled "generated-registry"; then
    export IRONSMITH_REGISTRY_DB_PATH="$DB_PATH"
    echo "[INFO] registry DB source: $IRONSMITH_REGISTRY_DB_PATH"
  else
    echo "[INFO] generated Rust registry disabled; the packaged engine embeds the compressed card catalogue and loads definitions on demand"
  fi
  echo "[INFO] wasm build profile: $WASM_CARGO_PROFILE"
  if [[ "$NO_DEFAULT_FEATURES" -eq 1 ]]; then
    echo "[INFO] cargo default features: disabled"
  else
    echo "[INFO] cargo default features: enabled"
  fi
  if [[ "$OPTIMIZE_WASM" -eq 1 ]]; then
    echo "[INFO] wasm-opt: enabled"
  else
    echo "[INFO] wasm-opt: engine-only -O1 (browser worker stack safety)"
  fi
}

load_wasm_opt_library() {
  local library="$ROOT_DIR/scripts/lib/wasm-opt.sh"
  if [[ ! -f "$library" ]]; then
    cat >&2 <<EOF
[ERROR] missing optimizer helper: $library
Drop --release to package the unoptimized WASM, or point IRONSMITH_WASM_OPT at a
Binaryen wasm-opt and restore the helper from the repository.
EOF
    return 1
  fi
  # shellcheck source=scripts/lib/wasm-opt.sh
  source "$library"
}

start_wasm_cargo_build() {
  local engine_features
  local cargo_args
  local cargo_packages

  engine_features="$(printf '%s' "$FEATURES" | sed 's/[[:space:]]//g; s/,/,ironsmith-engine-wasm\//g; s/^/ironsmith-engine-wasm\//')"
  cargo_packages=(
    -p ironsmith-engine-wasm
    -p ironsmith-compiler-wasm
    -p ironsmith-verifier-wasm
  )
  cargo_args=(
    build
    "${cargo_packages[@]}"
    --target wasm32-unknown-unknown
    --profile "$WASM_CARGO_PROFILE"
  )
  if [[ "$NO_DEFAULT_FEATURES" -eq 1 ]]; then
    cargo_args+=(--no-default-features)
  fi
  cargo_args+=(--features "$engine_features")
  # The browser build is independent of the card bake (the catalogue is
  # injected after linking), so it runs alongside the native preflight, bake,
  # and catalogue steps. Its output is prefixed to tell the two streams apart.
  (
    cargo "${cargo_args[@]}" 2>&1 | awk '{ print "[wasm] " $0; fflush() }'
  ) &
  WASM_BUILD_PID="$!"
  # The browser build is the long pole: its critical path is one engine crate
  # and one fat-LTO link, each single-threaded. Everything this script starts
  # from here on (sync, bake, catalogue) runs at a lower priority so it fills
  # the remaining cores instead of stalling that path.
  renice -n 10 -p "$$" >/dev/null 2>&1 || true
}

wait_wasm_cargo_build() {
  local pid="$WASM_BUILD_PID"
  WASM_BUILD_PID=""
  if ! wait "$pid"; then
    echo "[ERROR] browser cargo build failed (see the [wasm] lines above)" >&2
    exit 1
  fi
}

# The fingerprint the current card assets were baked with, or nothing.
recorded_artifact_compiler_fingerprint() {
  python3 - "$FRONTEND_CARDS_DIR/$FRONTEND_CARDS_CACHE_MANIFEST_NAME" <<'PY'
import json
import sys

try:
    with open(sys.argv[1], encoding="utf-8") as handle:
        print(json.load(handle).get("artifactCompilerFingerprint", ""))
except (OSError, ValueError, AttributeError):
    print("")
PY
}

# The baker (and the catalogue tool the next step needs) compile in the
# background, overlapping the Scryfall sync and the registry snapshot export.
start_artifact_baker_build() {
  (
    (
      IRONSMITH_ARTIFACT_COMPILER_FINGERPRINT="$ARTIFACT_COMPILER_FINGERPRINT" \
        cargo build --profile artifact-bake -p ironsmith-artifact-baker --bin bake_card_artifacts
      cargo build --release -p ironsmith-card-catalog --features build --bin build_card_catalog
    ) 2>&1 | awk '{ print "[baker] " $0; fflush() }'
  ) &
  BAKER_BUILD_PID="$!"
}

finish_artifact_baker_build() {
  local pid="$BAKER_BUILD_PID"
  BAKER_BUILD_PID=""
  if [[ -z "$pid" ]]; then
    IRONSMITH_ARTIFACT_COMPILER_FINGERPRINT="$ARTIFACT_COMPILER_FINGERPRINT" \
      cargo build --profile artifact-bake -p ironsmith-artifact-baker --bin bake_card_artifacts
  elif ! wait "$pid"; then
    echo "[ERROR] artifact baker build failed (see the [baker] lines above)" >&2
    exit 1
  fi
}

stop_background_builds() {
  local pid
  for pid in "$WASM_BUILD_PID" "$BAKER_BUILD_PID"; do
    if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then
      pkill -TERM -P "$pid" 2>/dev/null || true
      kill "$pid" 2>/dev/null || true
    fi
  done
}

bind_split_wasm() {
  local input="$1" name="$2" wasm_opt="$3" diagnostics
  local args=(--target web --out-dir "$PKG_DIR" --out-name "$name")
  if diagnostics="$(wasm-bindgen "$input" "${args[@]}" 2>&1)"; then
    if [[ -n "$diagnostics" ]]; then printf '%s\n' "$diagnostics" >&2; fi
    return 0
  fi
  if [[ "$diagnostics" != *"too many locals"* ]]; then
    printf '%s\n' "$diagnostics" >&2
    return 1
  fi

  # Unoptimized generated deserializers can exceed wasm-bindgen's per-function
  # local limit. Remove redundant locals before binding, keeping the Cargo output
  # intact and leaving the usual post-bindgen optimization in place.
  echo "[INFO] simplifying excess locals in $name before retrying wasm-bindgen"
  local reduced="$PKG_DIR/.$name.reduced.wasm"
  "$wasm_opt" --strip-dwarf --simplify-locals --vacuum --reorder-locals "$input" -o "$reduced" || return 1
  wasm-bindgen "$reduced" "${args[@]}" || return 1
  rm -f -- "$reduced"
}

package_split_wasm() {
  local wasm_opt
  local raw_wasm_files
  local artifact_names
  local generated_wasm
  local artifact
  local artifact_name
  local index
  local engine_opt_pid
  local compiler_opt_pid
  local verifier_opt_pid

  raw_wasm_files=(
    "$ROOT_DIR/target/wasm32-unknown-unknown/$WASM_CARGO_PROFILE/ironsmith_engine_wasm.wasm"
    "$ROOT_DIR/target/wasm32-unknown-unknown/$WASM_CARGO_PROFILE/ironsmith_compiler_wasm.wasm"
    "$ROOT_DIR/target/wasm32-unknown-unknown/$WASM_CARGO_PROFILE/ironsmith_verifier_wasm.wasm"
  )
  artifact_names=(engine compiler verifier)
  for artifact in "${raw_wasm_files[@]}"; do
    [[ -f "$artifact" ]] || { echo "[ERROR] missing split wasm artifact: $artifact" >&2; return 1; }
  done

  load_wasm_opt_library || return 1
  wasm_opt="$(resolve_wasm_opt)" || {
    echo "[ERROR] browser packaging requires the pinned Binaryen $IRONSMITH_BINARYEN_VERSION wasm-opt (or IRONSMITH_WASM_OPT)" >&2
    return 1
  }
  if ! wasm_opt_matches_pin "$wasm_opt"; then
    echo "[WARN] wasm-opt override reports '$("$wasm_opt" --version 2>/dev/null)'; the pinned optimizer is Binaryen $IRONSMITH_BINARYEN_VERSION" >&2
  fi

  rm -rf -- "$PKG_DIR"
  mkdir -p "$PKG_DIR"
  for ((index = 0; index < ${#raw_wasm_files[@]}; index += 1)); do
    bind_split_wasm "${raw_wasm_files[$index]}" "${artifact_names[$index]}" "$wasm_opt" || return 1
  done

  generated_wasm=()
  for artifact_name in "${artifact_names[@]}"; do
    generated_wasm+=("$PKG_DIR/${artifact_name}_bg.wasm")
  done

  if [[ "$OPTIMIZE_WASM" -eq 1 ]]; then
    echo "[INFO] optimizing split artifacts with $("$wasm_opt" --version) at $WASM_OPT_LEVEL and at most two wasm-opt processes"
    "$wasm_opt" "$WASM_OPT_LEVEL" "${generated_wasm[0]}" -o "${generated_wasm[0]}.optimized" &
    engine_opt_pid="$!"
    "$wasm_opt" "$WASM_OPT_LEVEL" "${generated_wasm[1]}" -o "${generated_wasm[1]}.optimized" &
    compiler_opt_pid="$!"
    wait "$compiler_opt_pid"
    "$wasm_opt" "$WASM_OPT_LEVEL" "${generated_wasm[2]}" -o "${generated_wasm[2]}.optimized" &
    verifier_opt_pid="$!"
    wait "$engine_opt_pid"
    wait "$verifier_opt_pid"
    for artifact in "${generated_wasm[@]}"; do
      mv -f "$artifact.optimized" "$artifact"
    done
  else
    # LLVM opt-level 0 leaves the recursive source parser too deep for browser
    # worker stacks (e.g. Endurance after rejecting a stale baked artifact).
    # A trap strands the wasm-bindgen mutable borrow and poisons every later
    # engine call. Keep fast Cargo builds, but never ship that raw engine.
    echo "[INFO] optimizing development engine at -O1 for browser worker stack safety"
    "$wasm_opt" -O1 "${generated_wasm[0]}" -o "${generated_wasm[0]}.optimized"
    mv -f "${generated_wasm[0]}.optimized" "${generated_wasm[0]}"
  fi

  python3 "$ROOT_DIR/scripts/inject-wasm-card-catalog.py" "${generated_wasm[0]}" "$EMBEDDED_CARD_CATALOG"

  cp -f "$ROOT_DIR/npm/ironsmith-wasm/split-facade.js" "$PKG_DIR/ironsmith.js"
  cp -f "$ROOT_DIR/npm/ironsmith-wasm/split-facade.d.ts" "$PKG_DIR/ironsmith.d.ts"
  node "$ROOT_DIR/scripts/prepare-exact-build-snapshots.mjs" "$PKG_DIR"
  cp -f "$ROOT_DIR/npm/ironsmith-wasm/package.template.json" "$PKG_DIR/package.json"
  if [[ -f "$ROOT_DIR/npm/ironsmith-wasm/README.md" ]]; then
    cp -f "$ROOT_DIR/npm/ironsmith-wasm/README.md" "$PKG_DIR/README.md"
  fi
}

cd "$ROOT_DIR"
require_cmd cargo
require_cmd python3
ensure_wasm_target
ensure_wasm_bindgen_cli

mkdir -p "$ROOT_DIR/target"
ensure_cargo_dependencies_available
WASM_BUILD_PID=""
BAKER_BUILD_PID=""
trap stop_background_builds EXIT
# A generated registry is compiled from the DB, so that build waits for the sync.
if ! feature_enabled "generated-registry"; then
  report_wasm_build_settings
  start_wasm_cargo_build
fi
ARTIFACT_COMPILER_FINGERPRINT="$(python3 "$ROOT_DIR/scripts/artifact_compiler_fingerprint.py")"
# Card assets baked by another compiler are always rebaked, so start the baker
# now. (A registry change alone is only known after the sync; that case builds
# the baker when the bake starts.)
if [[ "$(recorded_artifact_compiler_fingerprint)" != "$ARTIFACT_COMPILER_FINGERPRINT" ]]; then
  echo "[INFO] artifact compiler changed since the last card bake; building the baker in the background"
  start_artifact_baker_build
fi
sync_scryfall_cards_for_rebuild
refresh_lobby_format_catalog
if feature_enabled "generated-registry"; then
  report_wasm_build_settings
  start_wasm_cargo_build
fi

if [[ ! -f "$DB_PATH" ]]; then
  cat >&2 <<EOF
[ERROR] registry DB not found: $DB_PATH

A fresh checkout builds this DB in the Scryfall preflight, so drop --skip-scryfall-sync
to let this script create it. To build it by hand instead:
  cargo run --release -p ironsmith-registry-sync --bin sync_registry_db -- --cards cards.json --db-path "$DB_PATH"
EOF
  exit 1
fi

FRONTEND_CARDS_CACHE_MANIFEST="$FRONTEND_CARDS_DIR/$FRONTEND_CARDS_CACHE_MANIFEST_NAME"
PENDING_FRONTEND_CARDS_CACHE_MANIFEST="$(mktemp "$ROOT_DIR/target/frontend-card-assets-cache.json.XXXXXX")"
write_frontend_cards_cache_manifest "$PENDING_FRONTEND_CARDS_CACHE_MANIFEST"

FRONTEND_JSON_CACHE_CURRENT=0
if frontend_cards_cache_matches \
  "$PENDING_FRONTEND_CARDS_CACHE_MANIFEST" \
  "$FRONTEND_CARDS_CACHE_MANIFEST" \
  "$FRONTEND_CARDS_DIR" \
  "$FRONTEND_SCORES_FILE"; then
  FRONTEND_JSON_CACHE_CURRENT=1
fi

if [[ "$FRONTEND_JSON_CACHE_CURRENT" -eq 1 ]]; then
  rm -f "$PENDING_FRONTEND_CARDS_CACHE_MANIFEST"
  echo "[INFO] skipped frontend JSON assets; checksum cache is current: $FRONTEND_CARDS_DIR"
else
  echo "[INFO] using latest strict card compilation snapshots from DB..."

  mkdir -p "$(dirname "$FRONTEND_SCORES_FILE")"
  python3 - "$DB_PATH" "$FRONTEND_SCORES_FILE" <<'PY'
import json
import sqlite3
import sys
from pathlib import Path

db_path = Path(sys.argv[1])
target = Path(sys.argv[2])

conn = sqlite3.connect(db_path)
try:
    rows = conn.execute(
        """
        SELECT card_name, similarity_score
        FROM latest_card_compilation
        WHERE parse_status = 'strict_compiled'
          AND parse_error IS NULL
          AND has_unimplemented = 0
          AND normalized_oracle_text IS NOT NULL
          AND compiled_text IS NOT NULL
        """
    )
    scores_by_name = {}
    for raw_name, raw_score in rows:
        name = str(raw_name).strip().lower()
        if not name:
            continue
        score = max(0.0, min(1.0, float(raw_score)))
        previous = scores_by_name.get(name)
        if previous is None or score > previous:
            scores_by_name[name] = score
finally:
    conn.close()

threshold_counts = [0] * 100
for score in scores_by_name.values():
    for idx in range(100):
        threshold = (idx + 1) / 100.0
        if score >= threshold:
            threshold_counts[idx] += 1

summary = {
    "scoredCount": len(scores_by_name),
    "thresholdCounts": threshold_counts,
}

target.write_text(json.dumps(summary, separators=(",", ":")), encoding="utf-8")
PY
  echo "[INFO] synced semantic threshold cache for frontend: $FRONTEND_SCORES_FILE"

  current_bulk_args=()
  if [[ -f "$CARDS_FILE" ]]; then
    current_bulk_args=(--cards "$CARDS_FILE")
  fi
  python3 "$ROOT_DIR/scripts/generate_baked_registry.py" \
    ${current_bulk_args[@]+"${current_bulk_args[@]}"} \
    --db-path "$DB_PATH" \
    --out "$ROOT_DIR/target/generated_registry_for_frontend_assets.rs" \
    --frontend-cards-dir "$FRONTEND_CARDS_DIR"
  finish_artifact_baker_build
  "$ROOT_DIR/target/artifact-bake/bake_card_artifacts" --cards-dir "$FRONTEND_CARDS_DIR"
  mkdir -p "$FRONTEND_CARDS_DIR"
  mv -f "$PENDING_FRONTEND_CARDS_CACHE_MANIFEST" "$FRONTEND_CARDS_CACHE_MANIFEST"
  echo "[INFO] synced frontend card compilation assets: $FRONTEND_CARDS_DIR"
fi

report_frontend_card_coverage

# Shipped builds pack the embedded catalogue at Brotli's densest quality; decoding
# costs the same, only the (cached) encode is slower than the iterative default.
if [[ "$OPTIMIZE_WASM" -eq 1 ]]; then
  EMBEDDED_CARD_CATALOG="$ROOT_DIR/target/embedded-card-catalog-dist.bin"
  CATALOG_QUALITY=11
else
  EMBEDDED_CARD_CATALOG="$ROOT_DIR/target/embedded-card-catalog.bin"
  CATALOG_QUALITY=9
fi
if [[ -n "$BAKER_BUILD_PID" ]]; then
  finish_artifact_baker_build
fi
# Without a bake the catalogue finishes long before the browser build; after one
# it can be the last step, so it keeps normal scheduling.
catalog_runner=()
if [[ "$FRONTEND_JSON_CACHE_CURRENT" -eq 1 ]]; then
  catalog_runner=(off_critical_path)
fi
${catalog_runner[@]+"${catalog_runner[@]}"} cargo run --release -p ironsmith-card-catalog --features build --bin build_card_catalog -- \
  --cards-dir "$FRONTEND_CARDS_DIR" --output "$EMBEDDED_CARD_CATALOG" --quality "$CATALOG_QUALITY"

wait_wasm_cargo_build
package_split_wasm

if [[ "$XMAGE_FIXTURES" -eq 1 ]]; then
  echo "[INFO] XMage test WASM package: $PKG_DIR"
  return
fi

rm -rf -- "$DEMO_PKG_DIR"
mkdir -p "$DEMO_PKG_DIR"
cp -Rf "$PKG_DIR/." "$DEMO_PKG_DIR/"

cat <<EOF
[INFO] wasm package: $PKG_DIR (copied to $DEMO_PKG_DIR for the web app)
[INFO] run the app with:
[INFO]   cd web/ui && pnpm install && pnpm dev
EOF

}

# Parse the exit together with the call; never resume reading an edited script.
rebuild_wasm_main "$@"; exit "$?"
