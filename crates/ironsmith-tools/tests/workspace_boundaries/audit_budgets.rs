//! Enforce the parser audits instead of merely keeping them wired.
//!
//! Each audit reports debt the migration has not paid off yet, so a
//! zero-findings gate would fail on work that is already known and tracked. A
//! recorded budget is the enforceable form of that: the release gate runs every
//! audit and fails when a finding count rises, so the numbers can only move
//! down. Lower the budget in the same change that removes the findings.

use std::process::Command;

use super::workspace_root;

/// Reconciled against the custom-mechanics checkpoints on 2026-11-05 and
/// lowered on 2026-11-21. See architecture/parser-refactor-ledger.md for the
/// measured debt and rationale.
/// The audit now reads the same ownership schema as its tool, including the
/// existing recognizer/resolver coupling and test-only orchestrator edges.
const ARCHITECTURE_BUDGET: usize = 12;

/// Manual-parser sections still recognized by hand-rolled scans rather than
/// typed leaves. Raised 2026-11-21 (ledger): XMage-suite and card-scoring
/// readers added since 2026-11-06. Raised 2026-12-28 (ledger): ruling fixes.
const MANUAL_PARSER_BUDGET: usize = 1761;

/// Production modules over the 1,000-line limit.
const MODULE_SIZE_BUDGET: usize = 144;

/// Spans the sentence rules parse more than once for a card. The rules are
/// memoized per card, so this can only rise if a new entry bypasses the memo;
/// the sample keeps the gate fast and is deterministic.
const REDUNDANT_PARSE_BUDGET: usize = 0;

/// First-match ladders in production parser modules: runs of three or more
/// `if` statements that each try a recognizer and return on its match, so the
/// order they are written in decides the language wherever two accept the same
/// input. Item 4 tables each ladder as a registry that collects candidates.
/// Raised 2026-11-21 (ledger): trigger-clause and filter entry ladders added
/// since 2026-11-06. Raised 2026-12-28 (ledger): ruling fixes.
const FIRST_MATCH_LADDER_BUDGET: usize = 211;

/// Registries that still resolve by registration order while their overlaps
/// are being resolved. Each flips to strict ambiguity-aware resolution when its
/// overlaps on the corpus reach zero.
const RANKED_REGISTRY_BUDGET: usize = 14;

/// Inputs on which a ranked registry's order, not its grammar, chose the
/// reading, over every 50th card.
/// Grammar sites that mint or compare string reference keys instead of
/// binding a scoped symbol (item 6). Enforced by `audit_reference_keys`.
/// Lowered 2026-12-29 (ledger) after reusing scoped helper tags.
const REFERENCE_KEY_BUDGET: usize = 1285;
/// Variants of the god AST enums (item 7): each typed family extracted lowers these.
/// Effect and predicate raised 2026-11-21 (ledger): `EffectAst::WithExiledSpell`
/// and `PredicateAst::InCombatPhase`.
const ACTION_VARIANT_BUDGET: usize = 27;
const EFFECT_VARIANT_BUDGET: usize = 69;
const PREDICATE_VARIANT_BUDGET: usize = 88;

// The chain grammar now preserves the enclosing may and comma-then scope.
const REGISTRY_OVERLAP_BUDGET: usize = 6;

fn audit_output(binary: &str, arguments: &[&str]) -> String {
    let root = workspace_root();
    let output = Command::new(binary)
        .args(arguments)
        .current_dir(&root)
        .output()
        .unwrap_or_else(|err| panic!("failed to run {binary}: {err}"));
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    // This audit intentionally exits 1 when it reports size debt; the exact
    // count below enforces that debt. Signals and all other failures are errors.
    let reported_size_debt = binary == env!("CARGO_BIN_EXE_audit_parser_module_sizes")
        && output.status.code() == Some(1);
    assert!(output.status.success() || reported_size_debt, "{binary} failed ({}):\n{}\n{}",
        output.status, stdout, String::from_utf8_lossy(&output.stderr));

    assert!(
        !stdout.trim().is_empty(),
        "{binary} produced no report; the gate cannot enforce an audit it cannot read"
    );
    stdout
}

fn reported_count(report: &str, label: &str) -> usize {
    let line = report
        .lines()
        .find(|line| line.trim_start().starts_with(label))
        .unwrap_or_else(|| panic!("audit report is missing `{label}`:\n{report}"));
    line.rsplit(':')
        .next()
        .and_then(|count| count.trim().parse::<usize>().ok())
        .unwrap_or_else(|| panic!("could not read a count from `{line}`"))
}

fn assert_within_budget(name: &str, count: usize, budget: usize) {
    assert!(
        count <= budget,
        "{name} findings rose from {budget} to {count}. This audit is enforced: either \
         remove the new findings, or, if the increase is intended, say so in the \
         architecture progress doc and raise the budget deliberately."
    );
    assert!(
        count == budget,
        "{name} findings fell from {budget} to {count}. Lower the budget in this change so \
         the gate keeps the ground you just took."
    );
}

#[test]
pub(super) fn parser_architecture_audit_is_enforced() {
    let report = audit_output(env!("CARGO_BIN_EXE_audit_parser_architecture"), &[]);
    assert_within_budget(
        "architecture",
        reported_count(&report, "active findings:"),
        ARCHITECTURE_BUDGET,
    );
}

#[test]
pub(super) fn manual_parser_audit_is_enforced() {
    let report = audit_output(env!("CARGO_BIN_EXE_audit_manual_parser_sections"), &[]);
    assert_within_budget(
        "manual-parser",
        reported_count(&report, "total_sections:"),
        MANUAL_PARSER_BUDGET,
    );
}

#[test]
pub(super) fn parser_module_size_audit_is_enforced() {
    let report = audit_output(env!("CARGO_BIN_EXE_audit_parser_module_sizes"), &[]);
    assert_within_budget(
        "module-size",
        reported_count(&report, "module-size findings:"),
        MODULE_SIZE_BUDGET,
    );
}

#[test]
pub(super) fn redundant_parse_audit_is_enforced() {
    let report = audit_output(
        env!("CARGO_BIN_EXE_audit_redundant_parses"),
        &["--every", "50"],
    );
    assert_within_budget(
        "redundant-parse",
        reported_count(&report, "redundant parses:"),
        REDUNDANT_PARSE_BUDGET,
    );
}

#[test]
pub(super) fn first_match_ladder_audit_is_enforced() {
    let report = audit_output(env!("CARGO_BIN_EXE_audit_first_match_ladders"), &[]);
    assert_within_budget(
        "first-match-ladder",
        reported_count(&report, "first-match ladders:"),
        FIRST_MATCH_LADDER_BUDGET,
    );
}

#[test]
pub(super) fn ranked_registry_audit_is_enforced() {
    let report = audit_output(
        env!("CARGO_BIN_EXE_audit_registry_overlaps"),
        &["--every", "50"],
    );
    assert_within_budget(
        "ranked-registry",
        reported_count(&report, "ranked registries:"),
        RANKED_REGISTRY_BUDGET,
    );
    assert_within_budget(
        "registry-overlap",
        reported_count(&report, "registry overlaps:"),
        REGISTRY_OVERLAP_BUDGET,
    );
}

#[test]
pub(super) fn ast_variant_audit_is_enforced() {
    let report = audit_output(env!("CARGO_BIN_EXE_audit_ast_variants"), &[]);
    assert_within_budget(
        "action-variant",
        reported_count(&report, "SubjectVerbActionAst variants:"),
        ACTION_VARIANT_BUDGET,
    );
    assert_within_budget(
        "effect-variant",
        reported_count(&report, "EffectAst variants:"),
        EFFECT_VARIANT_BUDGET,
    );
    assert_within_budget(
        "predicate-variant",
        reported_count(&report, "PredicateAst variants:"),
        PREDICATE_VARIANT_BUDGET,
    );
}

#[test]
pub(super) fn reference_key_audit_is_enforced() {
    let report = audit_output(env!("CARGO_BIN_EXE_audit_reference_keys"), &[]);
    assert_within_budget(
        "reference-key",
        reported_count(&report, "reference key sites:"),
        REFERENCE_KEY_BUDGET,
    );
}
