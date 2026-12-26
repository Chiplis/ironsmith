//! Stream lowered definitions and one-change reference probes for scripts/audit_card_references.py.
use ironsmith::ids::CardId;
use ironsmith_compiler::CardDefinitionBuilder;
use ironsmith_compiler::compiler_pipeline::parse_text_with_annotations_lowered_with_facts_context as lower;
use ironsmith_tools::{CardPayload, load_canonical_cards, load_card_payloads_by_names};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};

fn compile(name: &str, text: String) -> Value {
    catch_unwind(AssertUnwindSafe(|| {
        let builder = CardDefinitionBuilder::new(CardId::from_raw(1), name);
        let mut ctx =
            ironsmith_compiler::parse_context_for_builder(&builder.card_builder, &text, false);
        match lower(&mut ctx, builder, text) {
            Err(e) => json!({"error":format!("{e:?}")}),
            Ok(doc) => {
                let bound: std::collections::BTreeSet<_> = doc
                    .symbols
                    .bindings()
                    .iter()
                    .filter_map(|b| b.key.as_ref().map(|k| k.as_str()))
                    .collect();
                let keys =
                    ironsmith_tools::serde_tag_keys::tag_keys_of_serializable(&doc.definition);
                match serde_json::to_value(&doc.definition) {
                    Ok(def) => json!({"def":def,"bound":bound,"keys":keys}),
                    Err(e) => json!({"error":e.to_string()}),
                }
            }
        }
    }))
    .unwrap_or_else(|_| json!({"error":"compiler panic"}))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap_or_else(|| "cards.json".into());
    let mut cards = load_canonical_cards(&path)?;
    let mut names: Vec<_> = args.collect();
    if names.first().is_some_and(|s| s == "--extra-faces") {
        names.remove(0);
        let linked: Vec<_> = cards
            .values()
            .filter(|p| p.name.contains(" // "))
            .map(|p| p.name.clone())
            .collect();
        cards.clear();
        for (parent, faces) in load_card_payloads_by_names(&path, &linked)? {
            for (i, mut face) in faces.into_iter().enumerate().skip(1) {
                face.parse_name = Some(face.name.clone());
                face.name = format!("{} [face {} of {parent}]", face.name, i + 1);
                cards.insert(face.name.clone(), face);
            }
        }
    }
    if !names.is_empty() {
        cards.retain(|_, c| names.contains(&c.name));
    }
    let count = AtomicUsize::new(0);
    let pool = rayon::ThreadPoolBuilder::new()
        .stack_size(64 * 1024 * 1024)
        .build()?;
    pool.install(|| {
        cards.par_iter().for_each(|(_, card)| {
            export(card);
            let done = count.fetch_add(1, Ordering::Relaxed) + 1;
            if done % 1000 == 0 || done == cards.len() {
                eprintln!("{done}/{}", cards.len());
            }
        })
    });
    Ok(())
}

fn export(card: &CardPayload) {
    let name = card.parse_name.as_deref().unwrap_or(&card.name);
    // Mirror definition_from_payload's Oracle-only retry, retaining the
    // metadata failure so reports do not count it as a clean compile.
    let mut input = &card.parse_input;
    let mut base = compile(name, input.clone());
    if let Some(error) = base.get("error").cloned() {
        input = &card.oracle_text;
        base = compile(name, input.clone());
        base["initial_error"] = error;
    }
    let mut variants = Vec::new();
    if base.get("def").is_some() {
        for (from, to) in [
            (
                "the next combat this turn",
                "the next combat phase this turn",
            ),
            (
                "the next combat phase this turn",
                "the next combat this turn",
            ),
            ("that creature", "it"),
            ("that permanent", "it"),
            ("that artifact", "it"),
            ("that card", "it"),
            ("that spell", "it"),
            ("that land", "it"),
            ("It gains ", "That creature gains "),
            ("Untap it.", "Untap that creature."),
            ("Tap it.", "Tap that creature."),
            ("Destroy it.", "Destroy that creature."),
            ("Exile it.", "Exile that creature."),
        ] {
            if !card.oracle_text.contains(from) {
                continue;
            }
            if to.contains("creature") && !card.oracle_text.contains("target creature") {
                continue;
            }
            if let Some((prefix, tail)) = input.split_once(from) {
                if tail.starts_with(|c: char| c.is_alphanumeric() || c == '\'' || c == '’')
                    || prefix.ends_with(char::is_alphanumeric)
                {
                    continue;
                }
                variants.push(json!({"from":from,"to":to,"result":compile(name,format!("{prefix}{to}{tail}"))}));
            }
        }
    }
    println!(
        "{}",
        json!({"name":card.name,"text":card.oracle_text,"base":base,"variants":variants})
    );
}
