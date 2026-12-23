use super::*;
use crate::lexer::lex_line;

#[test]
fn targeted_graveyard_exile_accepts_a_named_counter_payload() {
    let tokens = lex_line(
        "exile up to one target Assassin creature card from your graveyard with a memory counter on it",
        0,
    )
    .expect("exile-with-counter sentence should lex");
    let effects =
        parse_exile_source_with_counters_sentence(SubjectVerbPrimitiveClause::new(&tokens))
            .expect("exile-with-counter sentence should parse")
            .expect("typed exile-with-counter shape should match");
    let debug = format!("{effects:#?}");

    assert_eq!(effects.len(), 2, "{debug}");
    assert!(debug.contains("action: Exile"), "{debug}");
    assert!(debug.contains("action: PutCounters"), "{debug}");
    assert!(matches!(
        effects.get(1),
        Some(EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action: SubjectVerbActionAst::Counters(CounterActionAst::PutCounters {
                counter_type: crate::CounterType::Named(name),
                ..
            }),
            ..
        })) if name.as_str() == "memory"
    ));
    assert!(matches!(
        effects.first(),
        Some(EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action: SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Exile {
                target: TargetAst::WithCount(inner, _),
                ..
            }),
            ..
        })) if matches!(
            inner.as_ref(),
            TargetAst::Object(filter, ..) if filter.zone == Some(Zone::Graveyard)
        )
    ));
}
