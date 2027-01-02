use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::error::Error;
use std::fmt;
use std::fs;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::time::Duration;

use csv::StringRecord;
pub use ironsmith_card_source::{build_parse_input, default_cards_path, normalize_lookup_name};
use ironsmith_card_source::{
    RegistryCardInput, face_metadata_lines, get_first_face, registry_card_name,
    strip_parenthetical_text, value_to_string,
};
use reqwest::blocking::Client;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde_json::Value;
use sha2::{Digest, Sha256};

use ironsmith::card::LinkedFaceLayout;
use ironsmith::cards::{
    CardDefinition, generated_definition_has_unimplemented_content,
    generated_definition_unsupported_mechanics_message,
};
use ironsmith::compiled_text::compiled_text_lines;
use ironsmith::ids::CardId;
use ironsmith::semantic_compare::{compare_card_semantics_scored, report_embedding_config};
use ironsmith_compiler::{
    CardDefinitionBuilder as CompilerCardDefinitionBuilder, parse_loss, parse_trace,
};

pub const DEFAULT_DB_PATH: &str = "reports/engine-status.sqlite3";
pub const SCRYFALL_TAGGER_TAGS_URL: &str = "https://scryfall.com/docs/tagger-tags";
pub const TAGGER_BASE_URL: &str = "https://tagger.scryfall.com";
const DB_SCHEMA_VERSION: i64 = 12;
const FIXED_SNAPSHOT_CARD_ID: u32 = 1;
const TAGGER_FETCH_ORACLE_CARD_TAG_QUERY: &str = r#"
query FetchOracleCardTagPage($slug: String!, $type: TagType!, $page: Int) {
  tagBySlug(slug: $slug, type: $type) {
    slug
    taggings(page: $page) {
      page
      perPage
      total
      results {
        subjectName
        card {
          name
        }
      }
    }
  }
}
"#;

fn read_sqlite_count(row: &rusqlite::Row<'_>) -> rusqlite::Result<usize> {
    let count = row.get::<_, i64>(0)?;
    usize::try_from(count).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Integer, Box::new(err))
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardPayload {
    pub name: String,
    pub parse_name: Option<String>,
    pub oracle_text: String,
    pub raw_oracle_text: String,
    pub metadata_lines: Vec<String>,
    pub parse_input: String,
    pub other_face_name: Option<String>,
    pub linked_face_layout: Option<LinkedFaceLayout>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryCardRecord {
    pub payload: CardPayload,
    pub raw_card_json: String,
    pub mana_cost: Option<String>,
    pub type_line: Option<String>,
    pub power: Option<String>,
    pub toughness: Option<String>,
    pub loyalty: Option<String>,
    pub defense: Option<String>,
    pub layout: Option<String>,
    pub content_hash: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParseStatus {
    StrictCompiled,
    CompiledWithAllowUnsupported,
    ParseFailed,
}

impl ParseStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::StrictCompiled => "strict_compiled",
            Self::CompiledWithAllowUnsupported => "compiled_with_allow_unsupported",
            Self::ParseFailed => "parse_failed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ParseAttempt {
    pub status: ParseStatus,
    pub parse_error: Option<String>,
    pub definition: Option<CardDefinition>,
    pub parse_loss: parse_loss::ParseLossReport,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CompilationSnapshot {
    pub card_name: String,
    pub oracle_text: String,
    pub raw_oracle_text: String,
    pub parse_status: ParseStatus,
    pub parse_error: Option<String>,
    pub normalized_oracle_text: String,
    pub compiled_text: Option<String>,
    pub compiled_card_definition: Option<String>,
    pub oracle_coverage: f32,
    pub compiled_coverage: f32,
    pub similarity_score: f32,
    pub line_delta: isize,
    pub semantic_mismatch: bool,
    pub has_unimplemented: bool,
    pub parse_lossy: bool,
    pub parse_loss_reasons: String,
    pub parse_loss_count: usize,
    pub content_hash: String,
    /// Similarity of the ordinary display rendering (`compiled_text_lines`)
    /// to Oracle, scored exactly like `similarity_score` (which scores the
    /// semantic audit rendering). Derived from hashed fields, so it is kept
    /// out of `content_hash`; `None` when nothing compiled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_similarity_score: Option<f32>,
    /// Similarity of the strict semantic rendering to Oracle: the semantic
    /// audit lines with every presentation-dependent line replaced by
    /// [`PRESENTATION_DEPENDENT_LINE_MARKER`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic_similarity_score: Option<f32>,
    /// Semantic audit lines that changed when the definition's retained
    /// presentation prose was poisoned: lines read from authored text rather
    /// than from the executable model.
    #[serde(default, skip_serializing_if = "is_zero_count")]
    pub presentation_dependent_lines: usize,
    /// See [`display_masks_semantics`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub display_masks_semantics: bool,
}

fn is_zero_count(count: &usize) -> bool {
    *count == 0
}

/// The similarity floor every corpus campaign gates on.
pub const DISPLAY_MASK_DISPLAY_FLOOR: f32 = 0.99;
/// The smallest display-over-semantic gap that counts as masking: the width
/// of the passing band `[0.99, 1.0]`. With the display at or above the floor,
/// a gap this large puts the semantic reading at or below the floor, so the
/// display is what makes the card look passing.
pub const DISPLAY_MASK_MIN_GAP: f32 = 0.01;

/// Replaces a semantic audit line that reads retained presentation prose
/// instead of the executable model. It never resembles Oracle text, so it
/// scores as a mismatch.
pub const PRESENTATION_DEPENDENT_LINE_MARKER: &str = "⟦unverified presentation-dependent line⟧";

/// "Display masks semantics": the display rendering would pass the corpus
/// similarity floor ([`DISPLAY_MASK_DISPLAY_FLOOR`]) while the strict
/// semantic rendering scores at least [`DISPLAY_MASK_MIN_GAP`] lower. Such a
/// card prints correctly while its executable model (or the part of it the
/// audit can read) does not say what the card says.
pub fn display_masks_semantics(display_similarity: f32, semantic_similarity: f32) -> bool {
    // Scores are f32: 1.0 - 0.99 is just under 0.01, so compare with a
    // tolerance far below any meaningful score difference.
    const EPSILON: f32 = 1e-6;
    display_similarity >= DISPLAY_MASK_DISPLAY_FLOOR - EPSILON
        && display_similarity - semantic_similarity >= DISPLAY_MASK_MIN_GAP - EPSILON
}

/// Replace each `audit` line with no unclaimed equal line in `poisoned` (the
/// audit of the same definition with its presentation prose poisoned) by
/// [`PRESENTATION_DEPENDENT_LINE_MARKER`]. Lines are matched as a multiset so
/// a poisoned line that moved still claims at most one original. Returns the
/// strict lines and how many were replaced.
pub fn mark_presentation_dependent_lines(
    audit: &[String],
    poisoned: &[String],
) -> (Vec<String>, usize) {
    let mut unclaimed = BTreeMap::<&str, usize>::new();
    for line in poisoned {
        *unclaimed.entry(line.as_str()).or_default() += 1;
    }
    let mut dependent = 0usize;
    let mut strict = Vec::with_capacity(audit.len());
    for line in audit {
        match unclaimed.get_mut(line.as_str()) {
            Some(count) if *count > 0 => {
                *count -= 1;
                strict.push(line.clone());
            }
            _ => {
                dependent += 1;
                strict.push(PRESENTATION_DEPENDENT_LINE_MARKER.to_string());
            }
        }
    }
    (strict, dependent)
}

/// The semantic audit of `definition` with presentation-dependent lines
/// marked (see [`mark_presentation_dependent_lines`]). A renderer that
/// panics only once retained prose is poisoned depends on that prose, so a
/// panic marks every line.
pub fn presentation_strict_audit_lines(
    definition: &CardDefinition,
    audit: &[String],
) -> (Vec<String>, usize) {
    let poisoned = panic::catch_unwind(AssertUnwindSafe(|| {
        ironsmith::compiled_text::semantic_audit_lines(
            &crate::semantic_audit_probes::poison_presentation_prose(definition),
        )
    }));
    match poisoned {
        Ok(poisoned) => mark_presentation_dependent_lines(audit, &poisoned),
        Err(_) => (
            vec![PRESENTATION_DEPENDENT_LINE_MARKER.to_string(); audit.len()],
            audit.len(),
        ),
    }
}

/// A card whose display rendering masks its semantics, as stored by the
/// corpus sync (`display_masks_semantics = 1`).
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayMaskedCard {
    pub card_name: String,
    pub similarity_score: f32,
    pub display_similarity_score: f32,
    pub semantic_similarity_score: f32,
    pub presentation_dependent_lines: usize,
}

impl DisplayMaskedCard {
    pub fn gap(&self) -> f32 {
        self.display_similarity_score - self.semantic_similarity_score
    }
}

const SEMANTIC_RENDER_COLUMNS: [(&str, &str); 4] = [
    ("display_similarity_score", "REAL"),
    ("semantic_similarity_score", "REAL"),
    ("presentation_dependent_lines", "INTEGER NOT NULL DEFAULT 0"),
    ("display_masks_semantics", "INTEGER NOT NULL DEFAULT 0"),
];

/// Derived scores are refreshed on the stored row even when the snapshot's
/// content hash already exists, so a sync fills them in for rows written
/// before the columns existed without minting a new observation.
const UPDATE_SEMANTIC_RENDER_SCORES_SQL: &str = "UPDATE card_compilation
     SET display_similarity_score = ?2,
         semantic_similarity_score = ?3,
         presentation_dependent_lines = ?4,
         display_masks_semantics = ?5
     WHERE id = ?1";

fn semantic_render_score_params(
    compilation_id: i64,
    snapshot: &CompilationSnapshot,
) -> (i64, Option<f32>, Option<f32>, i64, bool) {
    (
        compilation_id,
        snapshot.display_similarity_score,
        snapshot.semantic_similarity_score,
        snapshot.presentation_dependent_lines as i64,
        snapshot.display_masks_semantics,
    )
}

#[derive(Debug)]
pub struct CardStatusDb {
    conn: Connection,
}

#[derive(Debug, Clone, Copy)]
pub struct TagImportSummary {
    pub tags_replaced: usize,
    pub rows_inserted: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct OracleTagSyncSummary {
    pub tags_replaced: usize,
    pub rows_inserted: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct CardPruneSummary {
    pub distinct_cards_deleted: usize,
    pub compilation_rows_deleted: usize,
    pub tag_rows_deleted: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct CompilationHistoryCleanupSummary {
    pub distinct_cards_retained: usize,
    pub compilation_rows_deleted: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct RegistrySyncSummary {
    pub inserted: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub deleted: usize,
}

#[derive(Debug, Clone)]
pub struct MissingRegistrySyncSummary {
    pub inserted_names: Vec<String>,
    pub unchanged: usize,
}

#[derive(Debug)]
pub struct TagImportRow {
    pub card_name: String,
    pub tag: String,
}

#[derive(Debug)]
pub struct TaggerClient {
    client: Client,
    base_url: String,
    csrf_token: String,
}

#[derive(Debug, Clone)]
pub struct TaggerTagPage {
    pub total: usize,
    pub per_page: usize,
    pub card_names: Vec<String>,
}

impl fmt::Display for ParseStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

pub fn default_db_path() -> PathBuf {
    PathBuf::from(DEFAULT_DB_PATH)
}

pub fn postprocess_oracle_text(text: &str) -> String {
    strip_parenthetical_text(text)
}

fn normalized_oracle_source_lines(text: &str) -> Vec<String> {
    strip_parenthetical_text(text)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(normalize_canonical_oracle_line)
        .collect()
}

/// Canonical oracle lines with reminder text preserved — semantic scoring
/// needs the parentheticals so keyword expansions can match reminder clauses.
fn scoring_oracle_source_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(normalize_canonical_oracle_line)
        .collect()
}

fn normalize_compound_activation_frequency(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    let Some(activate_start) = lower.find("activate only ") else {
        return line.to_string();
    };
    let compound_marker = " and only ";
    let Some(relative_split) = lower[activate_start..].rfind(compound_marker) else {
        return line.to_string();
    };
    let split = activate_start + relative_split;
    let frequency_tail = &line[split + compound_marker.len()..];
    let sentence_end = frequency_tail.find(". ").unwrap_or(frequency_tail.len());
    let frequency_surface = frequency_tail[..sentence_end].trim();
    let frequency_clause = frequency_surface.trim_end_matches('.');
    let words = frequency_clause.split_whitespace().collect::<Vec<_>>();
    let valid_frequency = words.first().is_some_and(|word| {
        matches!(
            word.to_ascii_lowercase().as_str(),
            "once"
                | "twice"
                | "thrice"
                | "zero"
                | "one"
                | "two"
                | "three"
                | "four"
                | "five"
                | "six"
                | "seven"
                | "eight"
                | "nine"
                | "ten"
        ) || word.parse::<u32>().is_ok()
    });
    if words.len() != 3
        || !valid_frequency
        || !words[1].eq_ignore_ascii_case("each")
        || !words[2].eq_ignore_ascii_case("turn")
    {
        return line.to_string();
    }

    let suffix = &frequency_tail[sentence_end..];
    format!(
        "{}. Activate only {frequency_surface}{suffix}",
        line[..split].trim_end_matches('.')
    )
}

fn normalize_canonical_oracle_line(line: &str) -> String {
    let normalized = line.replace(
        "At the beginning of each player's end step,",
        "At the beginning of each end step,",
    );
    normalize_compound_activation_frequency(&normalized)
}

pub fn load_canonical_cards(path: &str) -> Result<BTreeMap<String, CardPayload>, Box<dyn Error>> {
    ironsmith_card_source::load_registry_cards_with(
        path,
        &BTreeSet::new(),
        Vec::new(),
        |card, input| tooling_registry_record(card, input).payload,
    )
}

pub fn load_registry_cards(
    path: &str,
) -> Result<BTreeMap<String, RegistryCardRecord>, Box<dyn Error>> {
    load_registry_cards_with_explicit_includes(path, &BTreeSet::new())
}

pub fn load_registry_cards_with_explicit_includes(
    path: &str,
    included_names: &BTreeSet<String>,
) -> Result<BTreeMap<String, RegistryCardRecord>, Box<dyn Error>> {
    load_registry_cards_with_explicit_includes_and_cards(path, included_names, Vec::new())
}

pub fn load_registry_cards_with_explicit_includes_and_cards(
    path: &str,
    included_names: &BTreeSet<String>,
    extra_cards: Vec<Value>,
) -> Result<BTreeMap<String, RegistryCardRecord>, Box<dyn Error>> {
    ironsmith_card_source::load_registry_cards_with(
        path,
        included_names,
        extra_cards,
        tooling_registry_record,
    )
}

/// Visit one card at a time, retaining neither the input string nor the
/// complete deserialized corpus. Validate the tail even after finding a match.
fn visit_card_records(path: &str, mut visit: impl FnMut(&Value)) -> Result<(), Box<dyn Error>> {
    struct CardsVisitor<'a, F>(&'a mut F);
    impl<'de, F: FnMut(&Value)> serde::de::Visitor<'de> for CardsVisitor<'_, F> {
        type Value = ();
        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("an array of card records")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut records: A) -> Result<(), A::Error> {
            while let Some(card) = records.next_element::<Value>()? {
                (self.0)(&card);
            }
            Ok(())
        }
    }
    let reader = std::io::BufReader::new(fs::File::open(path)?);
    let mut deserializer = serde_json::Deserializer::from_reader(reader);
    serde::Deserializer::deserialize_seq(&mut deserializer, CardsVisitor(&mut visit))?;
    deserializer.end()?;
    Ok(())
}

pub fn load_card_by_name(path: &str, name: &str) -> Result<Option<CardPayload>, Box<dyn Error>> {
    let normalized = normalize_lookup_name(name);
    let mut found = None;
    visit_card_records(path, |card| {
        if found.is_some() || registry_card_name(card).as_deref() != Some(normalized.as_str()) {
            return;
        }
        found = registry_payload(card);
    })?;
    Ok(found)
}

pub fn load_card_payloads_by_name(
    path: &str,
    name: &str,
) -> Result<Vec<CardPayload>, Box<dyn Error>> {
    Ok(load_card_payloads_by_names(path, &[name.to_owned()])?
        .remove(&normalize_lookup_name(name)).unwrap_or_default())
}

/// Load many named card payloads with a single `cards.json` parse.
///
/// The returned map uses the same normalized lookup keys as
/// `load_card_payloads_by_name`. A linked-card name maps to every face, while a
/// face name maps only to that face.
pub fn load_card_payloads_by_names(
    path: &str,
    names: &[String],
) -> Result<BTreeMap<String, Vec<CardPayload>>, Box<dyn Error>> {
    let requested = names
        .iter()
        .map(|name| normalize_lookup_name(name))
        .collect::<BTreeSet<_>>();
    let mut out = BTreeMap::new();

    visit_card_records(path, |card| {
        if card
            .get("digital")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return;
        }

        let card_name = card
            .get("name")
            .and_then(Value::as_str)
            .map(normalize_lookup_name);
        if let Some(card_name) = card_name.as_ref()
            && requested.contains(card_name)
            && !out.contains_key(card_name)
        {
            // Comparison must inspect every face, including modal DFCs,
            // Adventures and prepared spells. Runtime linked-face behavior is
            // independently selected by build_card_payload_for_face.
            let payloads = if let Some(faces) = card.get("card_faces").and_then(Value::as_array)
                && !faces.is_empty()
            {
                (0..faces.len())
                    .filter_map(|idx| build_card_payload_for_face(card, idx))
                    .collect::<Vec<_>>()
            } else {
                registry_payload(card).map(|payload| vec![payload])
                    .unwrap_or_default()
            };
            if !payloads.is_empty() {
                out.insert(card_name.clone(), payloads);
            }
        }

        let Some(faces) = card.get("card_faces").and_then(Value::as_array) else {
            return;
        };
        let mut matching_faces: BTreeMap<String, Vec<CardPayload>> = BTreeMap::new();
        for (idx, face) in faces.iter().enumerate() {
            let Some(face_name) = face
                .get("name")
                .and_then(Value::as_str)
                .map(normalize_lookup_name)
            else {
                continue;
            };
            if !requested.contains(&face_name) || out.contains_key(&face_name) {
                continue;
            }
            if let Some(payload) = build_card_payload_for_face(card, idx) {
                matching_faces.entry(face_name).or_default().push(payload);
            }
        }
        out.extend(matching_faces);
    })?;

    Ok(out)
}

pub fn parse_card_with_fallback(name: &str, parse_input: &str) -> ParseAttempt {
    parse_with_fallback(|allow_unsupported| parse_card(name, parse_input, allow_unsupported))
}

pub fn compile_snapshot_from_payload(payload: &CardPayload) -> CompilationSnapshot {
    let attempt = parse_card_payload_with_fallback(payload);
    snapshot_from_attempt(payload, &attempt)
}

pub fn compile_strict_snapshot_from_payload(payload: &CardPayload) -> CompilationSnapshot {
    let attempt = parse_card_payload(payload, false);
    authoritative_snapshot_from_attempt(payload, &attempt)
}

pub fn compile_authoritative_snapshot_from_payload(payload: &CardPayload) -> CompilationSnapshot {
    let attempt = parse_card_payload_with_fallback(payload);
    authoritative_snapshot_from_attempt(payload, &attempt)
}

/// Inspect exactly the same parse attempt used by the authoritative DB sync.
/// Keeping the audit next to the snapshot avoids recompiling a card just to
/// explain its score. This function never opens or modifies the status DB.
pub fn compile_authoritative_snapshot_with_audit(
    payload: &CardPayload,
) -> (CompilationSnapshot, Vec<String>, Option<CardDefinition>) {
    let attempt = parse_card_payload_with_fallback(payload);
    let audit = attempt.definition.as_ref()
        .map(ironsmith::compiled_text::semantic_audit_lines)
        .unwrap_or_default();
    let snapshot = authoritative_snapshot_from_attempt(payload, &attempt);
    (snapshot, audit, attempt.definition)
}

// Retry policy must not change the validation applied to a compiled result.
fn authoritative_snapshot_from_attempt(
    payload: &CardPayload,
    attempt: &ParseAttempt,
) -> CompilationSnapshot {
    let unsupported_mechanics_message = attempt
        .definition
        .as_ref()
        .and_then(generated_definition_unsupported_mechanics_message);
    let mut snapshot = snapshot_from_attempt(payload, attempt);
    if snapshot.parse_status == ParseStatus::StrictCompiled && snapshot.has_unimplemented {
        mark_authoritative_snapshot_parse_failed(
            &mut snapshot,
            unsupported_mechanics_message.unwrap_or_else(|| {
                "generated definition still contains unimplemented content".to_string()
            }),
        );
    } else if let Some(mut parse_error) = authoritative_semantic_marker_parse_error(&snapshot) {
        // Debugging aid: `compile_oracle_text --stacktrace` shows the text
        // that failed the marker audit, since the snapshot drops it.
        if std::env::var_os("IRONSMITH_PARSER_STACKTRACE").is_some()
            && let Some(compiled_text) = snapshot.compiled_text.as_deref()
        {
            parse_error = format!("{parse_error}; compiled text: {compiled_text:?}");
        }
        mark_authoritative_snapshot_parse_failed(&mut snapshot, parse_error);
    }
    snapshot
}

fn mark_authoritative_snapshot_parse_failed(
    snapshot: &mut CompilationSnapshot,
    parse_error: String,
) {
    snapshot.parse_status = ParseStatus::ParseFailed;
    snapshot.parse_error = Some(parse_error);
    snapshot.compiled_text = None;
    snapshot.compiled_card_definition = None;
    snapshot.oracle_coverage = 0.0;
    snapshot.compiled_coverage = 0.0;
    snapshot.similarity_score = 0.0;
    snapshot.line_delta = 0;
    snapshot.semantic_mismatch = false;
    snapshot.display_similarity_score = None;
    snapshot.semantic_similarity_score = None;
    snapshot.presentation_dependent_lines = 0;
    snapshot.display_masks_semantics = false;
    snapshot.content_hash = snapshot.compute_content_hash();
}

/// Proper card-name references do not author the mechanics contained in the
/// name. Retain standalone mechanic words and inflections outside that name.
fn semantic_marker_outside_card_name(text: &str, card_name: &str, marker: &str) -> bool {
    let name = card_name.to_ascii_lowercase();
    if name.is_empty() || name == marker || !name.contains(marker) {
        return text.contains(marker);
    }
    text.match_indices(marker).any(|(marker_start, _)| {
        !text.match_indices(&name).any(|(name_start, _)| {
            let name_end = name_start + name.len();
            marker_start >= name_start && marker_start + marker.len() <= name_end
                && text[..name_start].chars().next_back().is_none_or(|ch| !ch.is_alphanumeric())
                && text[name_end..].chars().next().is_none_or(|ch| !ch.is_alphanumeric())
        })
    })
}

fn authoritative_semantic_marker_parse_error(snapshot: &CompilationSnapshot) -> Option<String> {
    if snapshot.parse_status != ParseStatus::StrictCompiled {
        return None;
    }
    let compiled_text = snapshot.compiled_text.as_deref()?;
    let oracle = snapshot.normalized_oracle_text.to_ascii_lowercase();
    let compiled = compiled_text.to_ascii_lowercase();
    let internal_markers = [
        ("valuecomparison {", "value-comparison-debug"),
        ("tagged '", "tagged-object-reference"),
        ("tagged object '", "tagged-object-reference"),
        ("that object matches", "object-predicate-debug"),
    ];
    for (marker, label) in internal_markers {
        if compiled.contains(marker) {
            return Some(format!("compiled text contains internal marker: {label}"));
        }
    }

    let malformed_markers = [
        ("whenever target ", "malformed-whenever-target"),
        ("whenever destroy ", "malformed-whenever-destroy"),
        ("whenever reveal ", "malformed-whenever-reveal"),
        ("whenever as long as ", "malformed-whenever-as-long-as"),
        ("this spell token", "malformed-spell-token"),
        ("you may if ", "malformed-conditional-permission"),
        ("for each opponent,.", "malformed-empty-per-opponent-effect"),
        ("permanents loses", "malformed-permanents-loses"),
    ];
    for (marker, label) in malformed_markers {
        if compiled.contains(marker) && !oracle.contains(marker) {
            return Some(format!("compiled text contains malformed output: {label}"));
        }
    }

    let dropped_required_all = [
        (
            "noncreature card exiled this way",
            ["noncreature", "this way"].as_slice(),
            "noncreature-exiled-this-way",
        ),
        (
            "note one of its creature types",
            ["note"].as_slice(),
            "noted-creature-types",
        ),
        ("noted for", ["noted"].as_slice(), "noted-creature-types"),
        (
            "controlled by the same opponent",
            ["same opponent"].as_slice(),
            "same-opponent-controlled",
        ),
        (
            "that player chooses one of those creatures",
            ["chooses"].as_slice(),
            "that-player-chooses",
        ),
        (
            "deals 5 damage to that creature",
            ["deals 5 damage"].as_slice(),
            "damage-to-chosen-creature",
        ),
        (
            "target instant, sorcery, or artifact card from your graveyard",
            ["target", "from your graveyard"].as_slice(),
            "target-card-from-your-graveyard",
        ),
        (
            "spell cast this way would be put into your graveyard",
            ["cast this way", "graveyard", "exile"].as_slice(),
            "cast-this-way-replacement",
        ),
        (
            "number of equipment attached",
            ["equipment attached"].as_slice(),
            "equipment-attached-count",
        ),
        (
            "goaded for the rest of the game",
            ["goaded", "rest of the game"].as_slice(),
            "goaded-rest-of-game",
        ),
        (
            "until they exile a nonland card",
            ["until", "nonland"].as_slice(),
            "exile-until-nonland",
        ),
        (
            "nonland cards exiled this way",
            ["nonland", "exiled this way"].as_slice(),
            "nonland-cards-exiled-this-way",
        ),
        (
            "had a counter put on them this way",
            ["counter", "this way"].as_slice(),
            "counter-put-this-way",
        ),
        (
            "as you activate this ability",
            ["as you activate this ability"].as_slice(),
            "as-you-activate-this-ability",
        ),
        (
            "target creature you control deals damage equal to its power",
            [
                "target creature you control",
                "deals damage equal to its power",
            ]
            .as_slice(),
            "target-creature-power-damage-source",
        ),
    ];
    for (oracle_marker, compiled_markers, label) in dropped_required_all {
        if oracle.contains(oracle_marker)
            && !compiled_markers
                .iter()
                .all(|marker| compiled.contains(marker))
        {
            return Some(format!(
                "compiled text dropped required semantic marker: {label}"
            ));
        }
    }

    let required_marker_groups = [
        (["at random"].as_slice(), ["random"].as_slice(), "at-random"),
        (
            ["command zone"].as_slice(),
            ["command zone"].as_slice(),
            "command-zone",
        ),
        (
            ["same name"].as_slice(),
            ["same name", "that name", "different name"].as_slice(),
            "same-name",
        ),
        (["instead"].as_slice(), ["instead"].as_slice(), "instead"),
        (
            ["rather than"].as_slice(),
            ["rather than"].as_slice(),
            "rather-than",
        ),
        (
            ["as though"].as_slice(),
            ["as though"].as_slice(),
            "as-though",
        ),
        (
            ["without paying"].as_slice(),
            ["without paying"].as_slice(),
            "without-paying",
        ),
        (
            ["only once"].as_slice(),
            ["only once"].as_slice(),
            "only-once",
        ),
        (
            ["additional cost"].as_slice(),
            ["additional cost"].as_slice(),
            "additional-cost",
        ),
        (
            ["spend this mana only"].as_slice(),
            ["spend this mana only"].as_slice(),
            "spend-this-mana-only",
        ),
        (["crew"].as_slice(), ["crew"].as_slice(), "crew"),
        (
            ["roll ", "dice"].as_slice(),
            ["roll", "die", "dice"].as_slice(),
            "roll-die",
        ),
        (
            ["can't be blocked"].as_slice(),
            ["can't be blocked", "unblockable"].as_slice(),
            "cant-be-blocked",
        ),
        (
            ["card named"].as_slice(),
            ["named"].as_slice(),
            "card-named",
        ),
        (
            ["no creatures with decayed"].as_slice(),
            ["no creatures with decayed"].as_slice(),
            "no-creatures-with-decayed",
        ),
        (
            ["each basic land type"].as_slice(),
            ["each basic land type"].as_slice(),
            "each-basic-land-type",
        ),
        (
            ["more cards in hand than"].as_slice(),
            ["more cards in hand than"].as_slice(),
            "more-cards-in-hand-than",
        ),
        (
            ["each opponent loses"].as_slice(),
            ["each opponent loses"].as_slice(),
            "each-opponent-loses",
        ),
        (
            ["you gain x life", "you gain 3 life"].as_slice(),
            ["you gain", "gain x life", "gain 3 life"].as_slice(),
            "you-gain-life",
        ),
        (
            ["reveals their hand", "reveals that player hand"].as_slice(),
            ["reveals their hand", "reveals that player hand"].as_slice(),
            "reveals-hand",
        ),
        (
            ["second spell you cast each turn"].as_slice(),
            ["second spell"].as_slice(),
            "second-spell-each-turn",
        ),
        (
            ["put into exile from the battlefield"].as_slice(),
            ["exile"].as_slice(),
            "put-into-exile-from-battlefield",
        ),
        (
            ["attacked or blocked this turn"].as_slice(),
            ["attacked or blocked this turn"].as_slice(),
            "attacked-or-blocked-this-turn",
        ),
        (
            ["one or more cards leave your graveyard"].as_slice(),
            ["one or more cards leave your graveyard"].as_slice(),
            "cards-leave-your-graveyard",
        ),
        (
            ["one or more {e}"].as_slice(),
            ["one or more {e}", "at least one {e}"].as_slice(),
            "one-or-more-energy",
        ),
        (
            ["enter as a copy"].as_slice(),
            ["enter as a copy"].as_slice(),
            "enter-as-copy",
        ),
    ];
    for (oracle_markers, compiled_markers, label) in required_marker_groups {
        let contains_marker = |text: &str, marker: &str| {
            if label == "crew" {
                semantic_marker_outside_card_name(text, &snapshot.card_name, marker)
            } else {
                text.contains(marker)
            }
        };
        if oracle_markers.iter().any(|marker| contains_marker(&oracle, marker))
            && !compiled_markers
                .iter()
                .any(|marker| contains_marker(&compiled, marker))
        {
            return Some(format!(
                "compiled text dropped required semantic marker: {label}"
            ));
        }
    }

    let guarded_markers = [
        (
            ["shares a card type", "share a card type"].as_slice(),
            ["shares a card type", "share a card type"].as_slice(),
            "shares-a-card-type",
        ),
        (
            ["card type among", "card types among"].as_slice(),
            [
                "card type among",
                "card types among",
                "number of distinct card types in",
                "number of card types in",
            ]
            .as_slice(),
            "card-types-among",
        ),
    ];

    for (oracle_markers, compiled_markers, label) in guarded_markers {
        if oracle_markers.iter().any(|marker| oracle.contains(marker))
            && !compiled_markers
                .iter()
                .any(|marker| compiled.contains(marker))
        {
            return Some(format!(
                "compiled text dropped required semantic marker: {label}"
            ));
        }
    }

    None
}

pub fn snapshot_from_attempt(payload: &CardPayload, attempt: &ParseAttempt) -> CompilationSnapshot {
    let mut snapshot = CompilationSnapshot::from_definition_result_with_raw_text(
        payload.parse_name.as_deref().unwrap_or(&payload.name),
        &payload.oracle_text,
        &payload.raw_oracle_text,
        attempt.status,
        attempt.parse_error.clone(),
        attempt.definition.as_ref(),
        &attempt.parse_loss,
    );
    snapshot.card_name = payload.name.clone();
    snapshot.raw_oracle_text = payload.raw_oracle_text.clone();
    snapshot.content_hash = snapshot.compute_content_hash();
    snapshot
}

pub fn snapshot_from_payload_definition(
    payload: &CardPayload,
    definition: &CardDefinition,
) -> CompilationSnapshot {
    let mut snapshot = CompilationSnapshot::from_definition_result_with_raw_text(
        payload.parse_name.as_deref().unwrap_or(&payload.name),
        &payload.oracle_text,
        &payload.raw_oracle_text,
        ParseStatus::StrictCompiled,
        None,
        Some(definition),
        &parse_loss::ParseLossReport::default(),
    );
    snapshot.card_name = payload.name.clone();
    snapshot.raw_oracle_text = payload.raw_oracle_text.clone();
    snapshot.content_hash = snapshot.compute_content_hash();
    snapshot
}

impl CompilationSnapshot {
    pub fn from_definition_result(
        card_name: &str,
        oracle_text: &str,
        parse_status: ParseStatus,
        parse_error: Option<String>,
        definition: Option<&CardDefinition>,
        parse_loss: &parse_loss::ParseLossReport,
    ) -> Self {
        Self::from_definition_result_with_raw_text(
            card_name,
            oracle_text,
            "",
            parse_status,
            parse_error,
            definition,
            parse_loss,
        )
    }

    /// Like [`Self::from_definition_result`], but scores semantics against
    /// `raw_oracle_text` (reminder text included) when it is non-empty: the
    /// comparer's keyword-expansion handling needs reminder clauses to match
    /// compiled expansions of bare keywords like "Renown 1" or "Evoke {cost}".
    #[allow(clippy::too_many_arguments)]
    pub fn from_definition_result_with_raw_text(
        card_name: &str,
        oracle_text: &str,
        raw_oracle_text: &str,
        parse_status: ParseStatus,
        parse_error: Option<String>,
        definition: Option<&CardDefinition>,
        parse_loss: &parse_loss::ParseLossReport,
    ) -> Self {
        let stored_oracle_text = strip_parenthetical_text(oracle_text);
        let (
            normalized_oracle_text,
            compiled_text,
            compiled_card_definition,
            oracle_coverage,
            compiled_coverage,
            similarity_score,
            line_delta,
            semantic_mismatch,
            has_unimplemented,
            (
                display_similarity_score,
                semantic_similarity_score,
                presentation_dependent_lines,
                display_masks_semantics_flag,
            ),
        ) = if let Some(definition) = definition {
            let normalized_oracle = normalized_oracle_source_lines(oracle_text);
            let normalized_oracle_text = normalized_oracle.join("\n");
            let compiled = compiled_text_lines(definition);
            let compiled_text = compiled.join("\n");
            // Every rendering is scored the same way. Keyword expansions
            // ("Renown 1", "Evoke {cost}") only match when the comparer can
            // see the reminder text; keep whichever oracle surface scores
            // better.
            let scoring_oracle_text = (!raw_oracle_text.trim().is_empty())
                .then(|| scoring_oracle_source_lines(raw_oracle_text).join("\n"))
                .filter(|scoring| *scoring != normalized_oracle_text);
            let score = |lines: &[String]| {
                let mut comparison = compare_card_semantics_scored(
                    card_name,
                    &normalized_oracle_text,
                    lines,
                    report_embedding_config(),
                );
                if let Some(scoring_oracle_text) = scoring_oracle_text.as_deref() {
                    let raw_comparison = compare_card_semantics_scored(
                        card_name,
                        scoring_oracle_text,
                        lines,
                        report_embedding_config(),
                    );
                    if raw_comparison.2 > comparison.2 {
                        comparison = raw_comparison;
                    }
                }
                comparison
            };
            // Presentation can retain correct Oracle prose beside an incorrect
            // executable model. Score the independent structural reading;
            // keep ordinary text only as the user-facing display snapshot.
            let audit = ironsmith::compiled_text::semantic_audit_lines(definition);
            let comparison = score(audit.as_slice());
            // Diagnostics beside the score: how the display rendering scores,
            // and how the audit scores once lines that read retained prose
            // count as mismatches. Identical line sets share a score.
            let display_similarity = if compiled == audit {
                comparison.2
            } else {
                score(compiled.as_slice()).2
            };
            let (strict_audit, dependent_lines) =
                presentation_strict_audit_lines(definition, &audit);
            let semantic_similarity = if dependent_lines == 0 {
                comparison.2
            } else {
                score(strict_audit.as_slice()).2
            };
            let (
                oracle_coverage,
                compiled_coverage,
                similarity_score,
                line_delta,
                semantic_mismatch,
            ) = comparison;
            (
                normalized_oracle_text,
                Some(compiled_text),
                Some(stable_compiled_definition_snapshot(definition)),
                oracle_coverage,
                compiled_coverage,
                similarity_score,
                line_delta,
                semantic_mismatch || audit.iter().any(|line| line.contains(
                    "⟦unverified ")),
                generated_definition_has_unimplemented_content(definition)
                    || compiled
                        .iter()
                        .any(|line| line.to_ascii_lowercase().contains("unsupported effect")),
                (
                    Some(display_similarity),
                    Some(semantic_similarity),
                    dependent_lines,
                    display_masks_semantics(display_similarity, semantic_similarity),
                ),
            )
        } else {
            (
                stored_oracle_text.clone(),
                None,
                None,
                0.0,
                0.0,
                0.0,
                0,
                false,
                false,
                (None, None, 0, false),
            )
        };

        let mut snapshot = Self {
            card_name: card_name.to_string(),
            oracle_text: stored_oracle_text,
            raw_oracle_text: oracle_text.to_string(),
            parse_status,
            parse_error: parse_error.map(|error| normalize_debug_card_ids(&error)),
            normalized_oracle_text,
            compiled_text,
            compiled_card_definition,
            oracle_coverage,
            compiled_coverage,
            similarity_score,
            line_delta,
            semantic_mismatch,
            has_unimplemented,
            parse_lossy: parse_loss.is_lossy(),
            parse_loss_reasons: parse_loss.reasons_text(),
            parse_loss_count: parse_loss.count(),
            content_hash: String::new(),
            display_similarity_score,
            semantic_similarity_score,
            presentation_dependent_lines,
            display_masks_semantics: display_masks_semantics_flag,
        };
        snapshot.content_hash = snapshot.compute_content_hash();
        snapshot
    }

    /// This snapshot without the scores derived from its hashed fields, so a
    /// serialization of it matches one written before those scores existed.
    pub fn without_derived_scores(&self) -> Self {
        Self {
            display_similarity_score: None,
            semantic_similarity_score: None,
            presentation_dependent_lines: 0,
            display_masks_semantics: false,
            ..self.clone()
        }
    }

    fn compute_content_hash(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.card_name.as_bytes());
        hasher.update([0]);
        hasher.update(self.oracle_text.as_bytes());
        hasher.update([0]);
        hasher.update(self.raw_oracle_text.as_bytes());
        hasher.update([0]);
        hasher.update(self.parse_status.as_str().as_bytes());
        hasher.update([0]);
        hasher.update(self.parse_error.as_deref().unwrap_or("").as_bytes());
        hasher.update([0]);
        hasher.update(self.normalized_oracle_text.as_bytes());
        hasher.update([0]);
        hasher.update(self.compiled_text.as_deref().unwrap_or("").as_bytes());
        hasher.update([0]);
        hasher.update(
            self.compiled_card_definition
                .as_deref()
                .unwrap_or("")
                .as_bytes(),
        );
        hasher.update([0]);
        hasher.update(format!("{:.6}", self.oracle_coverage).as_bytes());
        hasher.update([0]);
        hasher.update(format!("{:.6}", self.compiled_coverage).as_bytes());
        hasher.update([0]);
        hasher.update(format!("{:.6}", self.similarity_score).as_bytes());
        hasher.update([0]);
        hasher.update(self.line_delta.to_string().as_bytes());
        hasher.update([0]);
        hasher.update((self.semantic_mismatch as u8).to_string().as_bytes());
        hasher.update([0]);
        hasher.update((self.has_unimplemented as u8).to_string().as_bytes());
        hasher.update([0]);
        hasher.update((self.parse_lossy as u8).to_string().as_bytes());
        hasher.update([0]);
        hasher.update(self.parse_loss_reasons.as_bytes());
        hasher.update([0]);
        hasher.update(self.parse_loss_count.to_string().as_bytes());
        let digest = hasher.finalize();
        let mut out = String::with_capacity(digest.len() * 2);
        for byte in digest {
            out.push_str(&format!("{byte:02x}"));
        }
        out
    }
}

impl CardStatusDb {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Box<dyn Error>> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(60))?;
        let db = Self { conn };
        db.initialize()?;
        Ok(db)
    }

    /// Open an existing status database without running schema initialization
    /// or permitting writes. Audit/reporting tools should use this path so a
    /// read-only checkpoint cannot change database metadata as a side effect.
    pub fn open_read_only(path: impl AsRef<Path>) -> Result<Self, Box<dyn Error>> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.busy_timeout(Duration::from_secs(60))?;
        Ok(Self { conn })
    }

    fn card_compilation_has_column(&self, column: &str) -> bool {
        self.conn
            .prepare(&format!("SELECT {column} FROM card_compilation LIMIT 0"))
            .is_ok()
    }

    fn drop_uses_pseudo_oracle_fallback_column_if_present(&self) -> Result<(), Box<dyn Error>> {
        if !self.card_compilation_has_column("uses_pseudo_oracle_fallback") {
            return Ok(());
        }

        self.conn
            .execute_batch("DROP VIEW IF EXISTS latest_card_compilation;")?;
        if self
            .conn
            .execute_batch(
                "ALTER TABLE card_compilation
                 DROP COLUMN uses_pseudo_oracle_fallback;",
            )
            .is_ok()
        {
            return Ok(());
        }

        self.conn.execute_batch(
            "ALTER TABLE card_compilation RENAME TO card_compilation_old;
             CREATE TABLE card_compilation (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                card_name TEXT NOT NULL,
                oracle_text TEXT NOT NULL,
                raw_oracle_text TEXT NOT NULL,
                parse_status TEXT NOT NULL,
                parse_error TEXT,
                compiled_text TEXT,
                unprocessed_compiled_text TEXT,
                compiled_card_definition TEXT,
                oracle_coverage REAL NOT NULL,
                compiled_coverage REAL NOT NULL,
                similarity_score REAL NOT NULL,
                line_delta INTEGER NOT NULL,
                semantic_mismatch INTEGER NOT NULL,
                has_unimplemented INTEGER NOT NULL,
                parse_lossy INTEGER NOT NULL DEFAULT 0,
                parse_loss_reasons TEXT NOT NULL DEFAULT '',
                parse_loss_count INTEGER NOT NULL DEFAULT 0,
                compiled_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
                content_hash TEXT NOT NULL,
                UNIQUE(card_name, content_hash)
             );
             INSERT INTO card_compilation (
                id,
                card_name,
                oracle_text,
                raw_oracle_text,
                parse_status,
                parse_error,
                compiled_text,
                unprocessed_compiled_text,
                compiled_card_definition,
                oracle_coverage,
                compiled_coverage,
                similarity_score,
                line_delta,
                semantic_mismatch,
                has_unimplemented,
                compiled_at,
                content_hash
             )
             SELECT
                id,
                card_name,
                oracle_text,
                raw_oracle_text,
                parse_status,
                parse_error,
                compiled_text,
                unprocessed_compiled_text,
                compiled_card_definition,
                oracle_coverage,
                compiled_coverage,
                similarity_score,
                line_delta,
                semantic_mismatch,
                has_unimplemented,
                compiled_at,
                content_hash
             FROM card_compilation_old;
             DROP TABLE card_compilation_old;",
        )?;
        Ok(())
    }

    fn rename_compilation_text_columns_if_needed(&self) -> Result<(), Box<dyn Error>> {
        if !self.card_compilation_has_column("normalized_oracle_text")
            && self.card_compilation_has_column("compiled_text")
        {
            self.conn
                .execute_batch("DROP VIEW IF EXISTS latest_card_compilation;")?;
            self.conn.execute_batch(
                "ALTER TABLE card_compilation
                 RENAME COLUMN compiled_text TO normalized_oracle_text;",
            )?;
        }

        if self.card_compilation_has_column("unprocessed_compiled_text") {
            self.conn
                .execute_batch("DROP VIEW IF EXISTS latest_card_compilation;")?;
            self.conn.execute_batch(
                "ALTER TABLE card_compilation
                 RENAME COLUMN unprocessed_compiled_text TO compiled_text;",
            )?;
        }

        if self.card_compilation_has_column("oracle_text")
            && !self.card_compilation_has_column("normalized_oracle_text")
        {
            self.conn.execute_batch(
                "ALTER TABLE card_compilation
                 ADD COLUMN normalized_oracle_text TEXT;
                 UPDATE card_compilation
                 SET normalized_oracle_text = oracle_text
                 WHERE normalized_oracle_text IS NULL;",
            )?;
        }

        if !self.card_compilation_has_column("compiled_text") {
            self.conn.execute_batch(
                "ALTER TABLE card_compilation
                 ADD COLUMN compiled_text TEXT;",
            )?;
        }

        self.conn.execute_batch(
            "UPDATE card_compilation
             SET normalized_oracle_text = oracle_text
             WHERE normalized_oracle_text IS NULL;",
        )?;

        Ok(())
    }

    fn add_parse_loss_columns_if_needed(&self) -> Result<(), Box<dyn Error>> {
        if !self.card_compilation_has_column("parse_lossy") {
            self.conn.execute_batch(
                "ALTER TABLE card_compilation
                 ADD COLUMN parse_lossy INTEGER NOT NULL DEFAULT 0;",
            )?;
        }
        if !self.card_compilation_has_column("parse_loss_reasons") {
            self.conn.execute_batch(
                "ALTER TABLE card_compilation
                 ADD COLUMN parse_loss_reasons TEXT NOT NULL DEFAULT '';",
            )?;
        }
        if !self.card_compilation_has_column("parse_loss_count") {
            self.conn.execute_batch(
                "ALTER TABLE card_compilation
                 ADD COLUMN parse_loss_count INTEGER NOT NULL DEFAULT 0;",
            )?;
        }
        Ok(())
    }

    /// Semantic-render diagnostics (see [`CompilationSnapshot`]). Additive
    /// and idempotent, so the schema version stays put: older binaries and
    /// `ironsmith-status-db` keep opening the DB, and rows written before
    /// these columns existed read as NULL / 0 until the next sync refreshes
    /// them in place.
    fn add_semantic_render_columns_if_needed(&self) -> Result<(), Box<dyn Error>> {
        for (column, definition) in SEMANTIC_RENDER_COLUMNS {
            if !self.card_compilation_has_column(column) {
                self.conn.execute_batch(&format!(
                    "ALTER TABLE card_compilation ADD COLUMN {column} {definition};"
                ))?;
            }
        }
        Ok(())
    }

    fn has_semantic_render_columns(&self) -> bool {
        SEMANTIC_RENDER_COLUMNS
            .iter()
            .all(|(column, _)| self.card_compilation_has_column(column))
    }

    pub fn initialize(&self) -> Result<(), Box<dyn Error>> {
        let version: i64 = self
            .conn
            .pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > DB_SCHEMA_VERSION {
            return Err(format!(
                "engine status DB schema version {version} is newer than supported {DB_SCHEMA_VERSION}"
            )
            .into());
        }

        // Migration: v3 -> v4: add agent_running column to latest_card_observation
        if version == 3 {
            // Check if column already exists (idempotent)
            let has_column: bool = self
                .conn
                .prepare("SELECT agent_running FROM latest_card_observation LIMIT 0")
                .is_ok();
            if !has_column {
                self.conn.execute_batch(
                    "ALTER TABLE latest_card_observation ADD COLUMN agent_running INTEGER NOT NULL DEFAULT 0;",
                )?;
            }
        }

        if version > 0 && version < 5 {
            let card_compilation_has_raw: bool = self
                .conn
                .prepare("SELECT raw_oracle_text FROM card_compilation LIMIT 0")
                .is_ok();
            if !card_compilation_has_raw {
                self.conn.execute_batch(
                    "ALTER TABLE card_compilation ADD COLUMN raw_oracle_text TEXT NOT NULL DEFAULT '';
                     UPDATE card_compilation
                     SET raw_oracle_text = oracle_text
                     WHERE raw_oracle_text = '';",
                )?;
            }

            let registry_card_has_raw: bool = self
                .conn
                .prepare("SELECT raw_oracle_text FROM registry_card LIMIT 0")
                .is_ok();
            if !registry_card_has_raw {
                self.conn.execute_batch(
                    "ALTER TABLE registry_card ADD COLUMN raw_oracle_text TEXT NOT NULL DEFAULT '';
                     UPDATE registry_card
                     SET raw_oracle_text = oracle_text
                     WHERE raw_oracle_text = '';",
                )?;
            }
        }

        if version > 0 && version < 7 {
            let has_unprocessed_compiled_text_column: bool = self
                .conn
                .prepare("SELECT unprocessed_compiled_text FROM card_compilation LIMIT 0")
                .is_ok();
            if !has_unprocessed_compiled_text_column {
                self.conn.execute_batch(
                    "ALTER TABLE card_compilation
                     ADD COLUMN unprocessed_compiled_text TEXT;",
                )?;
            }
        }

        if version > 0 && version < 8 {
            self.drop_uses_pseudo_oracle_fallback_column_if_present()?;
        }

        if version > 0 && version < 9 {
            self.rename_compilation_text_columns_if_needed()?;
        }

        if version > 0 && version < 11 {
            let has_pr_created_column: bool = self
                .conn
                .prepare("SELECT pr_created FROM latest_card_observation LIMIT 0")
                .is_ok();
            if !has_pr_created_column {
                self.conn.execute_batch(
                    "ALTER TABLE latest_card_observation
                     ADD COLUMN pr_created INTEGER NOT NULL DEFAULT 0;",
                )?;
            }
        }

        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS card_compilation (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                card_name TEXT NOT NULL,
                oracle_text TEXT NOT NULL,
                raw_oracle_text TEXT NOT NULL,
                parse_status TEXT NOT NULL,
                parse_error TEXT,
                normalized_oracle_text TEXT,
                compiled_text TEXT,
                compiled_card_definition TEXT,
                oracle_coverage REAL NOT NULL,
                compiled_coverage REAL NOT NULL,
                similarity_score REAL NOT NULL,
                line_delta INTEGER NOT NULL,
                semantic_mismatch INTEGER NOT NULL,
                has_unimplemented INTEGER NOT NULL,
                parse_lossy INTEGER NOT NULL DEFAULT 0,
                parse_loss_reasons TEXT NOT NULL DEFAULT '',
                parse_loss_count INTEGER NOT NULL DEFAULT 0,
                compiled_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
                content_hash TEXT NOT NULL,
                UNIQUE(card_name, content_hash)
            );
            CREATE INDEX IF NOT EXISTS idx_card_compilation_name_compiled_at
                ON card_compilation(card_name, compiled_at DESC);
            CREATE TABLE IF NOT EXISTS latest_card_observation (
                card_name TEXT PRIMARY KEY,
                compilation_id INTEGER NOT NULL,
                agent_running INTEGER NOT NULL DEFAULT 0,
                pr_created INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS card_tagging (
                card_name TEXT NOT NULL,
                tag TEXT NOT NULL,
                UNIQUE(card_name, tag)
            );
            CREATE INDEX IF NOT EXISTS idx_card_tagging_tag_card_name
                ON card_tagging(tag, card_name);
            CREATE TABLE IF NOT EXISTS oracle_tag (
                tag TEXT PRIMARY KEY
            );
            CREATE TABLE IF NOT EXISTS registry_card (
                card_name TEXT PRIMARY KEY,
                oracle_text TEXT NOT NULL,
                raw_oracle_text TEXT NOT NULL,
                parse_input TEXT NOT NULL,
                raw_card_json TEXT NOT NULL,
                mana_cost TEXT,
                type_line TEXT,
                power TEXT,
                toughness TEXT,
                loyalty TEXT,
                defense TEXT,
                layout TEXT,
                content_hash TEXT NOT NULL,
                updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
            );
            CREATE INDEX IF NOT EXISTS idx_registry_card_content_hash
                ON registry_card(content_hash);
            DROP VIEW IF EXISTS latest_card_compilation;
            CREATE VIEW latest_card_compilation AS
            SELECT cc.*, latest.agent_running, latest.pr_created
            FROM latest_card_observation latest
            JOIN card_compilation cc
            ON cc.id = latest.compilation_id;",
        )?;
        self.conn.execute(
            "DELETE FROM latest_card_observation
             WHERE compilation_id NOT IN (SELECT id FROM card_compilation)",
            [],
        )?;
        self.conn.execute(
            "INSERT OR IGNORE INTO latest_card_observation (card_name, compilation_id)
             SELECT card_name, MAX(id) AS compilation_id
             FROM card_compilation
             GROUP BY card_name",
            [],
        )?;
        self.add_parse_loss_columns_if_needed()?;
        self.add_semantic_render_columns_if_needed()?;
        self.conn.execute_batch(
            "DROP VIEW IF EXISTS latest_card_compilation;
             CREATE VIEW latest_card_compilation AS
             SELECT cc.*, latest.agent_running, latest.pr_created
             FROM latest_card_observation latest
             JOIN card_compilation cc
             ON cc.id = latest.compilation_id;",
        )?;
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS card_face_compilation (
                compilation_id INTEGER NOT NULL,
                face_index INTEGER NOT NULL,
                snapshot TEXT NOT NULL CHECK(json_valid(snapshot)),
                PRIMARY KEY (compilation_id, face_index)
             );
             CREATE TRIGGER IF NOT EXISTS delete_card_compilation_faces
             AFTER DELETE ON card_compilation BEGIN
                DELETE FROM card_face_compilation WHERE compilation_id = OLD.id;
             END;",
        )?;
        let face_columns = [
            "oracle_text",
            "raw_oracle_text",
            "parse_status",
            "parse_error",
            "normalized_oracle_text",
            "compiled_text",
            "compiled_card_definition",
            "oracle_coverage",
            "compiled_coverage",
            "similarity_score",
            "line_delta",
            "semantic_mismatch",
            "has_unimplemented",
            "parse_lossy",
            "parse_loss_reasons",
            "parse_loss_count",
            "content_hash",
        ]
        .iter()
        .chain(SEMANTIC_RENDER_COLUMNS.iter().map(|(column, _)| column))
        .map(|field| match *field {
            // Serialized only when set.
            "presentation_dependent_lines" | "display_masks_semantics" => {
                format!("COALESCE(json_extract(f.snapshot, '$.{field}'), 0) AS {field}")
            }
            _ => format!("json_extract(f.snapshot, '$.{field}') AS {field}"),
        })
        .collect::<Vec<_>>()
        .join(", ");
        self.conn.execute_batch(&format!(
            "DROP VIEW IF EXISTS latest_card_face_compilation;
             CREATE VIEW latest_card_face_compilation AS
             SELECT latest.card_name, f.face_index,
                    json_extract(f.snapshot, '$.card_name') AS face_name,
                    f.compilation_id, cc.compiled_at, {face_columns}
             FROM latest_card_observation latest
             JOIN card_compilation cc ON cc.id = latest.compilation_id
             JOIN card_face_compilation f ON f.compilation_id = latest.compilation_id;"
        ))?;
        self.conn
            .pragma_update(None, "user_version", DB_SCHEMA_VERSION)?;
        Ok(())
    }

    pub fn insert_snapshot_if_changed(
        &self,
        snapshot: &CompilationSnapshot,
    ) -> Result<bool, Box<dyn Error>> {
        let previous_latest_id = self
            .conn
            .query_row(
                "SELECT compilation_id
                 FROM latest_card_observation
                 WHERE card_name = ?1",
                [&snapshot.card_name],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;

        self.conn.execute(
            "INSERT OR IGNORE INTO card_compilation (
                card_name,
                oracle_text,
                raw_oracle_text,
                parse_status,
                parse_error,
                normalized_oracle_text,
                compiled_text,
                compiled_card_definition,
                oracle_coverage,
                compiled_coverage,
                similarity_score,
                line_delta,
                semantic_mismatch,
                has_unimplemented,
                parse_lossy,
                parse_loss_reasons,
                parse_loss_count,
                content_hash
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
            params![
                snapshot.card_name,
                snapshot.oracle_text,
                snapshot.raw_oracle_text,
                snapshot.parse_status.as_str(),
                snapshot.parse_error,
                snapshot.normalized_oracle_text,
                snapshot.compiled_text,
                snapshot.compiled_card_definition,
                snapshot.oracle_coverage,
                snapshot.compiled_coverage,
                snapshot.similarity_score,
                snapshot.line_delta as i64,
                snapshot.semantic_mismatch,
                snapshot.has_unimplemented,
                snapshot.parse_lossy,
                snapshot.parse_loss_reasons,
                snapshot.parse_loss_count as i64,
                snapshot.content_hash,
            ],
        )?;
        let compilation_id: i64 = self.conn.query_row(
            "SELECT id
             FROM card_compilation
             WHERE card_name = ?1
               AND content_hash = ?2
             ORDER BY id DESC
             LIMIT 1",
            params![snapshot.card_name, snapshot.content_hash],
            |row| row.get(0),
        )?;
        self.conn.execute(
            UPDATE_SEMANTIC_RENDER_SCORES_SQL,
            semantic_render_score_params(compilation_id, snapshot),
        )?;
        self.conn.execute(
            "INSERT INTO latest_card_observation (card_name, compilation_id, agent_running)
             VALUES (?1, ?2, 0)
             ON CONFLICT(card_name) DO UPDATE SET
                 compilation_id = excluded.compilation_id",
            params![snapshot.card_name, compilation_id],
        )?;

        Ok(previous_latest_id != Some(compilation_id))
    }

    pub fn insert_snapshots_if_changed(
        &mut self,
        snapshots: &[CompilationSnapshot],
    ) -> Result<usize, Box<dyn Error>> {
        let snapshots = snapshots
            .iter()
            .map(|snapshot| (snapshot, &[][..]))
            .collect::<Vec<_>>();
        self.insert_snapshots_with_faces(&snapshots)
    }

    /// Persist aggregate and independent face observations in the same transaction.
    pub fn insert_corpus_snapshots_if_changed(
        &mut self,
        snapshots: &[(CompilationSnapshot, Vec<CompilationSnapshot>)],
    ) -> Result<usize, Box<dyn Error>> {
        let snapshots = snapshots
            .iter()
            .map(|(card, faces)| (card, faces.as_slice()))
            .collect::<Vec<_>>();
        self.insert_snapshots_with_faces(&snapshots)
    }

    fn insert_snapshots_with_faces(
        &mut self,
        snapshots: &[(&CompilationSnapshot, &[CompilationSnapshot])],
    ) -> Result<usize, Box<dyn Error>> {
        let tx = self.conn.transaction()?;
        let mut changed_count = 0usize;

        {
            let mut select_previous_latest = tx.prepare(
                "SELECT compilation_id
                 FROM latest_card_observation
                 WHERE card_name = ?1",
            )?;
            let mut insert_compilation = tx.prepare(
                "INSERT OR IGNORE INTO card_compilation (
                    card_name,
                    oracle_text,
                    raw_oracle_text,
                    parse_status,
                    parse_error,
                    normalized_oracle_text,
                    compiled_text,
                    compiled_card_definition,
                    oracle_coverage,
                    compiled_coverage,
                    similarity_score,
                    line_delta,
                    semantic_mismatch,
                    has_unimplemented,
                    parse_lossy,
                    parse_loss_reasons,
                    parse_loss_count,
                    content_hash
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
            )?;
            let mut select_compilation_id = tx.prepare(
                "SELECT id
                 FROM card_compilation
                 WHERE card_name = ?1
                   AND content_hash = ?2
                 ORDER BY id DESC
                 LIMIT 1",
            )?;
            let mut upsert_latest = tx.prepare(
                "INSERT INTO latest_card_observation (card_name, compilation_id, agent_running)
                 VALUES (?1, ?2, 0)
                 ON CONFLICT(card_name) DO UPDATE SET
                     compilation_id = excluded.compilation_id",
            )?;

            let mut insert_face = tx.prepare(
                "INSERT OR REPLACE INTO card_face_compilation (compilation_id, face_index, snapshot)
                 VALUES (?1, ?2, ?3)",
            )?;
            let mut update_semantic_render_scores = tx.prepare(UPDATE_SEMANTIC_RENDER_SCORES_SQL)?;
            for (snapshot, faces) in snapshots {
                let previous_latest_id = select_previous_latest
                    .query_row([snapshot.card_name.as_str()], |row| row.get::<_, i64>(0))
                    .optional()?;

                insert_compilation.execute(params![
                    snapshot.card_name.as_str(),
                    snapshot.oracle_text.as_str(),
                    snapshot.raw_oracle_text.as_str(),
                    snapshot.parse_status.as_str(),
                    snapshot.parse_error.as_deref(),
                    snapshot.normalized_oracle_text.as_str(),
                    snapshot.compiled_text.as_deref(),
                    snapshot.compiled_card_definition.as_deref(),
                    snapshot.oracle_coverage,
                    snapshot.compiled_coverage,
                    snapshot.similarity_score,
                    snapshot.line_delta as i64,
                    snapshot.semantic_mismatch,
                    snapshot.has_unimplemented,
                    snapshot.parse_lossy,
                    snapshot.parse_loss_reasons.as_str(),
                    snapshot.parse_loss_count as i64,
                    snapshot.content_hash.as_str(),
                ])?;

                let compilation_id: i64 = select_compilation_id.query_row(
                    params![snapshot.card_name.as_str(), snapshot.content_hash.as_str()],
                    |row| row.get(0),
                )?;
                update_semantic_render_scores
                    .execute(semantic_render_score_params(compilation_id, snapshot))?;

                for (index, face) in faces.iter().enumerate() {
                    insert_face.execute(params![
                        compilation_id,
                        index as i64,
                        serde_json::to_string(face)?
                    ])?;
                }
                upsert_latest.execute(params![snapshot.card_name.as_str(), compilation_id])?;

                if previous_latest_id != Some(compilation_id) {
                    changed_count += 1;
                }
            }
        }

        tx.commit()?;
        Ok(changed_count)
    }

    pub fn set_agent_running(&self, card_name: &str, running: bool) -> Result<(), Box<dyn Error>> {
        self.conn.execute(
            "UPDATE latest_card_observation SET agent_running = ?1 WHERE card_name = ?2",
            params![running as i32, card_name],
        )?;
        Ok(())
    }

    pub fn clear_all_agent_running(&self) -> Result<(), Box<dyn Error>> {
        self.conn
            .execute("UPDATE latest_card_observation SET agent_running = 0", [])?;
        Ok(())
    }

    pub fn set_pr_created(&self, card_name: &str, created: bool) -> Result<(), Box<dyn Error>> {
        self.conn.execute(
            "UPDATE latest_card_observation SET pr_created = ?1 WHERE card_name = ?2",
            params![created as i32, card_name],
        )?;
        Ok(())
    }

    pub fn latest_snapshot_hash(&self, card_name: &str) -> Result<Option<String>, Box<dyn Error>> {
        let hash = self
            .conn
            .query_row(
                "SELECT content_hash
                 FROM latest_card_compilation
                 WHERE card_name = ?1",
                [card_name],
                |row| row.get(0),
            )
            .optional()?;
        Ok(hash)
    }

    pub fn latest_strict_compiled_scores(&self) -> Result<BTreeMap<String, f32>, Box<dyn Error>> {
        let mut stmt = self.conn.prepare(
            "SELECT card_name, similarity_score
             FROM latest_card_compilation
             WHERE parse_status = ?1
             ORDER BY card_name ASC",
        )?;
        let scores = stmt
            .query_map([ParseStatus::StrictCompiled.as_str()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, f32>(1)?))
            })?
            .collect::<Result<BTreeMap<String, f32>, _>>()?;
        Ok(scores)
    }

    /// Latest observations flagged `display_masks_semantics`, widest
    /// display-over-semantic gap first. Works on a read-only handle; a DB
    /// never synced by a build that records semantic-render scores is an
    /// error rather than an empty report.
    pub fn latest_display_masked_cards(&self) -> Result<Vec<DisplayMaskedCard>, Box<dyn Error>> {
        if !self.has_semantic_render_columns() {
            return Err("status DB has no semantic-render score columns; run sync_card_status_db with a build that records them first".into());
        }
        let mut stmt = self.conn.prepare(
            "SELECT cc.card_name,
                    cc.similarity_score,
                    cc.display_similarity_score,
                    cc.semantic_similarity_score,
                    cc.presentation_dependent_lines
             FROM latest_card_observation latest
             JOIN card_compilation cc ON cc.id = latest.compilation_id
             WHERE cc.display_masks_semantics = 1
               AND cc.display_similarity_score IS NOT NULL
               AND cc.semantic_similarity_score IS NOT NULL
             ORDER BY cc.display_similarity_score - cc.semantic_similarity_score DESC,
                      cc.card_name ASC",
        )?;
        let cards = stmt
            .query_map([], |row| {
                Ok(DisplayMaskedCard {
                    card_name: row.get(0)?,
                    similarity_score: row.get(1)?,
                    display_similarity_score: row.get(2)?,
                    semantic_similarity_score: row.get(3)?,
                    presentation_dependent_lines: row.get::<_, i64>(4)?.max(0) as usize,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(cards)
    }

    pub fn replace_tag_rows(
        &mut self,
        rows: &[TagImportRow],
    ) -> Result<TagImportSummary, Box<dyn Error>> {
        let tags = rows
            .iter()
            .map(|row| row.tag.clone())
            .collect::<BTreeSet<_>>();
        self.replace_tag_rows_for_tags(&tags.into_iter().collect::<Vec<_>>(), rows)
    }

    pub fn replace_tag_rows_for_tags(
        &mut self,
        tags: &[String],
        rows: &[TagImportRow],
    ) -> Result<TagImportSummary, Box<dyn Error>> {
        let tags = tags
            .iter()
            .map(|tag| tag.trim())
            .filter(|tag| !tag.is_empty())
            .map(ToOwned::to_owned)
            .collect::<BTreeSet<_>>();
        let tx = self.conn.transaction()?;

        {
            let mut delete = tx.prepare("DELETE FROM card_tagging WHERE tag = ?1")?;
            for tag in &tags {
                delete.execute([tag])?;
            }
        }

        let mut inserted = 0usize;
        {
            let mut insert =
                tx.prepare("INSERT OR IGNORE INTO card_tagging (card_name, tag) VALUES (?1, ?2)")?;
            for row in rows {
                inserted += insert.execute(params![row.card_name, row.tag])?;
            }
        }

        tx.commit()?;
        Ok(TagImportSummary {
            tags_replaced: tags.len(),
            rows_inserted: inserted,
        })
    }

    pub fn replace_oracle_tags(
        &mut self,
        tags: &[String],
    ) -> Result<OracleTagSyncSummary, Box<dyn Error>> {
        let tags = tags
            .iter()
            .map(|tag| tag.trim())
            .filter(|tag| !tag.is_empty())
            .map(ToOwned::to_owned)
            .collect::<BTreeSet<_>>();
        if tags.is_empty() {
            return Err("refusing to replace oracle_tag with an empty tag set".into());
        }

        let tx = self.conn.transaction()?;
        let existing_count: usize =
            tx.query_row("SELECT COUNT(*) FROM oracle_tag", [], read_sqlite_count)?;
        tx.execute("DELETE FROM oracle_tag", [])?;

        let mut inserted = 0usize;
        {
            let mut insert = tx.prepare("INSERT INTO oracle_tag (tag) VALUES (?1)")?;
            for tag in &tags {
                inserted += insert.execute([tag])?;
            }
        }

        tx.commit()?;
        Ok(OracleTagSyncSummary {
            tags_replaced: existing_count,
            rows_inserted: inserted,
        })
    }

    pub fn replace_registry_cards(
        &mut self,
        rows: &[RegistryCardRecord],
    ) -> Result<RegistrySyncSummary, Box<dyn Error>> {
        let normalized_rows = rows
            .iter()
            .filter_map(|row| {
                let normalized = normalize_lookup_name(&row.payload.name);
                if normalized.is_empty() {
                    return None;
                }
                let mut row = row.clone();
                row.payload.name = normalized;
                Some(row)
            })
            .collect::<Vec<_>>();
        if normalized_rows.is_empty() {
            return Err("refusing to replace registry cards with an empty row set".into());
        }

        let tx = self.conn.transaction()?;
        let mut existing_hashes = BTreeMap::new();
        {
            let mut stmt = tx.prepare("SELECT card_name, content_hash FROM registry_card")?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (name, hash) = row?;
                existing_hashes.insert(name, hash);
            }
        }

        let allowed_names = normalized_rows
            .iter()
            .map(|row| row.payload.name.clone())
            .collect::<BTreeSet<_>>();

        let mut inserted = 0usize;
        let mut updated = 0usize;
        let mut unchanged = 0usize;
        {
            let mut upsert = tx.prepare(
                "INSERT INTO registry_card (
                    card_name,
                    oracle_text,
                    raw_oracle_text,
                    parse_input,
                    raw_card_json,
                    mana_cost,
                    type_line,
                    power,
                    toughness,
                    loyalty,
                    defense,
                    layout,
                    content_hash,
                    updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
                ON CONFLICT(card_name) DO UPDATE SET
                    oracle_text = excluded.oracle_text,
                    raw_oracle_text = excluded.raw_oracle_text,
                    parse_input = excluded.parse_input,
                    raw_card_json = excluded.raw_card_json,
                    mana_cost = excluded.mana_cost,
                    type_line = excluded.type_line,
                    power = excluded.power,
                    toughness = excluded.toughness,
                    loyalty = excluded.loyalty,
                    defense = excluded.defense,
                    layout = excluded.layout,
                    content_hash = excluded.content_hash,
                    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
            )?;
            for row in &normalized_rows {
                match existing_hashes.get(&row.payload.name) {
                    None => inserted += 1,
                    Some(existing_hash) if existing_hash == &row.content_hash => unchanged += 1,
                    Some(_) => updated += 1,
                }
                let stored_oracle_text = strip_parenthetical_text(&row.payload.oracle_text);
                upsert.execute(params![
                    row.payload.name.as_str(),
                    stored_oracle_text,
                    row.payload.raw_oracle_text.as_str(),
                    row.payload.parse_input.as_str(),
                    row.raw_card_json.as_str(),
                    row.mana_cost.as_deref(),
                    row.type_line.as_deref(),
                    row.power.as_deref(),
                    row.toughness.as_deref(),
                    row.loyalty.as_deref(),
                    row.defense.as_deref(),
                    row.layout.as_deref(),
                    row.content_hash.as_str(),
                ])?;
            }
        }

        tx.execute_batch(
            "DROP TABLE IF EXISTS temp_allowed_registry_card;
             CREATE TEMP TABLE temp_allowed_registry_card (
                 card_name TEXT PRIMARY KEY
             );",
        )?;
        {
            let mut insert = tx.prepare(
                "INSERT OR IGNORE INTO temp_allowed_registry_card(card_name) VALUES (?1)",
            )?;
            for name in &allowed_names {
                insert.execute([name])?;
            }
        }
        let deleted: usize = tx.query_row(
            "SELECT COUNT(*)
             FROM registry_card
             WHERE NOT EXISTS (
                 SELECT 1
                 FROM temp_allowed_registry_card allowed
                 WHERE allowed.card_name = registry_card.card_name
             )",
            [],
            read_sqlite_count,
        )?;
        tx.execute(
            "DELETE FROM registry_card
             WHERE NOT EXISTS (
                 SELECT 1
                 FROM temp_allowed_registry_card allowed
                 WHERE allowed.card_name = registry_card.card_name
             )",
            [],
        )?;
        tx.execute("DROP TABLE temp_allowed_registry_card", [])?;
        tx.commit()?;

        Ok(RegistrySyncSummary {
            inserted,
            updated,
            unchanged,
            deleted,
        })
    }

    pub fn insert_missing_registry_cards(
        &mut self,
        rows: &[RegistryCardRecord],
    ) -> Result<MissingRegistrySyncSummary, Box<dyn Error>> {
        let normalized_rows = rows
            .iter()
            .filter_map(|row| {
                let normalized = normalize_lookup_name(&row.payload.name);
                if normalized.is_empty() {
                    return None;
                }
                let mut row = row.clone();
                row.payload.name = normalized;
                Some(row)
            })
            .collect::<Vec<_>>();
        if normalized_rows.is_empty() {
            return Err("refusing to sync registry cards with an empty row set".into());
        }

        let tx = self.conn.transaction()?;
        let mut existing_names = BTreeSet::new();
        {
            let mut stmt = tx.prepare("SELECT card_name FROM registry_card")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            for row in rows {
                existing_names.insert(row?);
            }
        }

        let mut inserted_names = Vec::new();
        let mut unchanged = 0usize;
        {
            let mut insert = tx.prepare(
                "INSERT INTO registry_card (
                    card_name,
                    oracle_text,
                    raw_oracle_text,
                    parse_input,
                    raw_card_json,
                    mana_cost,
                    type_line,
                    power,
                    toughness,
                    loyalty,
                    defense,
                    layout,
                    content_hash,
                    updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
            )?;
            for row in &normalized_rows {
                if existing_names.contains(&row.payload.name) {
                    unchanged += 1;
                    continue;
                }

                let stored_oracle_text = strip_parenthetical_text(&row.payload.oracle_text);
                insert.execute(params![
                    row.payload.name.as_str(),
                    stored_oracle_text,
                    row.payload.raw_oracle_text.as_str(),
                    row.payload.parse_input.as_str(),
                    row.raw_card_json.as_str(),
                    row.mana_cost.as_deref(),
                    row.type_line.as_deref(),
                    row.power.as_deref(),
                    row.toughness.as_deref(),
                    row.loyalty.as_deref(),
                    row.defense.as_deref(),
                    row.layout.as_deref(),
                    row.content_hash.as_str(),
                ])?;
                existing_names.insert(row.payload.name.clone());
                inserted_names.push(row.payload.name.clone());
            }
        }
        tx.commit()?;

        Ok(MissingRegistrySyncSummary {
            inserted_names,
            unchanged,
        })
    }

    pub fn prune_cards_not_in_names(
        &mut self,
        allowed_names: &[String],
    ) -> Result<CardPruneSummary, Box<dyn Error>> {
        let allowed_names = allowed_names
            .iter()
            .map(|name| normalize_lookup_name(name))
            .filter(|name| !name.is_empty())
            .collect::<BTreeSet<_>>();
        if allowed_names.is_empty() {
            return Err("refusing to prune against an empty canonical card set".into());
        }

        let tx = self.conn.transaction()?;
        tx.execute_batch(
            "DROP TABLE IF EXISTS temp_allowed_card_name;
             CREATE TEMP TABLE temp_allowed_card_name (
                 card_name TEXT PRIMARY KEY
             );",
        )?;

        {
            let mut insert =
                tx.prepare("INSERT OR IGNORE INTO temp_allowed_card_name(card_name) VALUES (?1)")?;
            for name in &allowed_names {
                insert.execute([name])?;
            }
        }

        let distinct_cards_deleted: usize = tx.query_row(
            "SELECT COUNT(DISTINCT card_name)
             FROM card_compilation
             WHERE NOT EXISTS (
                 SELECT 1
                 FROM temp_allowed_card_name allowed
                 WHERE allowed.card_name = card_compilation.card_name
             )",
            [],
            read_sqlite_count,
        )?;
        let compilation_rows_deleted: usize = tx.query_row(
            "SELECT COUNT(*)
             FROM card_compilation
             WHERE NOT EXISTS (
                 SELECT 1
                 FROM temp_allowed_card_name allowed
                 WHERE allowed.card_name = card_compilation.card_name
             )",
            [],
            read_sqlite_count,
        )?;
        let tag_rows_deleted: usize = tx.query_row(
            "SELECT COUNT(*)
             FROM card_tagging
             WHERE NOT EXISTS (
                 SELECT 1
                 FROM temp_allowed_card_name allowed
                 WHERE allowed.card_name = card_tagging.card_name
             )",
            [],
            read_sqlite_count,
        )?;

        tx.execute(
            "DELETE FROM latest_card_observation
             WHERE NOT EXISTS (
                 SELECT 1
                 FROM temp_allowed_card_name allowed
                 WHERE allowed.card_name = latest_card_observation.card_name
             )",
            [],
        )?;
        tx.execute(
            "DELETE FROM card_tagging
             WHERE NOT EXISTS (
                 SELECT 1
                 FROM temp_allowed_card_name allowed
                 WHERE allowed.card_name = card_tagging.card_name
             )",
            [],
        )?;
        tx.execute(
            "DELETE FROM card_compilation
             WHERE NOT EXISTS (
                 SELECT 1
                 FROM temp_allowed_card_name allowed
                 WHERE allowed.card_name = card_compilation.card_name
             )",
            [],
        )?;
        tx.execute("DROP TABLE temp_allowed_card_name", [])?;
        tx.commit()?;

        Ok(CardPruneSummary {
            distinct_cards_deleted,
            compilation_rows_deleted,
            tag_rows_deleted,
        })
    }

    pub fn prune_compilation_history_to_latest(
        &mut self,
    ) -> Result<CompilationHistoryCleanupSummary, Box<dyn Error>> {
        let tx = self.conn.transaction()?;
        let distinct_cards_retained: usize = tx.query_row(
            "SELECT COUNT(DISTINCT card_name) FROM card_compilation",
            [],
            read_sqlite_count,
        )?;
        let compilation_rows_deleted: usize = tx.query_row(
            "SELECT COUNT(*)
             FROM card_compilation
             WHERE id NOT IN (
                 SELECT compilation_id
                 FROM latest_card_observation
             )",
            [],
            read_sqlite_count,
        )?;

        tx.execute(
            "DELETE FROM card_compilation
             WHERE id NOT IN (
                 SELECT compilation_id
                 FROM latest_card_observation
             )",
            [],
        )?;
        tx.commit()?;

        Ok(CompilationHistoryCleanupSummary {
            distinct_cards_retained,
            compilation_rows_deleted,
        })
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    pub fn oracle_tags(&self) -> Result<Vec<String>, Box<dyn Error>> {
        let mut stmt = self
            .conn
            .prepare("SELECT tag FROM oracle_tag ORDER BY tag ASC")?;
        let tags = stmt
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        Ok(tags)
    }

    pub fn card_names_for_tag(&self, tag: &str) -> Result<Vec<String>, Box<dyn Error>> {
        let mut stmt = self.conn.prepare(
            "SELECT card_name
             FROM card_tagging
             WHERE tag = ?1
             ORDER BY card_name ASC",
        )?;
        let names = stmt
            .query_map([tag], |row| row.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        Ok(names)
    }

    /// Use raw records to preserve every face; the legacy parse_input stores only the front.
    pub fn registry_corpus_cards(&self) -> Result<Vec<crate::corpus::CorpusCard>, Box<dyn Error>> {
        let payloads = self.registry_card_payloads()?;
        let mut statement = self
            .conn
            .prepare("SELECT raw_card_json FROM registry_card WHERE card_name = ?1")?;
        payloads
            .into_iter()
            .map(|payload| {
                let raw: String = statement.query_row([&payload.name], |row| row.get(0))?;
                let card: Value = serde_json::from_str(&raw)?;
                crate::corpus::CorpusCard::from_record(payload, &card)
            })
            .collect()
    }

    pub fn registry_card_payloads(&self) -> Result<Vec<CardPayload>, Box<dyn Error>> {
        let mut stmt = self.conn.prepare(
            "SELECT card_name, oracle_text, raw_oracle_text, parse_input
             FROM registry_card
             ORDER BY card_name ASC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(CardPayload {
                    name: row.get(0)?,
                    parse_name: None,
                    oracle_text: row.get(1)?,
                    raw_oracle_text: row.get(2)?,
                    metadata_lines: Vec::new(),
                    parse_input: row.get(3)?,
                    other_face_name: None,
                    linked_face_layout: None,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn registry_card_count(&self) -> Result<usize, Box<dyn Error>> {
        let count =
            self.conn
                .query_row("SELECT COUNT(*) FROM registry_card", [], read_sqlite_count)?;
        Ok(count)
    }
}

pub fn read_tag_rows_from_research_csv_paths(
    paths: &[String],
) -> Result<Vec<TagImportRow>, Box<dyn Error>> {
    let mut rows = BTreeSet::new();
    for path in paths {
        let mut reader = csv::Reader::from_path(path)?;
        let headers = reader.headers()?.clone();
        let local_found_idx = header_index(&headers, "local_card_found")?;
        let local_name_idx = header_index(&headers, "local_card_name")?;
        let matched_tags_idx = header_index(&headers, "matched_tags")?;
        for record in reader.records() {
            let record = record?;
            if !record
                .get(local_found_idx)
                .unwrap_or("")
                .eq_ignore_ascii_case("yes")
            {
                continue;
            }

            let local_name = record.get(local_name_idx).unwrap_or("").trim();
            if local_name.is_empty() {
                continue;
            }

            let matched_tags = record.get(matched_tags_idx).unwrap_or("");
            for tag in split_tags(matched_tags) {
                rows.insert((local_name.to_string(), tag));
            }
        }
    }

    Ok(rows
        .into_iter()
        .map(|(card_name, tag)| TagImportRow { card_name, tag })
        .collect())
}

pub fn fetch_functional_oracle_tags_from_url(url: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let client = build_http_client()?;
    let html = client.get(url).send()?.error_for_status()?.text()?;
    read_functional_oracle_tags_from_html(&html)
}

impl TaggerClient {
    pub fn open(base_url: &str) -> Result<Self, Box<dyn Error>> {
        let client = build_http_client()?;
        let base_url = base_url.trim_end_matches('/').to_string();
        let html = client
            .get(format!("{base_url}/"))
            .send()?
            .error_for_status()?
            .text()?;
        let csrf_token = extract_meta_content(&html, "csrf-token")
            .ok_or_else(|| "missing csrf-token meta tag in Tagger HTML".to_string())?;
        Ok(Self {
            client,
            base_url,
            csrf_token,
        })
    }

    pub fn fetch_oracle_tag_page(
        &self,
        tag_slug: &str,
        page: usize,
    ) -> Result<TaggerTagPage, Box<dyn Error>> {
        let payload = serde_json::json!({
            "query": TAGGER_FETCH_ORACLE_CARD_TAG_QUERY,
            "operationName": "FetchOracleCardTagPage",
            "variables": {
                "slug": tag_slug,
                "type": "ORACLE_CARD_TAG",
                "page": page,
            }
        });
        let response: TaggerGraphqlResponse<TaggerTagBySlugData> = self
            .client
            .post(format!("{}/graphql", self.base_url))
            .header("X-CSRF-Token", &self.csrf_token)
            .header("Content-Type", "application/json")
            .json(&payload)
            .send()?
            .error_for_status()?
            .json()?;

        if let Some(error) = response.errors.and_then(|mut errors| errors.pop()) {
            return Err(format!("Tagger GraphQL error for tag '{tag_slug}': {error}").into());
        }

        let tag = response
            .data
            .and_then(|data| data.tag_by_slug)
            .ok_or_else(|| format!("Tagger did not return tag '{tag_slug}'"))?;
        let taggings = tag.taggings;
        let card_names = taggings
            .results
            .into_iter()
            .map(|result| {
                let candidate = result.subject_name.trim();
                if candidate.is_empty() {
                    result.card.name
                } else {
                    candidate.to_string()
                }
            })
            .collect();

        Ok(TaggerTagPage {
            total: taggings.total,
            per_page: taggings.per_page,
            card_names,
        })
    }
}

pub fn fetch_all_oracle_tag_card_names(
    client: &TaggerClient,
    tag_slug: &str,
) -> Result<Vec<String>, Box<dyn Error>> {
    let mut page = 1usize;
    let mut names = BTreeSet::new();

    loop {
        let result = client.fetch_oracle_tag_page(tag_slug, page)?;
        for name in result.card_names {
            let normalized = normalize_lookup_name(&name);
            if !normalized.is_empty() {
                names.insert(normalized);
            }
        }

        if result.total == 0 || page * result.per_page >= result.total {
            break;
        }
        page += 1;
    }

    Ok(names.into_iter().collect())
}

pub fn build_local_tag_rows(
    tag: &str,
    tagged_card_names: &[String],
    local_card_names: &BTreeSet<String>,
) -> Vec<TagImportRow> {
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();

    for name in tagged_card_names {
        let normalized = normalize_lookup_name(name);
        if !local_card_names.contains(&normalized) {
            continue;
        }
        if seen.insert((normalized.clone(), tag.to_string())) {
            rows.push(TagImportRow {
                card_name: normalized,
                tag: tag.to_string(),
            });
        }
    }

    rows
}

pub fn read_functional_oracle_tags_from_html(html: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let mut tags = BTreeSet::new();
    let mut cursor = html;

    while let Some(start) = cursor.find("<h2") {
        cursor = &cursor[start..];
        let Some(open_end) = cursor.find('>') else {
            break;
        };
        let after_open = &cursor[open_end + 1..];
        let Some(close) = after_open.find("</h2>") else {
            break;
        };

        let heading = decode_html_entities(strip_html_tags(&after_open[..close]));
        let remainder = &after_open[close + "</h2>".len()..];
        let next_heading = remainder.find("<h2").unwrap_or(remainder.len());
        let section_html = &remainder[..next_heading];

        if heading.trim().ends_with(" (functional)") {
            collect_oracle_tag_links(section_html, &mut tags);
        }

        cursor = remainder;
    }

    if tags.is_empty() {
        return Err("no functional oracle tags found in Scryfall tag docs".into());
    }

    Ok(tags.into_iter().collect())
}

fn build_http_client() -> Result<Client, Box<dyn Error>> {
    Ok(Client::builder()
        .cookie_store(true)
        .user_agent(format!("ironsmith/{}", env!("CARGO_PKG_VERSION")))
        .build()?)
}

fn extract_meta_content(html: &str, meta_name: &str) -> Option<String> {
    let needle = format!(r#"<meta name="{meta_name}" content=""#);
    let start = html.find(&needle)? + needle.len();
    let rest = &html[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

#[derive(Debug, serde::Deserialize)]
struct TaggerGraphqlResponse<T> {
    data: Option<T>,
    errors: Option<Vec<TaggerGraphqlError>>,
}

#[derive(Debug, serde::Deserialize)]
struct TaggerGraphqlError {
    message: String,
}

impl fmt::Display for TaggerGraphqlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

#[derive(Debug, serde::Deserialize)]
struct TaggerTagBySlugData {
    #[serde(rename = "tagBySlug")]
    tag_by_slug: Option<TaggerTagBySlug>,
}

#[derive(Debug, serde::Deserialize)]
struct TaggerTagBySlug {
    taggings: TaggerTaggingsResults,
}

#[derive(Debug, serde::Deserialize)]
struct TaggerTaggingsResults {
    #[serde(rename = "perPage")]
    per_page: usize,
    total: usize,
    results: Vec<TaggerTaggingResult>,
}

#[derive(Debug, serde::Deserialize)]
struct TaggerTaggingResult {
    #[serde(rename = "subjectName")]
    subject_name: String,
    card: TaggerCardResult,
}

#[derive(Debug, serde::Deserialize)]
struct TaggerCardResult {
    name: String,
}

fn header_index(headers: &StringRecord, header: &str) -> Result<usize, Box<dyn Error>> {
    headers
        .iter()
        .position(|candidate| candidate == header)
        .ok_or_else(|| format!("CSV is missing required '{header}' header").into())
}

fn split_tags(raw: &str) -> Vec<String> {
    raw.split([',', ';', '|'])
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn collect_oracle_tag_links(section_html: &str, tags: &mut BTreeSet<String>) {
    let mut cursor = section_html;
    while let Some(start) = cursor.find("<a ") {
        cursor = &cursor[start + 3..];
        let Some(open_end) = cursor.find('>') else {
            break;
        };
        let open_tag = &cursor[..open_end];
        let after_open = &cursor[open_end + 1..];
        let Some(close) = after_open.find("</a>") else {
            break;
        };
        let anchor_text = decode_html_entities(strip_html_tags(&after_open[..close]).trim());
        if !anchor_text.is_empty() && anchor_targets_oracle_tag(open_tag) {
            tags.insert(anchor_text);
        }
        cursor = &after_open[close + "</a>".len()..];
    }
}

fn anchor_targets_oracle_tag(open_tag: &str) -> bool {
    open_tag.contains("oracletag%3A")
        || open_tag.contains("oracletag:")
        || open_tag.contains("function%3A")
        || open_tag.contains("function:")
}

fn strip_html_tags(raw: &str) -> &str {
    raw.split('<').next().unwrap_or(raw)
}

fn decode_html_entities(raw: &str) -> String {
    raw.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn registry_payload(card: &Value) -> Option<CardPayload> {
    let input = RegistryCardInput::from_card(card, &BTreeSet::new())?;
    Some(tooling_registry_record(card, input).payload)
}

pub(crate) fn tooling_registry_record(
    card: &Value,
    input: RegistryCardInput,
) -> RegistryCardRecord {
    let RegistryCardInput {
        record,
        metadata_lines,
    } = input;
    let face = get_first_face(card);
    let parse_name = face
        .and_then(|value| value.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != record.name)
        .map(ToOwned::to_owned);

    let linked_face_layout = linked_face_layout_from_card(card);
    let other_face_name = linked_face_layout.and_then(|_| {
        get_second_face(card)
            .and_then(|value| value.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
    });
    RegistryCardRecord {
        payload: CardPayload {
            name: record.name,
            parse_name,
            oracle_text: record.oracle_text,
            raw_oracle_text: record.raw_oracle_text,
            metadata_lines,
            parse_input: record.parse_input,
            other_face_name,
            linked_face_layout,
        },
        raw_card_json: record.raw_card_json,
        mana_cost: record.mana_cost,
        type_line: record.type_line,
        power: record.power,
        toughness: record.toughness,
        loyalty: record.loyalty,
        defense: record.defense,
        layout: record.layout,
        content_hash: record.content_hash,
    }
}

fn parse_card(name: &str, parse_input: &str, allow_unsupported: bool) -> ParseAttempt {
    parse_trace::event(format!(
        "tool snapshot parse: card=\"{}\" allow_unsupported={} lines={}",
        name,
        allow_unsupported,
        parse_input.lines().count()
    ));
    let (result, parse_loss) = parse_loss::capture(|| {
        panic::catch_unwind(AssertUnwindSafe(|| {
            ironsmith_registry::compile_builder_to_runtime_definition(
                CompilerCardDefinitionBuilder::new(CardId::from_raw(FIXED_SNAPSHOT_CARD_ID), name),
                parse_input.to_string(),
                allow_unsupported,
            )
        }))
    });
    match result {
        Ok(Ok(definition)) => ParseAttempt {
            status: ParseStatus::StrictCompiled,
            parse_error: None,
            definition: Some(definition),
            parse_loss,
        },
        Ok(Err(err)) => ParseAttempt {
            status: ParseStatus::ParseFailed,
            parse_error: Some(format!("{err:?}")),
            definition: None,
            parse_loss,
        },
        Err(payload) => ParseAttempt {
            status: ParseStatus::ParseFailed,
            parse_error: Some(format!("panic: {}", panic_payload_to_string(payload))),
            definition: None,
            parse_loss,
        },
    }
}

fn panic_payload_to_string(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(msg) = payload.downcast_ref::<&str>() {
        return (*msg).to_string();
    }
    if let Some(msg) = payload.downcast_ref::<String>() {
        return msg.clone();
    }
    "unknown panic payload".to_string()
}

fn stable_compiled_definition_snapshot(definition: &CardDefinition) -> String {
    let mut sanitized = definition.clone();
    sanitized.card.id = CardId::from_raw(FIXED_SNAPSHOT_CARD_ID);
    sanitized.card.other_face = sanitized.card.other_face.map(|_| CardId::from_raw(2));
    normalize_debug_card_ids(&format!("{sanitized:#?}"))
}

fn normalize_debug_card_ids(snapshot: &str) -> String {
    let mut normalized = Vec::new();
    let mut lines = snapshot.lines().peekable();
    while let Some(line) = lines.next() {
        normalized.push(line.to_string());
        if !line.trim().ends_with("CardId(") {
            continue;
        }

        let Some(next_line) = lines.peek() else {
            continue;
        };
        let trimmed = next_line.trim();
        let Some(number) = trimmed.strip_suffix(',') else {
            continue;
        };
        if !number.chars().all(|ch| ch.is_ascii_digit()) {
            continue;
        }

        let indent_len = next_line.len().saturating_sub(next_line.trim_start().len());
        let indent = " ".repeat(indent_len);
        normalized.push(format!("{indent}{FIXED_SNAPSHOT_CARD_ID},"));
        lines.next();
    }
    normalize_inline_card_ids(&normalized.join("\n"))
}

fn normalize_inline_card_ids(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(idx) = rest.find("CardId(") {
        let (prefix, after_prefix) = rest.split_at(idx);
        out.push_str(prefix);

        let after_marker = &after_prefix["CardId(".len()..];
        let digit_len = after_marker
            .chars()
            .take_while(|ch| ch.is_ascii_digit())
            .map(char::len_utf8)
            .sum::<usize>();
        if digit_len == 0 || !after_marker[digit_len..].starts_with(')') {
            out.push_str("CardId(");
            rest = after_marker;
            continue;
        }

        out.push_str(&format!("CardId({FIXED_SNAPSHOT_CARD_ID})"));
        rest = &after_marker[digit_len + 1..];
    }
    out.push_str(rest);
    out
}

fn get_second_face(card: &Value) -> Option<&Value> {
    card.get("card_faces")
        .and_then(Value::as_array)
        .and_then(|faces| faces.get(1))
}

pub(crate) fn build_card_payload_for_face(card: &Value, face_index: usize) -> Option<CardPayload> {
    let faces = card.get("card_faces")?.as_array()?;
    let face = faces.get(face_index)?;
    let name = face.get("name")?.as_str()?.trim();
    if name.is_empty() {
        return None;
    }

    let raw_oracle_text = face
        .get("oracle_text")
        .and_then(value_to_string)
        .unwrap_or_default()
        .trim()
        .to_string();
    let oracle_text = strip_parenthetical_text(&raw_oracle_text);
    let metadata_lines = face_metadata_lines(card, face);

    let linked_face_layout = linked_face_layout_from_card(card);
    let other_face_name = linked_face_layout.and_then(|_| {
        faces
            .iter()
            .enumerate()
            .find(|(idx, _)| *idx != face_index)
            .and_then(|(_, other_face)| other_face.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
    });

    Some(CardPayload {
        name: name.to_string(),
        parse_name: None,
        oracle_text,
        parse_input: build_parse_input(&metadata_lines, &raw_oracle_text),
        raw_oracle_text,
        metadata_lines,
        other_face_name,
        linked_face_layout,
    })
}

fn linked_face_layout_from_card(card: &Value) -> Option<LinkedFaceLayout> {
    match card.get("layout").and_then(Value::as_str).map(str::trim) {
        Some("transform") => Some(LinkedFaceLayout::TransformLike),
        Some("split") => Some(LinkedFaceLayout::Split),
        Some("flip") => Some(LinkedFaceLayout::Flip),
        _ => None,
    }
}

fn decorate_definition_from_payload(definition: &mut CardDefinition, payload: &CardPayload) {
    let Some(layout) = payload.linked_face_layout else {
        return;
    };
    if layout == LinkedFaceLayout::None {
        return;
    }

    definition.card.linked_face_layout = layout;
    // Tooling links only Scryfall `transform` cards as TransformLike
    // (`linked_face_layout_from_card`), i.e. transforming DFCs.
    definition.card.transforming_dfc = layout == LinkedFaceLayout::TransformLike;
    if let Some(other_face_name) = payload.other_face_name.as_ref() {
        definition.card.other_face_name = Some(other_face_name.clone());
        if definition.card.other_face.is_none() {
            definition.card.other_face = Some(CardId::new());
        }
    }
}

fn definition_from_payload(
    payload: &CardPayload,
    card_id: CardId,
    allow_unsupported: bool,
) -> Result<CardDefinition, String> {
    // Snapshot workers run concurrently; keep policy explicit for both attempts.
    let parse_name = payload.parse_name.as_deref().unwrap_or(&payload.name);
    let builder = CompilerCardDefinitionBuilder::new(card_id, parse_name);
    parse_trace::event(format!(
        "payload compile: card=\"{}\" input=parse_input lines={}",
        payload.name,
        payload.parse_input.lines().count()
    ));
    let mut definition = match ironsmith_registry::compile_builder_to_runtime_definition(
        builder.clone(),
        payload.parse_input.clone(),
        allow_unsupported,
    ) {
        Ok(definition) => definition,
        // A strict result must cover the complete metadata-bearing input.
        Err(err) if !allow_unsupported => return Err(err.to_string()),
        Err(parse_input_err) => {
            parse_trace::event(format!(
                "payload compile: parse_input failed: {parse_input_err}; trying oracle text"
            ));
            parse_loss::record(
                "oracle_only_fallback",
                format!("parse input failed before oracle text fallback: {parse_input_err}"),
            );
            ironsmith_registry::compile_builder_to_runtime_definition(
                builder,
                payload.oracle_text.clone(),
                allow_unsupported,
            )
            .map_err(|oracle_err| {
                format!("{parse_input_err}; oracle-only fallback also failed: {oracle_err}")
            })?
        }
    };
    decorate_definition_from_payload(&mut definition, payload);
    Ok(definition)
}

/// Strictly compile one canonical catalog payload into its runtime definition.
///
/// This is the compiler-owning boundary used by integration products that need
/// on-demand test fixtures without embedding parser behavior in the engine.
pub fn compile_runtime_definition_from_payload(
    payload: &CardPayload,
) -> Result<CardDefinition, String> {
    panic::catch_unwind(AssertUnwindSafe(|| {
        definition_from_payload(payload, CardId::new(), false)
    }))
    .map_err(|payload| format!("panic: {}", panic_payload_to_string(payload)))?
}

fn parse_card_payload(payload: &CardPayload, allow_unsupported: bool) -> ParseAttempt {
    let (result, parse_loss) = parse_loss::capture(|| {
        panic::catch_unwind(AssertUnwindSafe(|| {
            definition_from_payload(
                payload,
                CardId::from_raw(FIXED_SNAPSHOT_CARD_ID),
                allow_unsupported,
            )
        }))
    });
    match result {
        Ok(Ok(definition)) => ParseAttempt {
            status: ParseStatus::StrictCompiled,
            parse_error: None,
            definition: Some(definition),
            parse_loss,
        },
        Ok(Err(err)) => ParseAttempt {
            status: ParseStatus::ParseFailed,
            parse_error: Some(err),
            definition: None,
            parse_loss,
        },
        Err(payload) => ParseAttempt {
            status: ParseStatus::ParseFailed,
            parse_error: Some(format!("panic: {}", panic_payload_to_string(payload))),
            definition: None,
            parse_loss,
        },
    }
}

fn parse_card_payload_with_fallback(payload: &CardPayload) -> ParseAttempt {
    parse_with_fallback(|allow_unsupported| parse_card_payload(payload, allow_unsupported))
}

fn parse_with_fallback(mut parse: impl FnMut(bool) -> ParseAttempt) -> ParseAttempt {
    let strict_attempt = parse(false);
    if strict_attempt.status == ParseStatus::StrictCompiled {
        return strict_attempt;
    }
    let strict_error = strict_attempt.parse_error.clone();
    let allow_attempt = parse(true);
    if allow_attempt.status == ParseStatus::StrictCompiled {
        let mut parse_loss = allow_attempt.parse_loss;
        parse_loss.push_reason(
            "allow_unsupported_fallback",
            strict_error
                .as_deref()
                .unwrap_or("strict parse failed before allow-unsupported fallback"),
        );
        return ParseAttempt {
            status: ParseStatus::CompiledWithAllowUnsupported,
            parse_error: None,
            definition: allow_attempt.definition,
            parse_loss,
        };
    }
    ParseAttempt {
        status: ParseStatus::ParseFailed,
        parse_error: strict_error,
        definition: None,
        parse_loss: strict_attempt.parse_loss,
    }
}

pub fn compile_definition_from_payload(payload: &CardPayload) -> Result<CardDefinition, String> {
    // Dungeon cards (CR 309) begin outside the game; make their compiled
    // rooms available to any game built from compiled cards.
    // Builtin initialization is not part of the requested card's parse trace.
    // A nested capture preserves the outer trace while isolating dungeon lines.
    let dungeons = if parse_trace::is_enabled() {
        parse_trace::capture(ironsmith_registry::register_builtin_dungeons).0
    } else {
        ironsmith_registry::register_builtin_dungeons()
    };
    if let Err(error) = dungeons {
        parse_trace::event(format!("dungeon cards failed to compile: {error}"));
    }
    definition_from_payload(payload, CardId::new(), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crew_marker_guard_ignores_names_but_requires_actual_crew_semantics() {
        // Pure snapshot/guard checks: no card definition or Oracle compiler is used.
        for (name, oracle, compiled, missing) in [
            ("Fixture Crew", "Fixture Crew enters.", "This creature enters.", false),
            ("Fixture Crew", "Fixture Crew has crew 3.", "This creature has another ability.", true),
            ("Fixture Crew", "Fixture Crew has crew 3.", "Fixture Crew has another ability.", true),
            ("Fixture Crew", "Crew 3", "Crew 3", false),
            ("Fixture Crew", "Whenever this creature crews a Vehicle, draw a card.", "Whenever this creature becomes tapped, draw a card.", true),
            ("Crew", "Crew 3", "Flying", true),
            ("Fixture Crewman", "Fixture Crewman attacks.", "This creature attacks.", false),
        ] {
            let mut snapshot = CompilationSnapshot::from_definition_result(
                name, oracle, ParseStatus::StrictCompiled, None, None,
                &parse_loss::ParseLossReport::default(),
            );
            snapshot.compiled_text = Some(compiled.into());
            assert_eq!(authoritative_semantic_marker_parse_error(&snapshot).as_deref(),
                missing.then_some("compiled text dropped required semantic marker: crew"),
                "{name}: {oracle} -> {compiled}");
        }
    }

    use ironsmith::compiled_text::debug_compiled_lines;
    use ironsmith::semantic_compare::{compare_card_semantics_scored, report_embedding_config};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time")
            .as_nanos();
        env::temp_dir().join(format!("ironsmith-{name}-{nanos}.sqlite3"))
    }

    #[test]
    fn compound_activation_frequency_is_normalized_into_typed_clauses_for_scoring() {
        let oracle = "{0}: Add X mana in any combination of {U} and/or {R}, where X is this creature's power. Activate only during your turn and only once each turn.";
        let normalized = normalized_oracle_source_lines(oracle).join("\n");

        assert_eq!(
            normalized,
            "{0}: Add X mana in any combination of {U} and/or {R}, where X is this creature's power. Activate only during your turn. Activate only once each turn."
        );
        let (_, _, score, _, mismatch) = compare_card_semantics_scored(
            "Compound Activation Fixture",
            &normalized,
            &[oracle.to_string()],
            report_embedding_config(),
        );
        assert_eq!(score, 1.0);
        assert!(!mismatch);

        let unrelated = "Draw a card and only once each turn create a Treasure token.";
        assert_eq!(normalize_canonical_oracle_line(unrelated), unrelated);
    }

    #[test]
    fn exact_multiline_effects_with_reminder_text_score_as_exact() {
        let oracle = "Put a shield counter on target creature.\nScry 1.";
        let raw_oracle = "Put a shield counter on target creature. (If it would be dealt damage or destroyed, remove a shield counter from it instead.)\nScry 1.";
        let payload = CardPayload {
            name: "Shield and Scry Fixture".to_string(),
            parse_name: None,
            oracle_text: oracle.to_string(),
            raw_oracle_text: raw_oracle.to_string(),
            metadata_lines: vec!["Mana cost: {W}".to_string(), "Type: Instant".to_string()],
            parse_input: build_parse_input(
                &["Mana cost: {W}".to_string(), "Type: Instant".to_string()],
                raw_oracle,
            ),
            other_face_name: None,
            linked_face_layout: None,
        };

        let grouped_compiled_comparison = compare_card_semantics_scored(
            &payload.name,
            oracle,
            &[oracle.to_string()],
            report_embedding_config(),
        );
        let snapshot = compile_authoritative_snapshot_from_payload(&payload);

        assert_eq!(grouped_compiled_comparison.2, 1.0);
        assert!(!grouped_compiled_comparison.4);
        assert_eq!(snapshot.parse_status, ParseStatus::StrictCompiled);
        assert_eq!(snapshot.normalized_oracle_text, oracle);
        assert_eq!(snapshot.compiled_text.as_deref(), Some(oracle));
        assert_eq!(
            snapshot.similarity_score, 1.0,
            "identical normalized oracle and compiled text must score exactly"
        );
        assert!(!snapshot.semantic_mismatch);
    }

    #[test]
    fn normalize_debug_card_ids_replaces_nested_generated_ids() {
        let snapshot = "\
CardDefinition {
    card: Card {
        id: CardId(
            1,
        ),
    },
    token: CardDefinition {
        card: Card {
            id: CardId(
                2368,
            ),
        },
    },
}";

        let normalized = normalize_debug_card_ids(snapshot);

        assert!(normalized.contains("            1,"));
        assert!(
            !normalized.contains("2368"),
            "generated nested card ids should not affect snapshot hashes"
        );
    }

    #[test]
    fn normalize_debug_card_ids_replaces_inline_generated_ids() {
        let snapshot = "parse failed: Effect(CreateTokenEffect { token: CardDefinition { card: Card { id: CardId(1520), name: \"Wizard\" } } }); oracle-only fallback also failed: CardId(1522)";

        let normalized = normalize_debug_card_ids(snapshot);

        assert!(!normalized.contains("1520"));
        assert!(!normalized.contains("1522"));
        assert_eq!(normalized.matches("CardId(1)").count(), 2);
    }

    fn lightning_bolt_payload() -> CardPayload {
        CardPayload {
            name: "Lightning Bolt".to_string(),
            parse_name: None,
            oracle_text: "Lightning Bolt deals 3 damage to any target.".to_string(),
            raw_oracle_text: "Lightning Bolt deals 3 damage to any target.".to_string(),
            metadata_lines: vec!["Mana cost: {R}".to_string(), "Type: Instant".to_string()],
            parse_input:
                "Mana cost: {R}\nType: Instant\nLightning Bolt deals 3 damage to any target."
                    .to_string(),
            other_face_name: None,
            linked_face_layout: None,
        }
    }

    fn unsupported_policy_payload() -> CardPayload {
        // Deliberately invented rules text keeps this policy test independent
        // of which real mechanics the compiler learns to support next.
        let oracle_text = "Draw a card.\nFrobnicate the moon.";
        let metadata_lines = vec!["Type: Sorcery".to_string()];
        CardPayload {
            name: "Unsupported Policy Fixture".to_string(),
            parse_name: None,
            oracle_text: oracle_text.to_string(),
            raw_oracle_text: oracle_text.to_string(),
            parse_input: build_parse_input(&metadata_lines, oracle_text),
            metadata_lines,
            other_face_name: None,
            linked_face_layout: None,
        }
    }

    #[test]
    fn snapshot_policy_keeps_public_compilers_strict() {
        let payload = unsupported_policy_payload();
        let strict = compile_strict_snapshot_from_payload(&payload);

        assert_eq!(strict.parse_status, ParseStatus::ParseFailed);
        assert!(strict.parse_error.is_some());
        assert!(strict.compiled_text.is_none());
        assert!(strict.compiled_card_definition.is_none());
        assert!(compile_runtime_definition_from_payload(&payload).is_err());
        assert!(compile_definition_from_payload(&payload).is_err());
    }

    #[test]
    fn snapshot_policy_strict_only_retains_authoritative_validation() {
        let mut payload = lightning_bolt_payload();
        // Keep valid parser input but supply an oracle requirement missing from
        // its output, independently of which parser bugs have been fixed.
        payload.oracle_text = "Target player reveals their hand.".to_string();
        payload.raw_oracle_text = payload.oracle_text.clone();
        assert_eq!(
            compile_snapshot_from_payload(&payload).parse_status,
            ParseStatus::StrictCompiled
        );

        let strict = compile_strict_snapshot_from_payload(&payload);
        let authoritative = compile_authoritative_snapshot_from_payload(&payload);
        for snapshot in [&strict, &authoritative] {
            assert_eq!(snapshot.parse_status, ParseStatus::ParseFailed);
            assert_eq!(
                snapshot.parse_error.as_deref(),
                Some("compiled text dropped required semantic marker: reveals-hand")
            );
            assert!(snapshot.compiled_text.is_none());
            assert!(snapshot.compiled_card_definition.is_none());
            assert_eq!(snapshot.similarity_score, 0.0);
            assert_eq!(snapshot.content_hash, snapshot.compute_content_hash());
        }
        assert_eq!(strict.content_hash, authoritative.content_hash);
    }

    #[test]
    fn strict_coverage_preserves_typed_operands_and_linked_effects() {
        let cases = [
            ("Land", "This land enters tapped unless you control a Dimension.", "dimension"),
            ("Land", "{T}: Add one mana of any color. Spend this mana only to cast a Cleric, Rogue, Warrior, or Wizard spell or to activate an ability of a Cleric, Rogue, Warrior, or Wizard.", "a cleric, rogue, warrior, or wizard spell"),
            ("Sorcery", "Create a 3/1 black Mindless-One creature token.", "mindless-one"),
            ("Creature", "Whenever a creature you control enters, if it emerged, draw two cards, then discard a card.", "emerge"),
            ("Creature", "Whenever this creature attacks, the next spell you cast this turn costs {1} less to cast.", "next spell"),
            ("Artifact", "{T}: Add {C}{C}. Spend this mana only to cast artifact spells or activate abilities of artifacts.", "activate abilities of artifacts"),
            ("Creature", "{T}: Add {C}. Spend this mana only to activate abilities of artifacts.", "activate abilities of artifacts"),
            ("Creature", "When this creature enters, you may cast target instant, sorcery, or artifact card from your graveyard without paying its mana cost. If an instant or sorcery spell cast this way would be put into your graveyard, exile it instead.", "instant or sorcery spell cast this way"),
            ("Creature", "When this creature enters, you may search your library for exactly two cards not named Trial Witness that have different names. If you do, reveal those cards. An opponent chooses one of them. Put the chosen card into your hand and the other into your graveyard, then shuffle.", "an opponent chooses one of them"),
        ];
        for (kind, oracle, expected) in cases {
            let payload = registry_payload(&serde_json::json!({
                "name": "Trial Witness", "type_line": kind, "oracle_text": oracle
            })).unwrap();
            let snapshot = ironsmith_compiler::word_claims::with_enforcement_options(true, true, || {
                compile_strict_snapshot_from_payload(&payload)
            });
            assert_eq!(snapshot.parse_status, ParseStatus::StrictCompiled,
                "{oracle} failed with {:?}", snapshot.parse_error);
            let text = snapshot.compiled_text.unwrap();
            assert!(text.to_lowercase().contains(expected), "{oracle} rendered as {text}");
        }
    }

    #[test]
    fn strict_coverage_preserves_linked_instruction_surfaces() {
        // Alternate names, quantities and costs ensure the renderers follow
        // the compiled operands on both the display and poisoned audit paths.
        let cases = [
            ("Creature", "Whenever a permanent you control is turned face up, you may return this card from your graveyard to the battlefield face up or face down.", "return this card from your graveyard to the battlefield face up or face down"),
            ("Creature", "When this creature enters, any opponent may have it deal 3 damage to them. If a player does, sacrifice this creature.", "any opponent may have it deal 3 damage"),
            ("Sorcery", "For each creature, its controller sacrifices it unless they pay X life.", "its controller sacrifices it"),
            ("Sorcery", "You gain X life if {G} was spent to cast this spell and X life if {W} was spent to cast this spell.", "and X life if {W}"),
            ("Enchantment", "At the beginning of each player's upkeep, destroy target nonartifact creature that player controls of their choice. It can't be regenerated.", "that player controls of their choice"),
            ("Instant", "You may cast up to two instant and/or sorcery spells with total mana value 5 or less from your graveyard and/or hand without paying their mana costs. If those spells would be put into your graveyard, exile them instead. Exile Trial Witness.", "total mana value 5 or less"),
            ("Creature", "At the beginning of your end step, each player may put three +1/+1 counters on a creature they control. Goad each creature that had counters put on it this way.", "three +1/+1 counters on a creature they control"),
            ("Artifact — Equipment", "{0}: Until end of turn, this permanent becomes a 4/4 Spirit artifact creature that's no longer an Equipment. Activate only if you control no creatures.", "becomes a 4/4 Spirit artifact creature that's no longer an Equipment"),
        ];
        for (kind, oracle, expected) in cases {
            let payload = registry_payload(&serde_json::json!({
                "name": "Trial Witness", "type_line": kind, "oracle_text": oracle
            })).unwrap();
            let snapshot = ironsmith_compiler::word_claims::with_enforcement_options(true, true, || {
                compile_strict_snapshot_from_payload(&payload)
            });
            assert_eq!(snapshot.parse_status, ParseStatus::StrictCompiled,
                "{oracle} failed with {:?}", snapshot.parse_error);
            assert_eq!(snapshot.presentation_dependent_lines, 0, "{oracle}");
            assert!(snapshot.compiled_text.as_deref().unwrap().contains(expected),
                "{oracle} rendered as {:?}", snapshot.compiled_text);
            for score in [snapshot.semantic_similarity_score, snapshot.display_similarity_score] {
                assert!(score.is_some_and(|s| s >= 0.99), "{oracle} scored {score:?}");
            }
        }
    }

    #[test]
    fn graveyard_conditions_preserve_single_and_conjunctive_requirements() {
        for oracle in [
            "This creature has first strike and trample as long as an instant card and a sorcery card are in your graveyard.",
            "This creature has flying as long as an artifact card is in your graveyard.",
        ] {
            assert_exact_card_scores("Creature", oracle);
        }
    }

    #[test]
    fn linked_counts_and_restrictions_keep_their_references() {
        for (kind, oracle) in [
            ("Instant", "Choose any number of target creatures. Each of those creatures gains persist until end of turn."),
            ("Artifact", "{2}: Choose target creature. Put three +1/+1 counters, a flying counter, a vigilance counter, and a lifelink counter on that creature."),
            ("Sorcery", "Amass Orcs 2, then target player mills X cards, where X is the amassed Army's power."),
            ("Instant", "All combat damage that would be dealt to you this turn is dealt to target attacking creature instead."),
            ("Sorcery", "Creatures you control get +3/+0 until end of turn. Warrior creatures you control gain lifelink until end of turn."),
        ] {
            assert_exact_card_scores(kind, oracle);
        }
    }

    #[test]
    fn linked_actions_keep_their_subjects_and_durations() {
        for (kind, oracle) in [
            ("Sorcery", "Exile the top three cards of your library. You may play cards exiled this way until the end of your next turn."),
            ("Enchantment", "Whenever you attack, each opponent loses life equal to the number of creatures attacking them."),
            ("Artifact Creature", "Kicker {2}\nIf this creature was kicked, it enters with a +1/+1 counter on it for each nonbasic land your opponents control."),
            ("Artifact", "{2}: The next time an instant or sorcery spell would deal damage to you this turn, that spell deals that damage to its controller instead."),
            ("Creature", "{T}: Add two mana in any combination of colors. Spend this mana only to cast a Dinosaur spell or activate an ability of a Dinosaur source."),
        ] {
            assert_exact_card_scores(kind, oracle);
        }
    }

    #[test]
    fn static_and_triggered_readings_preserve_both_scores() {
        for (kind, oracle) in [
            ("Artifact", "If a creature with a charge counter on it attacks, all creatures with charge counters on them attack if able."),
            ("Artifact", "Whenever an instant or sorcery spell is cast during your turn, this artifact deals damage to any target equal to 2 plus the number of instant and sorcery spells cast before that spell this turn."),
            ("Instant", "Choose target nonland permanent. Its owner may put it on top of their library. If they do, Trial Witness deals 3 damage to them. If they didn't put the card on top of their library, they put it on the bottom."),
            ("Creature", "Whenever another nontoken creature you control dies, if its mana value was 1 or greater, you may remove that many charge counters from this creature. If you do, return that card to the battlefield under its owner's control."),
            ("Enchantment", "Spells and abilities can't be countered."),
            ("Creature", "As long as this card is in your graveyard and you control a Forest, creatures you control have haste."),
        ] {
            assert_exact_card_scores(kind, oracle);
        }
    }

    #[test]
    fn linked_library_permissions_and_counted_sets_render_exactly() {
        for (kind, oracle) in [
            ("Instant", "Creatures you control get +3/+1 until end of turn. Blue creatures you control also gain flying until end of turn."),
            ("Instant", "Change the target of target spell that targets only a player. The new target must be a player."),
            ("Creature", "Whenever a source deals damage to this creature, that source's controller exiles a card from their hand at random. If it's a land card, you may put it onto the battlefield under your control. Otherwise, you may cast it without paying its mana cost."),
            ("Sorcery", "Tap X target creatures. They don't untap during their controllers' next untap steps."),
            ("Instant", "Trial Witness deals damage to target creature equal to the total number of instant and sorcery cards you own in exile and in your graveyard."),
            ("Creature", "Ward—Waterbend {3}."),
            ("Sorcery", "Exile an instant or sorcery card with mana value 3 or less from your graveyard at random. You may cast it without paying its mana cost. If that spell would be put into a graveyard, exile it instead."),
            ("Creature", "When this creature enters, you may search your library for a basic land card or Cave card, reveal it, then shuffle and put that card on top."),
            ("Creature", "When this creature enters, create a number of 1/1 black Rat creature tokens equal to the number of opponents you have."),
            ("Creature", "{7}: Up to two target creatures each get +2/+2 and gain flying until end of turn."),
            ("Land", "If you control two or more other lands, this land enters tapped.\n{T}: Add {W}."),
            ("Sorcery", "Look at the top five cards of your library. You may put a land card from among them onto the battlefield tapped. Put the rest on the bottom of your library in a random order."),
            ("Creature", "Whenever you cast an instant or sorcery spell, this creature gets +1/+1 until end of turn. If five or more mana was spent to cast that spell, create a token that's a copy of this creature."),
            ("Creature", "Whenever this creature attacks, reveal the top card of your library. You may cast it without paying its mana cost if its mana value is odd. If you don't cast it, draw a card."),
            ("Creature", "Whenever this creature deals combat damage to a player, exile the top card of each player's library. Until end of turn, you may play one of those cards. If you cast a spell this way, pay life equal to its mana value rather than paying its mana cost."),
        ] {
            assert_exact_card_scores(kind, oracle);
        }
    }

    fn assert_exact_card_scores(kind: &str, oracle: &str) {
        let payload = registry_payload(&serde_json::json!({
            "name": "Trial Witness", "type_line": kind, "oracle_text": oracle
        }))
        .unwrap();
        let snapshot = compile_strict_snapshot_from_payload(&payload);
        assert_eq!(
            snapshot.parse_status,
            ParseStatus::StrictCompiled,
            "{oracle} {:?}",
            snapshot.parse_error
        );
        assert_eq!(snapshot.presentation_dependent_lines, 0, "{oracle}");
        assert_eq!(
            snapshot.display_similarity_score,
            Some(1.0),
            "{oracle} {:?}",
            snapshot.compiled_text
        );
        assert_eq!(snapshot.semantic_similarity_score, Some(1.0), "{oracle}");
    }

    #[test]
    fn strict_coverage_preserves_named_grantor() {
        let oracle = r#"Enchant creature
Enchanted creature can't attack or block and has "{5}: Trial Witness's controller sacrifices it and draws a card. Activate only as a sorcery.""#;
        let payload = registry_payload(&serde_json::json!({
            "name": "Trial Witness", "type_line": "Enchantment — Aura", "oracle_text": oracle
        })).unwrap();
        let snapshot = compile_strict_snapshot_from_payload(&payload);
        assert_eq!(snapshot.parse_status, ParseStatus::StrictCompiled, "{:?}", snapshot.parse_error);
        assert_eq!(snapshot.compiled_text.as_deref(), Some(oracle));
        assert_eq!(snapshot.semantic_similarity_score, Some(1.0));
        assert_eq!(snapshot.presentation_dependent_lines, 0);
    }

    #[test]
    #[ignore = "requires the local cards.json corpus"]
    fn strict_coverage_preserves_both_corpus_scores() {
        let cases = [
            ("Hold for Ransom", 1f32, 1f32),
            ("Bogbrew Witch", 1f32, 1f32),
            ("Dragonstorm Forecaster", 1f32, 1f32),
            ("Sheoldred's Restoration", 1f32, 1f32),
            ("Druidic Ritual", 1f32, 1f32),
            ("Temporal Extortion", 1f32, 1f32),
            ("Kaito, Bane of Nightmares", 0.998032689f32, 0.998032689f32),
            ("Massimo, the Magician", 1f32, 1f32),
            ("Eumidian Wastewaker", 1f32, 1f32),
            ("Dash Hopes", 1f32, 1f32),
            ("Fecund Greenshell", 1f32, 1f32),
            ("Familiar Ground", 1f32, 1f32),
            ("Court of Vantress", 1f32, 1f32),
            ("Challenger Troll", 1f32, 1f32),
            ("Blood-Chin Fanatic", 1f32, 1f32),
            ("Syr Vondam, Sunstar Exemplar", 1f32, 1f32),
            ("Athreos, Shroud-Veiled", 1f32, 1f32),
            ("Bazaar of Wonders", 1f32, 1f32),
            ("Lich Lord of Unx", 1f32, 1f32),
            ("Dying Wish", 1f32, 1f32),
            ("Treasure Chest", 1f32, 1f32),
            ("Treacherous Urge", 1f32, 1f32),
            ("Animal Friend", 1f32, 1f32),
            ("Drop of Honey", 1f32, 1f32),
            ("Porphyry Nodes", 1f32, 1f32),
            ("Pact of the Serpent", 1f32, 1f32),
            ("Forsaken Wastes", 1f32, 1f32),
            ("Reality Smasher", 1f32, 1f32),
            ("Myth Unbound", 1f32, 1f32),
            ("Tezzeret, Agent of Bolas", 1f32, 1f32),
            ("Delif's Cube", 1f32, 1f32),
            ("Gurzigost", 1f32, 1f32),
            ("Cosima, God of the Voyage // The Omenkeel", 1f32, 1f32),
            ("Michelangelo, Mutant BFF", 1f32, 1f32),
            ("Vivien, Champion of the Wilds", 1f32, 1f32),
            ("Battlefront Krushok", 1f32, 1f32),
            ("Unyielding Gatekeeper", 1f32, 1f32),
            ("Yuan Shao, the Indecisive", 1f32, 1f32),
            ("Flopsie, Bumi's Buddy", 1f32, 1f32),
            ("Machine God's Effigy", 0.993426204f32, 1f32),
            ("Curse Artifact", 0.998002648f32, 0.998002648f32),
            ("Etrata, Deadly Fugitive", 1f32, 1f32),
            // Subtype-changing copies and explicit move-result references
            // must keep their longer wording on both surfaces.
            ("Imposter Mech", 1f32, 1f32),
            ("Parcelbeast", 1f32, 1f32),
            ("Risen Reef", 1f32, 1f32),
            ("Scholar of New Horizons", 1f32, 1f32),
            ("Skyclave Aerialist // Skyclave Invader", 1f32, 1f32),
            ("Wickerfolk Thresher", 1f32, 1f32),
        ];
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../cards.json");
        let names = cases.iter().map(|(name, _, _)| name.to_string()).collect::<Vec<_>>();
        let cards = load_card_payloads_by_names(path, &names).unwrap();
        for (name, semantic, display) in cases {
            for payload in &cards[&normalize_lookup_name(name)] {
                let result = compile_strict_snapshot_from_payload(payload);
                assert_eq!(result.parse_status, ParseStatus::StrictCompiled,
                    "{name} failed with {:?}", result.parse_error);
                assert!(!result.parse_lossy, "{name}");
                assert_eq!(result.presentation_dependent_lines, 0, "{name}");
                assert!(result.semantic_similarity_score >= Some(semantic),
                    "{name} scored {:?} on audit", result.semantic_similarity_score);
                assert!(result.display_similarity_score >= Some(display),
                    "{name} scored {:?} on display", result.display_similarity_score);
            }
        }
    }

    #[test]
    fn snapshot_policy_strict_only_preserves_supported_results() {
        let payload = lightning_bolt_payload();
        let strict = compile_strict_snapshot_from_payload(&payload);
        let authoritative = compile_authoritative_snapshot_from_payload(&payload);
        assert_eq!(strict.parse_status, ParseStatus::StrictCompiled);
        assert_eq!(strict.content_hash, authoritative.content_hash);
    }

    #[test]
    fn snapshot_policy_rejects_unsupported_placeholders_even_when_allowed() {
        let payload = unsupported_policy_payload();
        let strict = parse_card_payload(&payload, false);
        let lenient = parse_card_payload(&payload, true);
        assert_eq!(strict.status, ParseStatus::ParseFailed);
        // Explicit policy permits recognition recovery, but the compiler's
        // final validation still rejects executable placeholder definitions.
        assert_eq!(lenient.status, ParseStatus::ParseFailed);
        assert!(lenient.definition.is_none());
        assert!(
            !strict
                .parse_loss
                .reasons_text()
                .contains("allow_unsupported_recognized_line")
        );
        assert!(
            lenient
                .parse_loss
                .reasons_text()
                .contains("allow_unsupported_recognized_line")
        );
        assert!(
            lenient
                .parse_loss
                .reasons_text()
                .contains("Frobnicate the moon")
        );

        let strict_snapshot = compile_strict_snapshot_from_payload(&payload);
        for snapshot in [
            compile_snapshot_from_payload(&payload),
            compile_authoritative_snapshot_from_payload(&payload),
        ] {
            assert_eq!(snapshot.parse_status, ParseStatus::ParseFailed);
            assert!(snapshot.compiled_card_definition.is_none());
            assert_eq!(snapshot.content_hash, strict_snapshot.content_hash);
        }
        assert_eq!(
            parse_card_with_fallback(&payload.name, &payload.parse_input).status,
            ParseStatus::ParseFailed
        );
    }

    #[test]
    fn snapshot_policy_labels_successful_lenient_retry_as_lossy() {
        let payload = lightning_bolt_payload();
        let mut policies = Vec::new();
        // Exercise retry bookkeeping independently of the compiler's final
        // placeholder rejection: only a successful lenient attempt gets the
        // fallback label, and its definition must remain visible for auditing.
        let attempt = parse_with_fallback(|allow_unsupported| {
            policies.push(allow_unsupported);
            if allow_unsupported {
                parse_card_payload(&payload, true)
            } else {
                ParseAttempt {
                    status: ParseStatus::ParseFailed,
                    parse_error: Some("strict fixture failure".to_string()),
                    definition: None,
                    parse_loss: parse_loss::ParseLossReport::default(),
                }
            }
        });
        assert_eq!(policies, vec![false, true]);
        let snapshot = snapshot_from_attempt(&payload, &attempt);
        assert_eq!(
            snapshot.parse_status,
            ParseStatus::CompiledWithAllowUnsupported
        );
        assert!(snapshot.parse_error.is_none());
        assert!(snapshot.compiled_card_definition.is_some());
        assert!(snapshot.parse_lossy);
        assert_eq!(snapshot.parse_loss_count, 1);
        assert_eq!(
            snapshot.parse_loss_reasons,
            "allow_unsupported_fallback: strict fixture failure"
        );

        policies.clear();
        let strict = parse_with_fallback(|allow_unsupported| {
            policies.push(allow_unsupported);
            parse_card_payload(&payload, allow_unsupported)
        });
        assert_eq!(policies, vec![false]);
        assert_eq!(strict.status, ParseStatus::StrictCompiled);
        assert!(!strict.parse_loss.is_lossy());
    }

    #[test]
    #[ignore = "requires the local cards.json corpus"]
    fn strict_payload_preserves_metadata_and_has_no_recovery_diagnostics() {
        let names = [
            "Halfdane",
            "Jill, Shiva's Dominant // Shiva, Warden of Ice",
            "Keranos, God of Storms",
            "Massacre Girl",
            "Mirror Universe Intrusion",
            "Márton Stromgald",
            "Terra, Magical Adept // Esper Terra",
            "U.S.Agent, John Walker",
            "U.S.S. Prometheus, Prototype",
            "Zenos yae Galvus // Shinryu, Transcendent Rival",
        ].map(String::from);
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../cards.json");
        let cards = load_card_payloads_by_names(path, &names).unwrap();
        let mut faces = 0;
        for name in &names {
            for payload in &cards[&normalize_lookup_name(name)] {
                let result = parse_card_payload(payload, false);
                assert_eq!(result.status, ParseStatus::StrictCompiled,
                    "{} failed with {:?}", payload.name, result.parse_error);
                assert!(!result.parse_loss.is_lossy(), "{}: {:?}", payload.name, result.parse_loss);
                let card = result.definition.unwrap().card;
                assert!(!card.card_types.is_empty(), "missing types for {}", payload.name);
                if payload.parse_input.lines().any(|line| line.starts_with("Mana cost: {")) {
                    assert!(card.mana_cost.is_some(), "missing mana cost for {}", payload.name);
                }
                faces += 1;
            }
        }
        assert_eq!(faces, 13);
    }

    #[test]
    fn strict_echo_reads_its_own_source_prefix() {
        let payload = registry_payload(&serde_json::json!({
            "name": "Echo Witness",
            "type_line": "Creature — Hellion",
            "oracle_text": "This creature has echo {X}, where X is your life total."
        })).unwrap();
        let snapshot = compile_strict_snapshot_from_payload(&payload);
        assert_eq!(snapshot.parse_status, ParseStatus::StrictCompiled, "{:?}", snapshot.parse_error);
        assert!(!snapshot.parse_lossy);
        assert_eq!(snapshot.semantic_similarity_score, Some(1.0));
        assert_eq!(snapshot.display_similarity_score, Some(1.0));
    }

    #[test]
    fn strict_payload_rejects_invalid_metadata_even_with_valid_rules() {
        let mut payload = lightning_bolt_payload();
        payload.parse_input = format!("Color indicator: octarine\n{}", payload.parse_input);
        let strict = compile_strict_snapshot_from_payload(&payload);
        assert_eq!(strict.parse_status, ParseStatus::ParseFailed);
        assert!(!strict.parse_lossy);
        assert!(compile_runtime_definition_from_payload(&payload).is_err());
        let recovered = parse_card_payload(&payload, true);
        assert!(recovered.parse_loss.reasons_text().contains("oracle_only_fallback"));
    }

    #[test]
    fn snapshot_policy_reaches_the_oracle_only_retry() {
        let mut payload = unsupported_policy_payload();
        // Invalid metadata fails under either policy. Only the oracle-only
        // retry can recognize the unsupported line and record lenient loss.
        payload.parse_input = format!("Color indicator: octarine\n{}", payload.parse_input);
        let first = parse_card(&payload.name, &payload.parse_input, true);
        assert_eq!(first.status, ParseStatus::ParseFailed);
        assert!(
            !first
                .parse_loss
                .reasons_text()
                .contains("allow_unsupported_recognized_line")
        );

        let lenient = parse_card_payload(&payload, true);
        assert_eq!(lenient.status, ParseStatus::ParseFailed);
        assert!(
            lenient
                .parse_loss
                .reasons_text()
                .contains("oracle_only_fallback")
        );
        assert!(
            lenient
                .parse_loss
                .reasons_text()
                .contains("allow_unsupported_recognized_line")
        );
        assert_eq!(
            compile_snapshot_from_payload(&payload).parse_status,
            ParseStatus::ParseFailed
        );
    }

    #[test]
    fn snapshot_policy_parallel_calls_are_isolated() {
        let unsupported = unsupported_policy_payload();
        let supported = lightning_bolt_payload();
        let strict = parse_card_payload(&unsupported, false);
        let lenient = parse_card_payload(&unsupported, true);
        assert_eq!(strict.status, ParseStatus::ParseFailed);
        assert_eq!(lenient.status, ParseStatus::ParseFailed);
        assert_ne!(strict.parse_loss, lenient.parse_loss);
        let expected_snapshot = compile_snapshot_from_payload(&unsupported);
        let supported_snapshot = compile_snapshot_from_payload(&supported);
        assert_eq!(supported_snapshot.parse_status, ParseStatus::StrictCompiled);
        assert!(!supported_snapshot.parse_lossy);
        let original_env = env::var_os("IRONSMITH_PARSER_ALLOW_UNSUPPORTED");
        let start = std::sync::Barrier::new(4);

        std::thread::scope(|scope| {
            for worker in 0..4 {
                let start = &start;
                let unsupported = &unsupported;
                let supported = &supported;
                // CardDefinition contains runtime traits, so only share the
                // expected plain-data diagnostic reports between workers.
                let strict = (&strict.parse_error, &strict.parse_loss);
                let lenient = (&lenient.parse_error, &lenient.parse_loss);
                let expected_snapshot = &expected_snapshot;
                let supported_snapshot = &supported_snapshot;
                let original_env = &original_env;
                scope.spawn(move || {
                    start.wait();
                    for iteration in 0..8 {
                        let allow_unsupported = (worker + iteration) % 2 == 1;
                        let expected = if allow_unsupported { lenient } else { strict };
                        let actual = parse_card_payload(unsupported, allow_unsupported);
                        assert_eq!(actual.status, ParseStatus::ParseFailed);
                        assert_eq!(&actual.parse_error, expected.0);
                        assert_eq!(&actual.parse_loss, expected.1);
                        let snapshot = if allow_unsupported {
                            compile_snapshot_from_payload(unsupported)
                        } else {
                            compile_strict_snapshot_from_payload(unsupported)
                        };
                        assert_eq!(snapshot.content_hash, expected_snapshot.content_hash);
                        // Loss from an unsupported card must not leak to the
                        // next supported card, even on the same worker thread.
                        assert_eq!(
                            compile_snapshot_from_payload(supported).content_hash,
                            supported_snapshot.content_hash
                        );
                        assert_eq!(
                            &env::var_os("IRONSMITH_PARSER_ALLOW_UNSUPPORTED"),
                            original_env
                        );
                    }
                });
            }
        });
        assert_eq!(
            env::var_os("IRONSMITH_PARSER_ALLOW_UNSUPPORTED"),
            original_env
        );
    }

    #[test]
    fn snapshot_policy_preserves_process_environment() {
        const CHILD: &str = "IRONSMITH_TOOLING_POLICY_TEST_CHILD";
        const POLICY_ENV: &str = "IRONSMITH_PARSER_ALLOW_UNSUPPORTED";
        if env::var_os(CHILD).is_none() {
            let values = vec![Some(std::ffi::OsString::from("1")), None];
            // The old save/restore wrapper discarded non-Unicode values.
            // Seed a child process rather than mutating this parallel test runner.
            #[cfg(unix)]
            let values = {
                use std::os::unix::ffi::OsStringExt;
                let mut values = values;
                values.push(Some(std::ffi::OsString::from_vec(vec![0xff])));
                values
            };
            for value in values {
                let mut command = std::process::Command::new(env::current_exe().unwrap());
                command.args([
                    "--exact",
                    "tooling::tests::snapshot_policy_preserves_process_environment",
                    "--nocapture",
                ]);
                command.env(CHILD, "1");
                if let Some(value) = value {
                    command.env(POLICY_ENV, value);
                } else {
                    command.env_remove(POLICY_ENV);
                }
                let output = command.output().expect("run isolated policy test");
                assert!(
                    output.status.success(),
                    "{}\n{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
            }
            return;
        }

        let original_env = env::var_os(POLICY_ENV);
        let payload = unsupported_policy_payload();
        assert_eq!(
            compile_strict_snapshot_from_payload(&payload).parse_status,
            ParseStatus::ParseFailed
        );
        assert_eq!(env::var_os(POLICY_ENV), original_env);
        assert_eq!(
            compile_snapshot_from_payload(&payload).parse_status,
            ParseStatus::ParseFailed
        );
        assert_eq!(env::var_os(POLICY_ENV), original_env);
        assert_eq!(
            parse_card_with_fallback(&payload.name, &payload.parse_input).status,
            ParseStatus::ParseFailed
        );
        assert_eq!(env::var_os(POLICY_ENV), original_env);
        assert!(compile_runtime_definition_from_payload(&payload).is_err());
        assert!(compile_definition_from_payload(&payload).is_err());
        assert_eq!(env::var_os(POLICY_ENV), original_env);
    }

    fn pseudo_oracle_fallback_payload() -> CardPayload {
        CardPayload {
            name: "G'raha Tia Variant".to_string(),
            parse_name: None,
            oracle_text: "Reach\nThe Allagan Eye — Whenever one or more other creatures and/or artifacts you control die, draw a card. This ability triggers only once each turn.".to_string(),
            raw_oracle_text: "Reach\nThe Allagan Eye — Whenever one or more other creatures and/or artifacts you control die, draw a card. This ability triggers only once each turn.".to_string(),
            metadata_lines: vec![
                "Mana cost: {2}{G}".to_string(),
                "Type: Creature — Cat Wizard".to_string(),
                "Power/Toughness: 2/3".to_string(),
            ],
            parse_input: "Mana cost: {2}{G}\nType: Creature — Cat Wizard\nPower/Toughness: 2/3\nReach\nThe Allagan Eye — Whenever one or more other creatures and/or artifacts you control die, draw a card. This ability triggers only once each turn.".to_string(),
            other_face_name: None,
            linked_face_layout: None,
        }
    }

    fn stonebinders_familiar_payload() -> CardPayload {
        CardPayload {
            name: "Stonebinder's Familiar".to_string(),
            parse_name: None,
            oracle_text: "Whenever one or more cards are put into exile during your turn, put a +1/+1 counter on this creature. This ability triggers only once each turn.".to_string(),
            raw_oracle_text: "Whenever one or more cards are put into exile during your turn, put a +1/+1 counter on this creature. This ability triggers only once each turn.".to_string(),
            metadata_lines: vec![
                "Mana cost: {W}".to_string(),
                "Type: Creature — Spirit Dog".to_string(),
                "Power/Toughness: 1/1".to_string(),
            ],
            parse_input: "Mana cost: {W}\nType: Creature — Spirit Dog\nPower/Toughness: 1/1\nWhenever one or more cards are put into exile during your turn, put a +1/+1 counter on this creature. This ability triggers only once each turn.".to_string(),
            other_face_name: None,
            linked_face_layout: None,
        }
    }

    fn semantic_mismatch_payload() -> CardPayload {
        CardPayload {
            name: "Mismatch Fixture".to_string(),
            parse_name: None,
            // Deliberately make the authoritative oracle differ from the
            // independently supplied parser input. This tests mismatch
            // bookkeeping without depending on a known compiler deficiency.
            oracle_text: "Destroy target creature.".to_string(),
            raw_oracle_text: "Destroy target creature.".to_string(),
            metadata_lines: vec!["Mana cost: {2}{U}".to_string(), "Type: Sorcery".to_string()],
            parse_input: "Mana cost: {2}{U}\nType: Sorcery\nTarget player draws three cards."
                .to_string(),
            other_face_name: None,
            linked_face_layout: None,
        }
    }

    fn tarmogoyf_payload() -> CardPayload {
        CardPayload {
            name: "Tarmogoyf".to_string(),
            parse_name: None,
            oracle_text:
                "This creature's power is equal to the number of card types among cards in all graveyards and its toughness is equal to that number plus 1."
                    .to_string(),
            raw_oracle_text:
                "This creature's power is equal to the number of card types among cards in all graveyards and its toughness is equal to that number plus 1."
                    .to_string(),
            metadata_lines: vec![
                "Mana cost: {1}{G}".to_string(),
                "Type: Creature — Lhurgoyf".to_string(),
                "Power/Toughness: */1+*".to_string(),
            ],
            parse_input:
                "Mana cost: {1}{G}\nType: Creature — Lhurgoyf\nPower/Toughness: */1+*\nThis creature's power is equal to the number of card types among cards in all graveyards and its toughness is equal to that number plus 1."
                    .to_string(),
            other_face_name: None,
            linked_face_layout: None,
        }
    }

    fn holistic_wisdom_payload() -> CardPayload {
        CardPayload {
            name: "Holistic Wisdom".to_string(),
            parse_name: None,
            oracle_text:
                "{2}, Exile a card from your hand: Return target card from your graveyard to your hand if it shares a card type with the card exiled this way."
                    .to_string(),
            raw_oracle_text:
                "{2}, Exile a card from your hand: Return target card from your graveyard to your hand if it shares a card type with the card exiled this way."
                    .to_string(),
            metadata_lines: vec![
                "Mana cost: {1}{G}{G}".to_string(),
                "Type: Enchantment".to_string(),
            ],
            parse_input:
                "Mana cost: {1}{G}{G}\nType: Enchantment\n{2}, Exile a card from your hand: Return target card from your graveyard to your hand if it shares a card type with the card exiled this way."
                    .to_string(),
            other_face_name: None,
            linked_face_layout: None,
        }
    }

    fn battle_cry_payload() -> CardPayload {
        CardPayload {
            name: "Accorder Paladin".to_string(),
            parse_name: None,
            oracle_text: "Battle cry".to_string(),
            raw_oracle_text: "Battle cry (Whenever this creature attacks, each other attacking creature gets +1/+0 until end of turn.)".to_string(),
            metadata_lines: vec![
                "Mana cost: {1}{W}".to_string(),
                "Type: Creature — Human Knight".to_string(),
                "Power/Toughness: 3/1".to_string(),
            ],
            parse_input: "Mana cost: {1}{W}\nType: Creature — Human Knight\nPower/Toughness: 3/1\nBattle cry".to_string(),
            other_face_name: None,
            linked_face_layout: None,
        }
    }

    fn enlist_payload() -> CardPayload {
        CardPayload {
            name: "Barkweave Crusher".to_string(),
            parse_name: None,
            oracle_text: "Enlist".to_string(),
            raw_oracle_text: "Enlist (As this creature attacks, you may tap a nonattacking creature you control without summoning sickness. When you do, add its power to this creature's until end of turn.)".to_string(),
            metadata_lines: vec![
                "Mana cost: {3}{G}".to_string(),
                "Type: Creature — Elemental Warrior".to_string(),
                "Power/Toughness: 4/4".to_string(),
            ],
            parse_input: "Mana cost: {3}{G}\nType: Creature — Elemental Warrior\nPower/Toughness: 4/4\nEnlist".to_string(),
            other_face_name: None,
            linked_face_layout: None,
        }
    }

    fn rout_payload() -> CardPayload {
        CardPayload {
            name: "Rout".to_string(),
            parse_name: None,
            oracle_text: "You may cast this spell as though it had flash if you pay {2} more to cast it.\nDestroy all creatures. They can't be regenerated.".to_string(),
            raw_oracle_text: "You may cast this spell as though it had flash if you pay {2} more to cast it.\nDestroy all creatures. They can't be regenerated.".to_string(),
            metadata_lines: vec![
                "Mana cost: {3}{W}{W}".to_string(),
                "Type: Instant".to_string(),
            ],
            parse_input: "Mana cost: {3}{W}{W}\nType: Instant\nYou may cast this spell as though it had flash if you pay {2} more to cast it.\nDestroy all creatures. They can't be regenerated.".to_string(),
            other_face_name: None,
            linked_face_layout: None,
        }
    }

    fn intuition_payload() -> CardPayload {
        CardPayload {
            name: "Intuition".to_string(),
            parse_name: None,
            oracle_text: "Search your library for three cards and reveal them. Target opponent chooses one. Put that card into your hand and the rest into your graveyard. Then shuffle.".to_string(),
            raw_oracle_text: "Search your library for three cards and reveal them. Target opponent chooses one. Put that card into your hand and the rest into your graveyard. Then shuffle.".to_string(),
            metadata_lines: vec![
                "Mana cost: {2}{U}".to_string(),
                "Type: Instant".to_string(),
            ],
            parse_input: "Mana cost: {2}{U}\nType: Instant\nSearch your library for three cards and reveal them. Target opponent chooses one. Put that card into your hand and the rest into your graveyard. Then shuffle.".to_string(),
            other_face_name: None,
            linked_face_layout: None,
        }
    }

    #[test]
    fn snapshot_records_normalized_oracle_and_compiled_text() {
        let fallback_snapshot = compile_snapshot_from_payload(&pseudo_oracle_fallback_payload());
        assert_eq!(fallback_snapshot.parse_status, ParseStatus::StrictCompiled);
        assert_eq!(
            fallback_snapshot.normalized_oracle_text,
            String::from(
                "Reach\nThe Allagan Eye — Whenever one or more other creatures and/or artifacts you control die, draw a card. This ability triggers only once each turn."
            )
        );
        assert_eq!(
            fallback_snapshot.compiled_text.as_deref(),
            Some(
                "Reach\nThe Allagan Eye — Whenever one or more other creatures and/or artifacts you control die, draw a card. This ability triggers only once each turn."
            )
        );
    }

    #[test]
    fn authoritative_snapshot_keeps_semantic_mismatch_as_strict_compiled() {
        let snapshot = compile_authoritative_snapshot_from_payload(&semantic_mismatch_payload());

        assert_eq!(snapshot.parse_status, ParseStatus::StrictCompiled);
        assert!(
            snapshot.semantic_mismatch,
            "authoritative snapshots should preserve semantic mismatch flags"
        );
        assert!(
            snapshot.parse_error.is_none(),
            "semantic mismatches should not be stored as parse errors"
        );
        assert!(
            snapshot.compiled_text.is_some(),
            "semantic mismatch snapshots should keep their compiled text"
        );
    }

    #[test]
    fn snapshot_strictly_compiles_stonebinders_familiar() {
        let payload = stonebinders_familiar_payload();
        // A malformed type separator previously passed by dropping the
        // entire metadata block and compiling only the trigger.
        let mut malformed = payload.clone();
        malformed.parse_input = payload.parse_input.replace(" — ", " - ");
        let rejected = compile_strict_snapshot_from_payload(&malformed);
        assert_eq!(rejected.parse_status, ParseStatus::ParseFailed);
        assert!(rejected.parse_error.as_deref().unwrap().contains("type-line"));

        let snapshot = compile_snapshot_from_payload(&payload);
        assert!(!snapshot.parse_lossy, "{}", snapshot.parse_loss_reasons);

        assert_eq!(snapshot.parse_status, ParseStatus::StrictCompiled);
        let compiled = snapshot
            .compiled_text
            .as_deref()
            .expect("Stonebinder's Familiar should produce compiled text");
        assert!(
            compiled.contains("put") && compiled.contains("+1/+1") && compiled.contains("counter"),
            "compiled text should keep the counter-adding trigger effect, got: {compiled}"
        );
        assert!(
            compiled.contains("Whenever one or more cards are put into exile during your turn"),
            "compiled text should keep the exile trigger card subject, got: {compiled}"
        );
        assert!(
            compiled.contains("This ability triggers only once each turn"),
            "compiled text should preserve the once-each-turn limit, got: {compiled}"
        );
    }

    #[test]
    fn authoritative_snapshot_accepts_preserved_card_types_among_marker() {
        let snapshot = compile_authoritative_snapshot_from_payload(&tarmogoyf_payload());

        assert_eq!(snapshot.parse_status, ParseStatus::StrictCompiled);
        assert_eq!(snapshot.parse_error, None);
        let compiled = snapshot
            .compiled_text
            .expect("Tarmogoyf-style card-types-among text should compile");
        assert!(
            compiled.contains("number of card types among cards in all graveyards"),
            "compiled text should preserve card-types-among marker, got: {compiled}"
        );
    }

    #[test]
    fn authoritative_snapshot_preserves_and_guards_shared_card_type_marker() {
        let mut snapshot = compile_authoritative_snapshot_from_payload(&holistic_wisdom_payload());
        assert_eq!(snapshot.parse_status, ParseStatus::StrictCompiled);
        assert_eq!(snapshot.parse_error, None);
        assert!(snapshot.compiled_text.as_deref().unwrap().contains("shares a card type"));

        snapshot.compiled_text = Some("Return target card from your graveyard to your hand".into());
        assert_eq!(
            authoritative_semantic_marker_parse_error(&snapshot).as_deref(),
            Some("compiled text dropped required semantic marker: shares-a-card-type")
        );
    }

    #[test]
    fn authoritative_marker_guard_rejects_internal_compiled_text() {
        let mut snapshot = compile_snapshot_from_payload(&lightning_bolt_payload());
        snapshot.compiled_text = Some(
            "This artifact is a creature as long as ValueComparison { left: CountersOnSource }."
                .to_string(),
        );
        assert_eq!(
            authoritative_semantic_marker_parse_error(&snapshot).as_deref(),
            Some("compiled text contains internal marker: value-comparison-debug")
        );

        snapshot.compiled_text = Some(
            "Put the tagged object 'searched_outside_game' into its owner's hand.".to_string(),
        );
        assert_eq!(
            authoritative_semantic_marker_parse_error(&snapshot).as_deref(),
            Some("compiled text contains internal marker: tagged-object-reference")
        );

        snapshot.compiled_text =
            Some("If that object matches attacking permanent, draw a card.".to_string());
        assert_eq!(
            authoritative_semantic_marker_parse_error(&snapshot).as_deref(),
            Some("compiled text contains internal marker: object-predicate-debug")
        );
    }

    #[test]
    fn authoritative_marker_guard_accepts_equivalent_card_types_in_wording() {
        let mut snapshot = compile_snapshot_from_payload(&lightning_bolt_payload());
        snapshot.normalized_oracle_text =
            "This creature's power is equal to the number of card types among cards in all graveyards".to_string();
        snapshot.compiled_text = Some(
            "This creature's power is equal to the number of distinct card types in all graveyards"
                .to_string(),
        );

        assert_eq!(authoritative_semantic_marker_parse_error(&snapshot), None);
    }

    #[test]
    fn authoritative_marker_guard_accepts_implied_subject_for_life_gain() {
        let mut snapshot = compile_snapshot_from_payload(&lightning_bolt_payload());
        snapshot.normalized_oracle_text =
            "Sacrifice another creature. You gain X life, where X is its power.".to_string();
        snapshot.compiled_text =
            Some("Sacrifice another creature, then gain X life, where X is its power.".to_string());

        assert_eq!(authoritative_semantic_marker_parse_error(&snapshot), None);
    }

    #[test]
    fn authoritative_marker_guard_rejects_malformed_compiled_text() {
        let mut snapshot = compile_snapshot_from_payload(&lightning_bolt_payload());

        for (compiled, expected) in [
            (
                "Whenever Target creature gets +2/+0 until end of turn.",
                "compiled text contains malformed output: malformed-whenever-target",
            ),
            (
                "Whenever Destroy target artifact.",
                "compiled text contains malformed output: malformed-whenever-destroy",
            ),
            (
                "Whenever Reveal the top four cards of your library.",
                "compiled text contains malformed output: malformed-whenever-reveal",
            ),
            (
                "Whenever As long as this creature is paired, both creatures have flying.",
                "compiled text contains malformed output: malformed-whenever-as-long-as",
            ),
            (
                "This spell token can't block.",
                "compiled text contains malformed output: malformed-spell-token",
            ),
            (
                "You may If that card is an artifact, cast it.",
                "compiled text contains malformed output: malformed-conditional-permission",
            ),
            (
                "Whenever a creature dies, for each opponent,.",
                "compiled text contains malformed output: malformed-empty-per-opponent-effect",
            ),
            (
                "When this creature dies, permanents loses all abilities.",
                "compiled text contains malformed output: malformed-permanents-loses",
            ),
        ] {
            snapshot.compiled_text = Some(compiled.to_string());
            assert_eq!(
                authoritative_semantic_marker_parse_error(&snapshot).as_deref(),
                Some(expected)
            );
        }
    }

    #[test]
    fn authoritative_marker_guard_allows_authored_delayed_target_trigger_wording() {
        let mut snapshot = compile_snapshot_from_payload(&lightning_bolt_payload());
        snapshot.normalized_oracle_text =
            "{4}, {T}: Whenever target creature deals combat damage this turn, draw a card."
                .to_string();
        snapshot.compiled_text = Some(
            "{4}, {T}: Whenever target creature deals combat damage this turn, draw a card."
                .to_string(),
        );

        assert_eq!(authoritative_semantic_marker_parse_error(&snapshot), None);
    }

    #[test]
    fn authoritative_marker_guard_rejects_dropped_required_words() {
        let mut snapshot = compile_snapshot_from_payload(&lightning_bolt_payload());

        for (oracle, compiled, expected) in [
            (
                "Choose a creature at random.",
                "Choose a creature.",
                "compiled text dropped required semantic marker: at-random",
            ),
            (
                "Put your commander into your hand from the command zone.",
                "Return a commander permanent you own to its owner's hand.",
                "compiled text dropped required semantic marker: command-zone",
            ),
            (
                "Destroy all permanents with the same name as that permanent.",
                "Destroy all permanents.",
                "compiled text dropped required semantic marker: same-name",
            ),
            (
                "Exile that card instead of putting it into your graveyard.",
                "Exile that card.",
                "compiled text dropped required semantic marker: instead",
            ),
            (
                "You may pay {0} rather than pay this spell's mana cost.",
                "You may pay {0}.",
                "compiled text dropped required semantic marker: rather-than",
            ),
            (
                "Creatures can attack as though they didn't have defender.",
                "Creatures have defender.",
                "compiled text dropped required semantic marker: as-though",
            ),
            (
                "You may cast that card without paying its mana cost.",
                "You may cast that card.",
                "compiled text dropped required semantic marker: without-paying",
            ),
            (
                "This ability triggers only once each turn.",
                "This ability triggers each turn.",
                "compiled text dropped required semantic marker: only-once",
            ),
            (
                "As an additional cost to cast this spell, sacrifice a creature.",
                "Sacrifice a creature.",
                "compiled text dropped required semantic marker: additional-cost",
            ),
            (
                "Spend this mana only to cast artifact spells.",
                "Add one mana.",
                "compiled text dropped required semantic marker: spend-this-mana-only",
            ),
            (
                "It gains crew 2 until end of turn.",
                "It gains haste until end of turn.",
                "compiled text dropped required semantic marker: crew",
            ),
            (
                "Whenever you roll one or more dice, draw a card.",
                "Whenever an event happens, draw a card.",
                "compiled text dropped required semantic marker: roll-die",
            ),
            (
                "This creature can't be blocked.",
                "This creature has menace.",
                "compiled text dropped required semantic marker: cant-be-blocked",
            ),
            (
                "Search your library for a card named Lightning Bolt.",
                "Search your library for a card.",
                "compiled text dropped required semantic marker: card-named",
            ),
            (
                "At the beginning of your end step, if you control no creatures with decayed, create a Zombie token.",
                "At the beginning of your end step, if you control no creature, create a Zombie token.",
                "compiled text dropped required semantic marker: no-creatures-with-decayed",
            ),
            (
                "Put a +1/+1 counter on Pako for each noncreature card exiled this way.",
                "Put that many +1/+1 counters on Pako.",
                "compiled text dropped required semantic marker: noncreature-exiled-this-way",
            ),
            (
                "Each player chooses from the lands they control a land of each basic land type.",
                "Each player chooses a basic land.",
                "compiled text dropped required semantic marker: each-basic-land-type",
            ),
            (
                "Target player who has more cards in hand than they do may discard their hand.",
                "You discard your hand.",
                "compiled text dropped required semantic marker: more-cards-in-hand-than",
            ),
            (
                "Each opponent loses 3 life and you gain 3 life.",
                "You draw three cards.",
                "compiled text dropped required semantic marker: each-opponent-loses",
            ),
            (
                "When this artifact enters, note one of its creature types.",
                "When this artifact enters, create a token.",
                "compiled text dropped required semantic marker: noted-creature-types",
            ),
            (
                "Choose two target creatures controlled by the same opponent.",
                "Choose two target creatures.",
                "compiled text dropped required semantic marker: same-opponent-controlled",
            ),
            (
                "That player chooses one of those creatures.",
                "Choose a target creature.",
                "compiled text dropped required semantic marker: that-player-chooses",
            ),
            (
                "Trial of Agony deals 5 damage to that creature.",
                "Target creature can't block this turn.",
                "compiled text dropped required semantic marker: damage-to-chosen-creature",
            ),
            (
                "You may cast target instant, sorcery, or artifact card from your graveyard without paying its mana cost.",
                "You may choose an instant, sorcery, or artifact card. You may cast it without paying its mana cost.",
                "compiled text dropped required semantic marker: target-card-from-your-graveyard",
            ),
            (
                "If an instant or sorcery spell cast this way would be put into your graveyard, exile it instead.",
                "The next time instant or sorcery spell would go from stack into graveyard this turn, it goes to exile instead.",
                "compiled text dropped required semantic marker: cast-this-way-replacement",
            ),
            (
                "Then amass Orcs X, where X is the number of Equipment attached to Shagrat.",
                "Amass orcs the number of Equipments on the battlefield.",
                "compiled text dropped required semantic marker: equipment-attached-count",
            ),
            (
                "The token is goaded for the rest of the game.",
                "Goad that creature.",
                "compiled text dropped required semantic marker: goaded-rest-of-game",
            ),
            (
                "Each player exiles cards from the top of their library until they exile a nonland card.",
                "Each player exiles the top card of that player's library.",
                "compiled text dropped required semantic marker: exile-until-nonland",
            ),
            (
                "You may cast any number of spells from among the nonland cards exiled this way without paying their mana costs.",
                "You may cast each nonland card in exile without paying its mana cost.",
                "compiled text dropped required semantic marker: nonland-cards-exiled-this-way",
            ),
            (
                "Choose any number of permanents you control that had a counter put on them this way.",
                "You choose any number permanents you control on the battlefield.",
                "compiled text dropped required semantic marker: counter-put-this-way",
            ),
            (
                "Where X is the number of Bobbleheads you control as you activate this ability.",
                "Choose up to X target creatures you control.",
                "compiled text dropped required semantic marker: as-you-activate-this-ability",
            ),
            (
                "Target player reveals their hand.",
                "Target player discards a card.",
                "compiled text dropped required semantic marker: reveals-hand",
            ),
            (
                "The second spell you cast each turn costs {2} less to cast.",
                "Spells you cast cost {2} less to cast.",
                "compiled text dropped required semantic marker: second-spell-each-turn",
            ),
            (
                "Target creature you control deals damage equal to its power to each other creature.",
                "For each other creature, this spell deals X damage to that object, where X is this creature's power.",
                "compiled text dropped required semantic marker: target-creature-power-damage-source",
            ),
            (
                "Target creature you control deals damage equal to its power to up to one target creature you don't control.",
                "A creature you control deals damage equal to its power to up to one target creature you don't control.",
                "compiled text dropped required semantic marker: target-creature-power-damage-source",
            ),
            (
                "When this creature dies or is put into exile from the battlefield, you may put it into its owner's library.",
                "When this creature dies or leaves the battlefield, you may put it into its owner's library.",
                "compiled text dropped required semantic marker: put-into-exile-from-battlefield",
            ),
            (
                "Target opponent sacrifices a creature that attacked or blocked this turn.",
                "Target opponent sacrifices a blocked creature.",
                "compiled text dropped required semantic marker: attacked-or-blocked-this-turn",
            ),
            (
                "Whenever one or more cards leave your graveyard, this creature deals 1 damage to each opponent.",
                "Whenever a creature card in your graveyard leaves, this creature deals 1 damage.",
                "compiled text dropped required semantic marker: cards-leave-your-graveyard",
            ),
            (
                "Then you may pay one or more {E}.",
                "You may pay any amount of {E}.",
                "compiled text dropped required semantic marker: one-or-more-energy",
            ),
            (
                "You may have this creature enter as a copy of any creature on the battlefield.",
                "This creature enters with a +1/+1 counter on it.",
                "compiled text dropped required semantic marker: enter-as-copy",
            ),
        ] {
            snapshot.normalized_oracle_text = oracle.to_string();
            snapshot.compiled_text = Some(compiled.to_string());
            assert_eq!(
                authoritative_semantic_marker_parse_error(&snapshot).as_deref(),
                Some(expected)
            );
        }

        snapshot.normalized_oracle_text =
            "Destroy all permanents with the same name as that permanent.".to_string();
        snapshot.compiled_text = Some("Destroy all permanents with that name.".to_string());
        assert!(authoritative_semantic_marker_parse_error(&snapshot).is_none());

        snapshot.normalized_oracle_text =
            "Target creature you control deals damage equal to its power to target creature an opponent controls.".to_string();
        snapshot.compiled_text = Some(
            "Choose target creature you control. That creature deals damage equal to its power to target creature an opponent controls.".to_string(),
        );
        assert!(authoritative_semantic_marker_parse_error(&snapshot).is_none());

        snapshot.normalized_oracle_text =
            "This token can't be blocked until end of turn.".to_string();
        snapshot.compiled_text = Some("This token is unblockable until end of turn.".to_string());
        assert!(authoritative_semantic_marker_parse_error(&snapshot).is_none());
    }

    #[test]
    fn compiled_snapshot_applies_safe_keyword_transforms() {
        for payload in [battle_cry_payload(), enlist_payload()] {
            let snapshot = compile_snapshot_from_payload(&payload);
            assert_eq!(snapshot.parse_status, ParseStatus::StrictCompiled);
            assert_eq!(snapshot.normalized_oracle_text, payload.oracle_text);
            assert_eq!(
                snapshot.compiled_text.as_deref(),
                Some(payload.oracle_text.as_str())
            );
        }
    }

    #[test]
    fn debug_compiled_lines_keep_spell_effects_when_oracle_fallback_would_apply() {
        let definition =
            compile_definition_from_payload(&rout_payload()).expect("Rout should parse");
        let rendered = debug_compiled_lines(&definition).join("\n");

        assert!(
            rendered.contains("Destroy all creatures"),
            "expected debug compiled text to include Rout's spell effect, got {rendered:?}"
        );
        assert!(
            rendered.contains("They can't be regenerated"),
            "expected debug compiled text to include Rout's no-regeneration effect, got {rendered:?}"
        );
    }

    #[test]
    fn debug_compiled_lines_compact_intuition_divvy_without_oracle_text() {
        let definition =
            compile_definition_from_payload(&intuition_payload()).expect("Intuition should parse");
        let rendered = debug_compiled_lines(&definition).join("\n");

        assert_eq!(
            rendered,
            "Search your library for three cards and reveal them. Target opponent chooses one. Put that card into your hand and the rest into your graveyard. Then shuffle."
        );
    }

    #[test]
    fn named_loaders_preserve_first_eligible_record_and_validate_the_tail() {
        let path = unique_temp_path("named-card-stream");
        let cards = serde_json::json!([
            {"name":"Stream Probe","digital":true,"type_line":"Instant","oracle_text":"Wrong digital card."},
            {"name":"Unrelated","type_line":"Land","oracle_text":""},
            {"name":"Stream Probe","type_line":"Instant","oracle_text":"Draw a card."},
            {"name":"Stream Probe","type_line":"Instant","oracle_text":"Wrong duplicate."}
        ]);
        fs::write(&path, cards.to_string()).unwrap();
        let file = path.to_str().unwrap();
        let single = load_card_by_name(file, "Stream Probe").unwrap().unwrap();
        assert_eq!(single.oracle_text, "Draw a card.");
        let faces = load_card_payloads_by_name(file, "Stream Probe").unwrap();
        assert_eq!(faces.len(), 1);
        assert_eq!(faces[0].oracle_text, single.oracle_text);
        assert!(load_card_by_name(file, "Missing").unwrap().is_none());
        assert!(load_card_payloads_by_name(file, "Missing").unwrap().is_empty());
        fs::write(&path, format!("{cards} trailing garbage")).unwrap();
        assert!(load_card_by_name(file, "Stream Probe").is_err());
        assert!(load_card_payloads_by_name(file, "Stream Probe").is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn named_comparison_loads_all_faces_independently_of_runtime_layout() {
        for layout in ["transform", "split", "modal_dfc", "adventure", "prepare"] {
            let path = unique_temp_path("comparison-all-faces");
            let cards = serde_json::json!([{
                "name": "Face One // Face Two", "layout": layout,
                "card_faces": [
                    {"name": "Face One", "type_line": "Creature", "oracle_text": "Vigilance"},
                    {"name": "Face Two", "type_line": "Sorcery", "oracle_text": "Draw a card."}
                ]
            }]);
            fs::write(&path, cards.to_string()).unwrap();
            let file = path.to_str().unwrap();
            let payloads = load_card_payloads_by_name(file, "Face One // Face Two").unwrap();
            assert_eq!(payloads.len(), 2, "layout {layout}");
            assert_eq!(payloads[0].name, "Face One");
            assert_eq!(payloads[1].name, "Face Two");
            assert_eq!(payloads[1].oracle_text, "Draw a card.");
            let second = load_card_payloads_by_name(file, "Face Two").unwrap();
            assert_eq!(second.len(), 1);
            assert_eq!(second[0].name, "Face Two");
            fs::remove_file(path).unwrap();
        }
    }

    fn cards_file(cards: &[Value]) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        serde_json::to_writer(file.as_file(), cards).unwrap();
        file
    }

    #[test]
    fn supplemental_cards_admit_named_originals_before_filling_missing_records() {
        let banned = |name, text| serde_json::json!({
            "name": name, "oracle_text": text, "legalities": {"commander": "banned"}
        });
        let file = cards_file(&[
            banned("Front // Back", "Original printing"),
            banned("Explicit", "Explicit include"),
            banned("Excluded", "Outside this registry"),
        ]);
        let rows = load_registry_cards_with_explicit_includes_and_cards(
            file.path().to_str().unwrap(),
            &BTreeSet::from([" Explicit ".to_owned()]),
            vec![
                banned("Front / Back", "Later printing"),
                banned("Supplement", "Supplemental card"),
            ],
        )
        .unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows["Front // Back"].payload.oracle_text, "Original printing");
        assert_eq!(rows["Explicit"].payload.oracle_text, "Explicit include");
        assert_eq!(rows["Supplement"].payload.oracle_text, "Supplemental card");
    }

    #[test]
    fn canonical_loader_dedupes_by_name() {
        let cards = vec![
            serde_json::json!({
                "name": "Lightning Bolt",
                "oracle_text": "Lightning Bolt deals 3 damage to any target.",
                "mana_cost": "{R}",
                "type_line": "Instant"
            }),
            serde_json::json!({
                "name": "Lightning Bolt",
                "oracle_text": "Wrong duplicate should not win",
                "mana_cost": "{1}{R}",
                "type_line": "Sorcery"
            }),
        ];

        let file = cards_file(&cards);
        let loaded = load_canonical_cards(file.path().to_str().unwrap()).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(
            loaded
                .get("Lightning Bolt")
                .expect("lightning bolt")
                .oracle_text,
            "Lightning Bolt deals 3 damage to any target."
        );
    }

    #[test]
    fn canonical_loader_skips_digital_cards() {
        let cards = vec![
            serde_json::json!({
                "name": "Lightning Bolt",
                "oracle_text": "Lightning Bolt deals 3 damage to any target.",
                "mana_cost": "{R}",
                "type_line": "Instant",
                "digital": false
            }),
            serde_json::json!({
                "name": "Digital Bolt",
                "oracle_text": "Conjure a card named Lightning Bolt into your hand.",
                "mana_cost": "{R}",
                "type_line": "Instant",
                "digital": true
            }),
        ];

        let file = cards_file(&cards);
        let loaded = load_canonical_cards(file.path().to_str().unwrap()).unwrap();
        assert!(loaded.contains_key("Lightning Bolt"));
        assert!(!loaded.contains_key("Digital Bolt"));
    }

    #[test]
    fn canonical_loader_skips_cards_without_supported_format_legality() {
        let cards = vec![
            serde_json::json!({
                "name": "Ancestral Recall",
                "oracle_text": "Target player draws three cards.",
                "mana_cost": "{U}",
                "type_line": "Instant",
                "legalities": {"vintage": "restricted", "legacy": "banned"}
            }),
            serde_json::json!({
                "name": "Lightning Bolt",
                "oracle_text": "Lightning Bolt deals 3 damage to any target.",
                "mana_cost": "{R}",
                "type_line": "Instant",
                "legalities": {
                    "modern": "legal",
                    "legacy": "legal",
                    "vintage": "legal",
                    "commander": "legal",
                    "standard": "not_legal"
                }
            }),
            serde_json::json!({
                "name": "Contract from Below",
                "oracle_text": "Discard your hand, ante the top card of your library, then draw seven cards.",
                "mana_cost": "{B}",
                "type_line": "Sorcery",
                "legalities": {
                    "modern": "not_legal",
                    "legacy": "not_legal",
                    "vintage": "not_legal",
                    "commander": "not_legal",
                    "standard": "not_legal"
                }
            }),
            serde_json::json!({
                "name": "Fixture Without Legalities",
                "oracle_text": "Draw a card.",
                "mana_cost": "{U}",
                "type_line": "Sorcery"
            }),
        ];

        let file = cards_file(&cards);
        let loaded = load_canonical_cards(file.path().to_str().unwrap()).unwrap();
        assert!(loaded.contains_key("Ancestral Recall"));
        assert!(loaded.contains_key("Lightning Bolt"));
        assert!(!loaded.contains_key("Contract from Below"));
        assert!(loaded.contains_key("Fixture Without Legalities"));
    }

    #[test]
    fn stable_snapshot_hash_is_repeatable() {
        let payload = lightning_bolt_payload();
        let first = compile_snapshot_from_payload(&payload);
        let second = compile_snapshot_from_payload(&payload);
        assert_eq!(first.content_hash, second.content_hash);
        assert_eq!(
            first.compiled_card_definition,
            second.compiled_card_definition
        );
    }

    #[test]
    fn compilation_snapshot_uses_embedding_backed_similarity() {
        let oracle = "Survival — At the beginning of your second main phase, if this creature is tapped, reveal cards from the top of your library until you reveal a land card. Put that card into your hand and the rest on the bottom of your library in a random order.";
        let definition = ironsmith_registry::compile_builder_to_runtime_definition(
            CompilerCardDefinitionBuilder::new(CardId::new(), "House Cartographer"),
            oracle,
            false,
        )
        .expect("house cartographer should parse");
        let compiled = ironsmith::compiled_text::semantic_audit_lines(&definition);
        let snapshot = CompilationSnapshot::from_definition_result(
            "House Cartographer",
            oracle,
            ParseStatus::StrictCompiled,
            None,
            Some(&definition),
            &parse_loss::ParseLossReport::default(),
        );
        let (_oracle_cov, _compiled_cov, lexical_similarity, _delta, _mismatch) =
            compare_card_semantics_scored("House Cartographer", oracle, &compiled, None);
        let (_oracle_cov, _compiled_cov, embedded_similarity, _delta, _mismatch) =
            compare_card_semantics_scored(
                "House Cartographer",
                oracle,
                &compiled,
                report_embedding_config(),
            );

        assert_eq!(snapshot.similarity_score, embedded_similarity);
        assert!(
            embedded_similarity >= lexical_similarity,
            "expected embedding-backed similarity to be at least lexical-only scoring, lexical={lexical_similarity}, embedded={embedded_similarity}, compiled={compiled:?}"
        );
    }

    #[test]
    fn compilation_snapshot_uses_same_normalized_text_as_default_cli_surface() {
        let oracle = "Enlist (As this creature attacks, you may tap a nonattacking creature you control without summoning sickness. When you do, add its power to this creature's until end of turn.)\nWhen this creature enters, create a 1/1 white Soldier creature token.";
        let definition = ironsmith_registry::compile_builder_to_runtime_definition(
            CompilerCardDefinitionBuilder::new(CardId::new(), "Argivian Cavalier"),
            oracle,
            false,
        )
        .expect("argivian cavalier should parse");

        let snapshot = CompilationSnapshot::from_definition_result(
            "Argivian Cavalier",
            oracle,
            ParseStatus::StrictCompiled,
            None,
            Some(&definition),
            &parse_loss::ParseLossReport::default(),
        );
        let stored_text = snapshot
            .compiled_text
            .expect("snapshot should include compiled text");

        assert!(
            stored_text.contains("Enlist"),
            "expected snapshot to keep the enlist keyword surface, got {stored_text}"
        );
        assert!(
            !stored_text.contains("enlist_attacker") && !stored_text.contains("enlisted_creature"),
            "expected snapshot to avoid raw enlist tags, got {stored_text}"
        );
    }

    #[test]
    fn compilation_snapshot_strips_parenthetical_text_from_stored_surfaces() {
        let oracle = "Flying (This creature can't be blocked except by creatures with flying or reach.)\nCycling {2} ({2}, Discard this card: Draw a card.)";
        let definition = ironsmith_registry::compile_builder_to_runtime_definition(
            CompilerCardDefinitionBuilder::new(CardId::new(), "Reminder Bird"),
            oracle,
            false,
        )
        .expect("reminder bird should parse");

        let snapshot = CompilationSnapshot::from_definition_result(
            "Reminder Bird",
            oracle,
            ParseStatus::StrictCompiled,
            None,
            Some(&definition),
            &parse_loss::ParseLossReport::default(),
        );

        assert_eq!(snapshot.oracle_text, "Flying\nCycling {2}");
        assert_eq!(snapshot.raw_oracle_text, oracle);
        assert_eq!(snapshot.normalized_oracle_text, "Flying\nCycling {2}");
        assert_eq!(
            snapshot.compiled_text.as_deref(),
            Some("Flying\nCycling {2}")
        );
    }

    #[test]
    fn db_initialization_is_idempotent() {
        let path = unique_temp_path("init");
        let db = CardStatusDb::open(&path).expect("open db");
        db.initialize().expect("reinitialize");
        let version: i64 = db
            .connection()
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .expect("version");
        assert_eq!(version, DB_SCHEMA_VERSION);
        assert!(
            db.connection()
                .prepare("SELECT uses_pseudo_oracle_fallback FROM latest_card_compilation LIMIT 0")
                .is_err(),
            "latest view should not expose removed pseudo-oracle fallback flag"
        );
        db.connection()
            .prepare(
                "SELECT normalized_oracle_text, compiled_text, parse_lossy, parse_loss_reasons, parse_loss_count, pr_created FROM latest_card_compilation LIMIT 0",
            )
            .expect("latest view should expose normalized oracle, compiled text, parse loss, and PR tracking columns");
        assert!(
            db.connection()
                .prepare("SELECT unprocessed_compiled_text FROM latest_card_compilation LIMIT 0")
                .is_err(),
            "latest view should not expose legacy unprocessed compiled text"
        );
        let _ = fs::remove_file(path);
    }

    #[test]
    fn identical_snapshot_does_not_duplicate_rows() {
        let path = unique_temp_path("dedupe");
        let db = CardStatusDb::open(&path).expect("open db");
        let snapshot = compile_snapshot_from_payload(&lightning_bolt_payload());

        assert!(
            db.insert_snapshot_if_changed(&snapshot)
                .expect("first insert")
        );
        assert!(
            !db.insert_snapshot_if_changed(&snapshot)
                .expect("second insert")
        );

        let count: i64 = db
            .connection()
            .query_row("SELECT COUNT(*) FROM card_compilation", [], |row| {
                row.get(0)
            })
            .expect("count rows");
        assert_eq!(count, 1);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn db_persists_compiled_text() {
        let path = unique_temp_path("compiled-text");
        let db = CardStatusDb::open(&path).expect("open db");
        let snapshot = compile_snapshot_from_payload(&pseudo_oracle_fallback_payload());

        assert!(db.insert_snapshot_if_changed(&snapshot).expect("insert"));

        let compiled: String = db
            .connection()
            .query_row(
                "SELECT compiled_text
                 FROM latest_card_compilation
                 WHERE card_name = ?1",
                ["G'raha Tia Variant"],
                |row| row.get(0),
            )
            .expect("stored compiled text");
        assert_eq!(
            compiled,
            "Reach\nThe Allagan Eye — Whenever one or more other creatures and/or artifacts you control die, draw a card. This ability triggers only once each turn."
        );
        let _ = fs::remove_file(path);
    }

    #[test]
    fn db_persists_parse_loss_provenance() {
        let path = unique_temp_path("parse-loss");
        let db = CardStatusDb::open(&path).expect("open db");
        let mut snapshot = compile_snapshot_from_payload(&lightning_bolt_payload());
        snapshot.parse_lossy = true;
        snapshot.parse_loss_reasons =
            "suffix_object_filter_recovery: parsed suffix fixture".to_string();
        snapshot.parse_loss_count = 1;
        snapshot.content_hash = snapshot.compute_content_hash();

        assert!(db.insert_snapshot_if_changed(&snapshot).expect("insert"));

        let (parse_lossy, parse_loss_reasons, parse_loss_count): (bool, String, i64) = db
            .connection()
            .query_row(
                "SELECT parse_lossy, parse_loss_reasons, parse_loss_count
                 FROM latest_card_compilation
                 WHERE card_name = ?1",
                ["Lightning Bolt"],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("stored parse loss provenance");
        assert!(parse_lossy);
        assert!(parse_loss_reasons.contains("suffix_object_filter_recovery"));
        assert!(parse_loss_count >= 1);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn changed_snapshot_appends_new_row_and_latest_view_tracks_it() {
        let path = unique_temp_path("latest");
        let db = CardStatusDb::open(&path).expect("open db");
        let base = compile_snapshot_from_payload(&lightning_bolt_payload());
        let mut changed = base.clone();
        changed.similarity_score = 0.5;
        changed.content_hash = changed.compute_content_hash();

        assert!(db.insert_snapshot_if_changed(&base).expect("insert base"));
        assert!(
            db.insert_snapshot_if_changed(&changed)
                .expect("insert changed")
        );

        let count: i64 = db
            .connection()
            .query_row("SELECT COUNT(*) FROM card_compilation", [], |row| {
                row.get(0)
            })
            .expect("count rows");
        assert_eq!(count, 2);

        let latest: f32 = db
            .connection()
            .query_row(
                "SELECT similarity_score FROM latest_card_compilation WHERE card_name = ?1",
                ["Lightning Bolt"],
                |row| row.get(0),
            )
            .expect("latest row");
        assert_eq!(latest, 0.5);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn historical_snapshot_can_become_latest_again_without_duplicate_row() {
        let path = unique_temp_path("latest-revert");
        let db = CardStatusDb::open(&path).expect("open db");
        let base = compile_snapshot_from_payload(&lightning_bolt_payload());
        let mut changed = base.clone();
        changed.similarity_score = 0.5;
        changed.content_hash = changed.compute_content_hash();

        assert!(db.insert_snapshot_if_changed(&base).expect("insert base"));
        assert!(
            db.insert_snapshot_if_changed(&changed)
                .expect("insert changed")
        );
        assert!(
            db.insert_snapshot_if_changed(&base)
                .expect("restore original snapshot")
        );

        let count: i64 = db
            .connection()
            .query_row("SELECT COUNT(*) FROM card_compilation", [], |row| {
                row.get(0)
            })
            .expect("count rows");
        assert_eq!(count, 2);

        let latest: f32 = db
            .connection()
            .query_row(
                "SELECT similarity_score FROM latest_card_compilation WHERE card_name = ?1",
                ["Lightning Bolt"],
                |row| row.get(0),
            )
            .expect("latest row");
        assert_eq!(latest, 1.0);

        let latest_hash = db
            .latest_snapshot_hash("Lightning Bolt")
            .expect("fetch latest lightning hash");
        assert_eq!(latest_hash.as_deref(), Some(base.content_hash.as_str()));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn batch_insert_snapshots_if_changed_preserves_latest_and_dedupes_history() {
        let path = unique_temp_path("batch-insert");
        let mut db = CardStatusDb::open(&path).expect("open db");
        let base = compile_snapshot_from_payload(&lightning_bolt_payload());
        let mut changed = base.clone();
        changed.similarity_score = 0.5;
        changed.content_hash = changed.compute_content_hash();

        let changed_count = db
            .insert_snapshots_if_changed(&[base.clone(), changed, base.clone()])
            .expect("batch insert snapshots");
        assert_eq!(changed_count, 3);

        let count: i64 = db
            .connection()
            .query_row("SELECT COUNT(*) FROM card_compilation", [], |row| {
                row.get(0)
            })
            .expect("count rows");
        assert_eq!(count, 2);

        let latest: f32 = db
            .connection()
            .query_row(
                "SELECT similarity_score FROM latest_card_compilation WHERE card_name = ?1",
                ["Lightning Bolt"],
                |row| row.get(0),
            )
            .expect("latest row");
        assert_eq!(latest, base.similarity_score);

        let latest_hash = db
            .latest_snapshot_hash("Lightning Bolt")
            .expect("fetch latest lightning hash");
        assert_eq!(latest_hash.as_deref(), Some(base.content_hash.as_str()));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn tag_import_replaces_existing_rows_and_dedupes() {
        let path = unique_temp_path("tags");
        let mut db = CardStatusDb::open(&path).expect("open db");
        let first = vec![
            TagImportRow {
                card_name: "Lightning Bolt".to_string(),
                tag: "burn".to_string(),
            },
            TagImportRow {
                card_name: "Chain Lightning".to_string(),
                tag: "burn".to_string(),
            },
        ];
        db.replace_tag_rows(&first).expect("insert first tag rows");

        let second = vec![
            TagImportRow {
                card_name: "Lightning Bolt".to_string(),
                tag: "burn".to_string(),
            },
            TagImportRow {
                card_name: "Lightning Bolt".to_string(),
                tag: "burn".to_string(),
            },
        ];
        let summary = db.replace_tag_rows(&second).expect("replace tags");
        assert_eq!(summary.tags_replaced, 1);
        assert_eq!(summary.rows_inserted, 1);

        let rows: Vec<String> = {
            let mut stmt = db
                .connection()
                .prepare("SELECT card_name FROM card_tagging WHERE tag = 'burn' ORDER BY card_name")
                .expect("prepare query");
            stmt.query_map([], |row| row.get(0))
                .expect("query rows")
                .collect::<Result<_, _>>()
                .expect("collect rows")
        };
        assert_eq!(rows, vec!["Lightning Bolt".to_string()]);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn functional_oracle_tag_parser_ignores_art_sections() {
        let html = r#"
            <h2>#</h2>
            <p><a href="/search?q=art%3Abolt&amp;unique=art">bolt</a></p>
            <h2># (functional)</h2>
            <p>
                <a href="/search?q=oracletag%3Aburn">burn</a>
                <a href="/search?q=oracletag%3Aburn">burn</a>
                <a href="/search?q=oracletag%3Acard-draw">card-draw</a>
                <a href="/search?q=art%3Awrong&amp;unique=art">wrong</a>
            </p>
            <h2>A</h2>
            <p><a href="/search?q=art%3Aangel&amp;unique=art">angel</a></p>
            <h2>A (functional)</h2>
            <p><a href="/search?q=function%3Aanthem">anthem</a></p>
        "#;

        let tags = read_functional_oracle_tags_from_html(html).expect("parse oracle tags");
        assert_eq!(
            tags,
            vec![
                "anthem".to_string(),
                "burn".to_string(),
                "card-draw".to_string(),
            ]
        );
    }

    #[test]
    fn oracle_tag_sync_replaces_existing_rows() {
        let path = unique_temp_path("oracle-tags");
        let mut db = CardStatusDb::open(&path).expect("open db");

        let first = vec!["burn".to_string(), "card-draw".to_string()];
        let summary = db
            .replace_oracle_tags(&first)
            .expect("insert initial oracle tags");
        assert_eq!(summary.tags_replaced, 0);
        assert_eq!(summary.rows_inserted, 2);

        let second = vec![
            "burn".to_string(),
            "burn".to_string(),
            "removal".to_string(),
        ];
        let summary = db
            .replace_oracle_tags(&second)
            .expect("replace oracle tags");
        assert_eq!(summary.tags_replaced, 2);
        assert_eq!(summary.rows_inserted, 2);

        let tags: Vec<String> = {
            let mut stmt = db
                .connection()
                .prepare("SELECT tag FROM oracle_tag ORDER BY tag")
                .expect("prepare query");
            stmt.query_map([], |row| row.get(0))
                .expect("query rows")
                .collect::<Result<_, _>>()
                .expect("collect rows")
        };
        assert_eq!(tags, vec!["burn".to_string(), "removal".to_string()]);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn explicit_tag_replacement_clears_rows_even_when_new_rows_are_empty() {
        let path = unique_temp_path("empty-tag-replace");
        let mut db = CardStatusDb::open(&path).expect("open db");
        db.replace_tag_rows(&[TagImportRow {
            card_name: "Lightning Bolt".to_string(),
            tag: "burn".to_string(),
        }])
        .expect("seed burn row");

        let summary = db
            .replace_tag_rows_for_tags(&["burn".to_string()], &[])
            .expect("clear tag rows");
        assert_eq!(summary.tags_replaced, 1);
        assert_eq!(summary.rows_inserted, 0);

        let count: i64 = db
            .connection()
            .query_row(
                "SELECT COUNT(*) FROM card_tagging WHERE tag = 'burn'",
                [],
                |row| row.get(0),
            )
            .expect("count rows");
        assert_eq!(count, 0);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn build_local_tag_rows_filters_to_known_cards() {
        let local_cards = BTreeSet::from([
            "Abrade".to_string(),
            "Lightning Bolt".to_string(),
            "Wear // Tear".to_string(),
        ]);
        let tagged = vec![
            "Abrade".to_string(),
            "Missing Card".to_string(),
            "Wear / Tear".to_string(),
            "Abrade".to_string(),
        ];

        let rows = build_local_tag_rows("removal", &tagged, &local_cards);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].card_name, "Abrade");
        assert_eq!(rows[1].card_name, "Wear // Tear");
    }

    #[test]
    fn prune_cards_not_in_names_removes_compilations_and_tags() {
        let path = unique_temp_path("prune");
        let mut db = CardStatusDb::open(&path).expect("open db");

        let lightning = compile_snapshot_from_payload(&lightning_bolt_payload());
        let shock = compile_snapshot_from_payload(&CardPayload {
            name: "Shock".to_string(),
            parse_name: None,
            oracle_text: "Shock deals 2 damage to any target.".to_string(),
            raw_oracle_text: "Shock deals 2 damage to any target.".to_string(),
            metadata_lines: vec!["Mana cost: {R}".to_string(), "Type: Instant".to_string()],
            parse_input: "Mana cost: {R}\nType: Instant\nShock deals 2 damage to any target."
                .to_string(),
            other_face_name: None,
            linked_face_layout: None,
        });

        db.insert_snapshot_if_changed(&lightning)
            .expect("insert lightning");
        db.insert_snapshot_if_changed(&shock).expect("insert shock");
        db.replace_tag_rows(&[
            TagImportRow {
                card_name: "Lightning Bolt".to_string(),
                tag: "burn".to_string(),
            },
            TagImportRow {
                card_name: "Shock".to_string(),
                tag: "burn".to_string(),
            },
        ])
        .expect("seed tags");

        let summary = db
            .prune_cards_not_in_names(&["Lightning Bolt".to_string()])
            .expect("prune cards");
        assert_eq!(summary.distinct_cards_deleted, 1);
        assert_eq!(summary.compilation_rows_deleted, 1);
        assert_eq!(summary.tag_rows_deleted, 1);

        let remaining_cards: Vec<String> = {
            let mut stmt = db
                .connection()
                .prepare("SELECT card_name FROM latest_card_compilation ORDER BY card_name ASC")
                .expect("prepare remaining cards query");
            stmt.query_map([], |row| row.get(0))
                .expect("query remaining cards")
                .collect::<Result<_, _>>()
                .expect("collect remaining cards")
        };
        assert_eq!(remaining_cards, vec!["Lightning Bolt".to_string()]);

        let remaining_tag_rows: i64 = db
            .connection()
            .query_row(
                "SELECT COUNT(*) FROM card_tagging WHERE card_name = 'Shock'",
                [],
                |row| row.get(0),
            )
            .expect("count remaining shock tag rows");
        assert_eq!(remaining_tag_rows, 0);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn prune_compilation_history_to_latest_keeps_only_latest_snapshot_per_card() {
        let path = unique_temp_path("history-prune");
        let mut db = CardStatusDb::open(&path).expect("open db");

        let first_lightning = compile_snapshot_from_payload(&lightning_bolt_payload());
        let mut latest_lightning = first_lightning.clone();
        latest_lightning.content_hash = "lightning-bolt-v2".to_string();
        latest_lightning.similarity_score = 0.25;

        let shock = compile_snapshot_from_payload(&CardPayload {
            name: "Shock".to_string(),
            parse_name: None,
            oracle_text: "Shock deals 2 damage to any target.".to_string(),
            raw_oracle_text: "Shock deals 2 damage to any target.".to_string(),
            metadata_lines: vec!["Mana cost: {R}".to_string(), "Type: Instant".to_string()],
            parse_input: "Mana cost: {R}\nType: Instant\nShock deals 2 damage to any target."
                .to_string(),
            other_face_name: None,
            linked_face_layout: None,
        });

        db.insert_snapshot_if_changed(&first_lightning)
            .expect("insert first lightning snapshot");
        db.insert_snapshot_if_changed(&latest_lightning)
            .expect("insert latest lightning snapshot");
        db.insert_snapshot_if_changed(&shock)
            .expect("insert shock snapshot");

        let summary = db
            .prune_compilation_history_to_latest()
            .expect("prune compilation history");
        assert_eq!(summary.distinct_cards_retained, 2);
        assert_eq!(summary.compilation_rows_deleted, 1);

        let remaining_rows: Vec<(String, String)> = {
            let mut stmt = db
                .connection()
                .prepare(
                    "SELECT card_name, content_hash
                     FROM card_compilation
                     ORDER BY card_name ASC, id ASC",
                )
                .expect("prepare remaining compilation rows query");
            stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .expect("query remaining compilation rows")
                .collect::<Result<_, _>>()
                .expect("collect remaining compilation rows")
        };
        assert_eq!(
            remaining_rows,
            vec![
                (
                    "Lightning Bolt".to_string(),
                    "lightning-bolt-v2".to_string()
                ),
                ("Shock".to_string(), shock.content_hash.clone()),
            ]
        );

        let latest_hash = db
            .latest_snapshot_hash("Lightning Bolt")
            .expect("fetch latest lightning hash");
        assert_eq!(latest_hash.as_deref(), Some("lightning-bolt-v2"));

        let _ = fs::remove_file(path);
    }

    #[test]
    fn replace_registry_cards_stores_stripped_oracle_text_but_keeps_raw_parse_input() {
        let path = unique_temp_path("registry-strip");
        let mut db = CardStatusDb::open(&path).expect("open db");
        let file = cards_file(&[serde_json::json!({
            "name": "Sky Drake",
            "oracle_text": "Flying (This creature can't be blocked except by creatures with flying or reach.)",
            "mana_cost": "{1}{U}",
            "type_line": "Creature — Drake",
            "power": "2",
            "toughness": "1"
        })]);
        let rows = load_registry_cards(file.path().to_str().unwrap()).unwrap();
        let record = rows
            .get("Sky Drake")
            .expect("sky drake registry row")
            .clone();

        db.replace_registry_cards(&[record])
            .expect("replace registry row");

        let (oracle_text, raw_oracle_text, parse_input): (String, String, String) = db
            .connection()
            .query_row(
                "SELECT oracle_text, raw_oracle_text, parse_input FROM registry_card WHERE card_name = 'Sky Drake'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("query registry row");
        assert_eq!(oracle_text, "Flying");
        assert_eq!(
            raw_oracle_text,
            "Flying (This creature can't be blocked except by creatures with flying or reach.)"
        );
        assert!(parse_input.contains(
            "Flying (This creature can't be blocked except by creatures with flying or reach.)"
        ));

        let _ = fs::remove_file(path);
    }

    #[test]
    fn display_masks_semantics_needs_a_passing_display_and_a_full_band_gap() {
        assert!(display_masks_semantics(1.0, 0.99));
        assert!(display_masks_semantics(0.995, 0.5));
        // The semantic reading still passes beside a perfect display.
        assert!(!display_masks_semantics(1.0, 0.995));
        // A display under the floor masks nothing, however large the gap.
        assert!(!display_masks_semantics(0.98, 0.1));
        assert!(!display_masks_semantics(0.99, 0.99));
    }

    #[test]
    fn presentation_dependent_lines_are_matched_as_a_multiset() {
        let lines = |raw: &[&str]| raw.iter().map(|line| line.to_string()).collect::<Vec<_>>();
        let audit = lines(&["Flying.", "Draw a card.", "Draw a card.", "Prose line."]);
        // One duplicate and the prose line changed; order does not matter.
        let poisoned = lines(&["Draw a card.", "Flying.", "POISON."]);
        let (strict, dependent) = mark_presentation_dependent_lines(&audit, &poisoned);
        assert_eq!(dependent, 2);
        assert_eq!(
            strict,
            lines(&[
                "Flying.",
                "Draw a card.",
                PRESENTATION_DEPENDENT_LINE_MARKER,
                PRESENTATION_DEPENDENT_LINE_MARKER,
            ])
        );
        let (unchanged, none) = mark_presentation_dependent_lines(&audit, &audit);
        assert_eq!((unchanged, none), (audit.clone(), 0));
    }

    #[test]
    fn snapshot_records_display_and_strict_semantic_scores() {
        let snapshot = compile_snapshot_from_payload(&lightning_bolt_payload());
        assert_eq!(snapshot.display_similarity_score, Some(snapshot.similarity_score));
        assert_eq!(snapshot.semantic_similarity_score, Some(snapshot.similarity_score));
        assert_eq!(snapshot.presentation_dependent_lines, 0);
        assert!(!snapshot.display_masks_semantics);
        // Derived scores never enter the content hash.
        let mut rescored = snapshot.clone();
        rescored.display_similarity_score = Some(0.25);
        rescored.display_masks_semantics = true;
        assert_eq!(rescored.compute_content_hash(), snapshot.content_hash);

        let failed = compile_strict_snapshot_from_payload(&unsupported_policy_payload());
        assert_eq!(failed.parse_status, ParseStatus::ParseFailed);
        assert_eq!(failed.display_similarity_score, None);
        assert_eq!(failed.semantic_similarity_score, None);
        assert!(!failed.display_masks_semantics);
    }

    #[test]
    fn db_refreshes_semantic_render_scores_in_place_and_reports_masked_cards() {
        let path = unique_temp_path("semantic-render");
        let db = CardStatusDb::open(&path).expect("open db");
        let base = compile_snapshot_from_payload(&lightning_bolt_payload());
        assert!(db.insert_snapshot_if_changed(&base).expect("insert base"));
        assert!(db.latest_display_masked_cards().expect("report").is_empty());

        // Same content hash, new derived scores: refreshed without a new row.
        let mut masked = base.clone();
        masked.display_similarity_score = Some(1.0);
        masked.semantic_similarity_score = Some(0.4);
        masked.presentation_dependent_lines = 1;
        masked.display_masks_semantics = true;
        assert!(!db.insert_snapshot_if_changed(&masked).expect("rescore"));
        let rows: i64 = db
            .connection()
            .query_row("SELECT COUNT(*) FROM card_compilation", [], |row| row.get(0))
            .expect("count rows");
        assert_eq!(rows, 1);

        let mut other = compile_snapshot_from_payload(&lightning_bolt_payload());
        other.card_name = "Narrow Gap".to_string();
        other.display_similarity_score = Some(0.995);
        other.semantic_similarity_score = Some(0.9);
        other.display_masks_semantics = true;
        other.content_hash = other.compute_content_hash();
        let mut db = db;
        db.insert_snapshots_if_changed(&[other]).expect("batch insert");

        let report = db.latest_display_masked_cards().expect("report");
        assert_eq!(
            report.iter().map(|card| card.card_name.as_str()).collect::<Vec<_>>(),
            vec!["Lightning Bolt", "Narrow Gap"]
        );
        assert!((report[0].gap() - 0.6).abs() < 1e-6);
        assert_eq!(report[0].presentation_dependent_lines, 1);
        assert_eq!(report[0].similarity_score, base.similarity_score);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn db_without_semantic_render_columns_migrates_and_old_rows_stay_readable() {
        let path = unique_temp_path("semantic-render-legacy");
        {
            let conn = Connection::open(&path).expect("open legacy db");
            conn.execute_batch(
                "CREATE TABLE card_compilation (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    card_name TEXT NOT NULL,
                    oracle_text TEXT NOT NULL,
                    raw_oracle_text TEXT NOT NULL,
                    parse_status TEXT NOT NULL,
                    parse_error TEXT,
                    normalized_oracle_text TEXT,
                    compiled_text TEXT,
                    compiled_card_definition TEXT,
                    oracle_coverage REAL NOT NULL,
                    compiled_coverage REAL NOT NULL,
                    similarity_score REAL NOT NULL,
                    line_delta INTEGER NOT NULL,
                    semantic_mismatch INTEGER NOT NULL,
                    has_unimplemented INTEGER NOT NULL,
                    parse_lossy INTEGER NOT NULL DEFAULT 0,
                    parse_loss_reasons TEXT NOT NULL DEFAULT '',
                    parse_loss_count INTEGER NOT NULL DEFAULT 0,
                    compiled_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
                    content_hash TEXT NOT NULL,
                    UNIQUE(card_name, content_hash)
                 );
                 CREATE TABLE latest_card_observation (
                    card_name TEXT PRIMARY KEY,
                    compilation_id INTEGER NOT NULL,
                    agent_running INTEGER NOT NULL DEFAULT 0,
                    pr_created INTEGER NOT NULL DEFAULT 0
                 );
                 INSERT INTO card_compilation (
                    card_name, oracle_text, raw_oracle_text, parse_status,
                    oracle_coverage, compiled_coverage, similarity_score, line_delta,
                    semantic_mismatch, has_unimplemented, content_hash
                 ) VALUES ('Old Card', 'Draw a card.', 'Draw a card.', 'strict_compiled',
                    1.0, 1.0, 0.875, 0, 0, 0, 'old-hash');
                 INSERT INTO latest_card_observation (card_name, compilation_id) VALUES ('Old Card', 1);
                 PRAGMA user_version = 12;",
            )
            .expect("create legacy schema");
        }

        // Reporting never migrates: an unsynced DB is an explicit error.
        let read_only = CardStatusDb::open_read_only(&path).expect("open read-only");
        let error = read_only
            .latest_display_masked_cards()
            .expect_err("legacy DB has no semantic-render columns");
        assert!(error.to_string().contains("semantic-render"), "{error}");
        drop(read_only);

        let db = CardStatusDb::open(&path).expect("migrate legacy db");
        let version: i64 = db
            .connection()
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .expect("version");
        assert_eq!(version, DB_SCHEMA_VERSION);
        let (display, semantic, dependent, masked): (Option<f64>, Option<f64>, i64, bool) = db
            .connection()
            .query_row(
                "SELECT display_similarity_score, semantic_similarity_score,
                        presentation_dependent_lines, display_masks_semantics
                 FROM latest_card_compilation WHERE card_name = 'Old Card'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("old row reads through the migrated view");
        assert_eq!((display, semantic, dependent, masked), (None, None, 0, false));
        assert_eq!(
            db.latest_strict_compiled_scores().expect("scores").get("Old Card"),
            Some(&0.875)
        );
        assert!(db.latest_display_masked_cards().expect("report").is_empty());
        db.initialize().expect("migration is idempotent");
        let _ = fs::remove_file(path);
    }
}
