//! The web session's populate_companion_designations takes final selections.
//! Probe whether a late announcement can still be made after B designates.
//! The engine has no decline action. This must never count as a passing test.
use super::*;
use ironsmith::ManaCost;

pub(super) fn run(c: &Case) {
    let mut g = game();
    let mut setup = |p| {
        // A deck of 80 uniquely named instants is legal for each subject.
        let cost = if c.name.starts_with("Gyruda") { 2 } else { 3 };
        let deck: Vec<_> = (0..80)
            .map(|i| {
                let d = CardDefinitionBuilder::new(CardId::new(), &format!("Instant {i}"))
                    .card_types(vec![CardType::Instant])
                    .mana_cost(ManaCost::new().add_generic(cost))
                    .build();
                g.create_object_from_definition(&d, p, Zone::Library)
            })
            .collect();
        (
            deck,
            g.create_object_from_definition(&c.def, p, Zone::OutsideGame),
        )
    };
    let (first, a) = setup(A);
    let (second, b) = setup(B);
    assert_eq!(g.turn_store.turn_order[0], A);
    g.designate_companion(B, b, &second, 60).unwrap();
    assert_eq!(g.player(B).unwrap().companion, Some(b));
    assert_eq!(g.player(A).unwrap().companion, None);
    assert!(g.designate_companion(B, b, &second, 60).is_err());
    // No explicit choice to decline was recorded. Detect changes to this
    // limitation so the probe can be replaced when ordering becomes available.
    g.designate_companion(A, a, &first, 60)
        .expect("review newly enforced reveal order");
    assert_eq!(g.player(A).unwrap().companion, Some(a));
}
