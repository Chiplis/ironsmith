use super::*;
use ironsmith::{
    DecisionMaker, Effect, ObjectFilter, StackEntry, TriggerQueue,
    decision::SelectFirstDecisionMaker,
    decisions::context::BooleanContext,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    triggers::Trigger,
};

struct Place {
    accepted: usize,
    cards: Vec<ironsmith::ids::StableId>,
    offers: Vec<String>,
}
impl DecisionMaker for Place {
    fn decide_boolean(&mut self, g: &GameState, ctx: &BooleanContext) -> bool {
        assert!(ctx.can_accept);
        assert!(
            g.stack.iter().all(|e| !e.is_ability),
            "entry triggers must wait"
        );
        // Keep a bounded trace of the actual prompt and all four physical
        // cards, including their current incarnations, for failure reports.
        let cards = self
            .cards
            .iter()
            .map(|&stable| {
                g.find_object_by_stable_id(stable)
                    .map(|id| (id, g.object(id).unwrap().zone))
            })
            .collect::<Vec<_>>();
        self.offers.push(format!(
            "{:?} from {:?}: {} cards={cards:?} stack={:?}",
            ctx.player,
            ctx.source,
            ctx.description,
            g.stack.iter().map(|e| e.object_id).collect::<Vec<_>>()
        ));
        assert!(
            self.offers.len() <= 2,
            "unexpected third offer: {:?}",
            self.offers
        );
        self.offers.len() <= self.accepted
    }
}

pub(super) fn run(c: &Case) {
    let mut g = game();
    let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let observer = CardDefinitionBuilder::new(CardId::new(), "Entry observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::enters_battlefield(ObjectFilter::creature(), None),
            vec![Effect::gain_life(1)],
        )
        .build();
    for who in [B, A] {
        g.create_object_from_definition(&observer, who, Zone::Battlefield);
    }
    let mut ids = vec![];
    for ty in [
        CardType::Land,
        CardType::Instant,
        CardType::Creature,
        CardType::Creature,
    ] {
        let d = CardDefinitionBuilder::new(CardId::new(), "Revealed card")
            .card_types(vec![ty])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let id = g.create_object_from_definition(&d, A, Zone::Library);
        ids.push(g.object(id).unwrap().stable_id);
    }
    g.push_to_stack(StackEntry::new(spell, A));
    let mut dm = Place {
        accepted: if c.scenario == "decline" { 1 } else { 2 },
        cards: ids.clone(),
        offers: vec![],
    };
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(dm.offers.len(), 2, "offers: {:?}", dm.offers);
    assert!(g.stack.is_empty());
    let zones: Vec<_> = ids
        .iter()
        .map(|id| {
            g.object(g.find_object_by_stable_id(*id).unwrap())
                .unwrap()
                .zone
        })
        .collect();
    use Zone::{Battlefield, Exile, Library};
    if dm.accepted == 1 {
        assert_eq!(
            zones,
            [Library, Library, Exile, Battlefield],
            "offers: {:?}",
            dm.offers
        );
    } else {
        assert_eq!(
            zones,
            [Library, Exile, Battlefield, Battlefield],
            "offers: {:?}",
            dm.offers
        );
    }
    if c.scenario == "triggers" {
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(q.entries.len(), 4);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
        assert_eq!(
            g.stack.iter().map(|e| e.controller).collect::<Vec<_>>(),
            [A, A, B, B]
        );
    }
}
