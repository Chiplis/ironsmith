//! Inspect the replaced token proposal before any of its 387 million objects are allocated.
use super::*;
use ironsmith::{
    decision::SelectFirstDecisionMaker,
    events::{
        CreateTokensEvent, Event, EventCause,
        processing::{TraitEventResult, process_trait_event_with_dm_and_applied_effects},
        tokens::additional_token_object,
    },
};
use ironsmith_core::AdditionalTokenKind::{Clue, Food, Treasure};
pub(super) fn run(c: &Case) {
    let mut g = game();
    for _ in 0..18 {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    }
    g.refresh_continuous_state().unwrap();
    for input in [Treasure, Food, Clue] {
        let ev = CreateTokensEvent::with_token_cause(
            A,
            1,
            additional_token_object(input, A),
            EventCause::effect(),
        );
        let result = process_trait_event_with_dm_and_applied_effects(
            &mut g,
            Event::new_with_provenance(ev, Default::default()),
            &mut SelectFirstDecisionMaker,
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
        let (TraitEventResult::Modified(event) | TraitEventResult::Proceed(event)) = result else {
            panic!("token proposal not completed")
        };
        let batch = ironsmith::events::downcast_event::<CreateTokensEvent>(event.inner()).unwrap();
        assert_eq!(batch.count, 0);
        for kind in [Treasure, Food, Clue] {
            let count: u64 = batch
                .additional_tokens
                .iter()
                .filter(|(k, _)| *k == kind)
                .map(|(_, n)| u64::from(*n))
                .sum();
            assert_eq!(count, 129_140_163, "{input:?} becomes {kind:?}");
        }
    }
}
