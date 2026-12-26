//! cargo run --profile test-fast -p ironsmith-tools --example audit_source_references -- cards.json
//! Report candidates for review. A delayed "it" can legitimately mean the source.
use ironsmith::AbilityKind;
use ironsmith::effect::Effect;
use ironsmith::effects::{ApplyContinuousEffect, ScheduleDelayedTriggerEffect};
use ironsmith::target::{ChooseSpec, SourceReferenceSurface};
use ironsmith_tools::{compile_runtime_definition_from_payload, load_canonical_cards};
use rayon::prelude::*;
use std::collections::BTreeSet;

fn inspect(effect: &Effect, delayed: bool, findings: &mut BTreeSet<String>) {
    if let Some(change) = effect.downcast_ref::<ApplyContinuousEffect>()
        && let Some(spec) = &change.target_spec
        && matches!(spec.unhinted(), ChooseSpec::Source)
        && let Some(SourceReferenceSurface::ThisPermanentType(noun)) =
            spec.source_reference_surface()
        && (noun.starts_with("that ") || (delayed && noun == "it"))
    {
        findings.insert(format!("delayed={delayed}\t{noun} -> Source"));
    }
    let delayed = delayed
        || effect
            .downcast_ref::<ScheduleDelayedTriggerEffect>()
            .is_some();
    effect.visit_child_effects(&mut |child| inspect(child, delayed, findings));
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "cards.json".into());
    let cards = load_canonical_cards(&path)?;
    let candidates: Vec<_> = cards
        .values()
        .filter(|card| {
            let text = card.oracle_text.to_ascii_lowercase();
            text.contains("that ") || text.split(|c: char| !c.is_alphabetic()).any(|w| w == "it")
        })
        .collect();
    let pool = rayon::ThreadPoolBuilder::new()
        .stack_size(64 * 1024 * 1024)
        .build()?;
    let rows = pool.install(|| {
        candidates
            .par_iter()
            .map(|card| {
                let def = compile_runtime_definition_from_payload(card).ok()?;
                let mut findings = BTreeSet::new();
                let programs = def
                    .abilities
                    .iter()
                    .filter_map(|ability| match &ability.kind {
                        AbilityKind::Activated(a) => Some(&a.effects),
                        AbilityKind::Triggered(t) => Some(&t.effects),
                        _ => None,
                    });
                for program in def.spell_effect.iter().chain(programs) {
                    for effect in program.all_effects() {
                        inspect(effect, false, &mut findings);
                    }
                }
                Some(findings)
            })
            .collect::<Vec<_>>()
    });
    let mut flagged = 0;
    let mut skipped = 0;
    for (card, row) in candidates.iter().zip(rows) {
        let Some(findings) = row else {
            skipped += 1;
            eprintln!("compile failed\t{}", card.name);
            continue;
        };
        flagged += usize::from(!findings.is_empty());
        for finding in findings {
            println!("{}\t{finding}", card.name);
        }
    }
    eprintln!(
        "{} cards, {} selected, {skipped} failed, {flagged} flagged",
        cards.len(),
        candidates.len()
    );
    Ok(())
}
