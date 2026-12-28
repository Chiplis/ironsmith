//! Generic reminders test the keyword action independently of the enclosing
//! spell or ability. Named exceptions execute the actual affected card.
use super::*;
use ironsmith::{
    ChooseSpec, ColorSet, Comparison, DecisionMaker, Effect, EffectContext, EffectExecutor,
    ObjectFilter, PlayerFilter, StackEntry, Subtype, Supertype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::SelectObjectsContext,
    effects::RingTemptsYouEffect,
    events::KeywordActionKind,
    execute_effect,
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::ObjectKind,
    triggers::{RingBearerChosenTrigger, Trigger, TriggerContext, check_triggers},
};

struct Choose(ObjectId);
impl DecisionMaker for Choose {
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        assert_eq!(c.player, A);
        assert!(c.candidates.iter().any(|x| x.id == self.0));
        vec![self.0]
    }
}
fn ring(c: &Case) {
    let mut g = game();
    let call = c.scenario == "ring_call";
    let source = g.create_object_from_definition(
        &c.def,
        A,
        if call { Zone::Battlefield } else { Zone::Stack },
    );
    let outsider = CardDefinitionBuilder::new(CardId::new(), "Opponent's creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let theirs = g.create_object_from_definition(&outsider, B, Zone::Battlefield);
    let tempted = Trigger::keyword_action(KeywordActionKind::RingTemptsYou, PlayerFilter::You);
    let chosen = Trigger::new(RingBearerChosenTrigger {
        player: PlayerFilter::You,
    });
    let mut candidates = vec![];
    for step in 1..=5 {
        if step == 2 {
            candidates.push(creature(&mut g, "First", 1, 1));
        }
        if step == 4 {
            candidates.push(creature(&mut g, "Second", 2, 2));
        }
        let desired = match step {
            1 => None,
            2 | 3 | 5 => Some(candidates[0]),
            _ => Some(candidates[1]),
        };
        let mut dm = Choose(desired.unwrap_or(theirs));
        let outcome = RingTemptsYouEffect::you()
            .execute(
                &mut g,
                &mut EffectContext::new_default(source, A).with_decision_maker(&mut dm),
            )
            .unwrap();
        assert_eq!(g.current_ring_bearer(A), desired);
        assert_eq!(g.ring_temptations(A), step);
        assert_eq!(g.ring_level(A), step.min(4));
        assert_eq!(g.ring_level(B), 0);
        assert_eq!(g.current_ring_bearer(B), None);
        g.refresh_continuous_state().unwrap();
        for &id in &candidates {
            assert_eq!(
                g.current_characteristics(id)
                    .unwrap()
                    .supertypes
                    .contains(&Supertype::Legendary),
                Some(id) == desired
            );
        }
        let event = &outcome.events[0];
        let view = TriggerContext::for_source(source, A, &g);
        assert!(tempted.matches(event, &view));
        assert_eq!(chosen.matches(event, &view), desired.is_some());
        assert!(!tempted.matches(event, &TriggerContext::for_source(theirs, B, &g)));
        if call {
            assert_eq!(
                check_triggers(&g, event)
                    .iter()
                    .filter(|e| e.source == source)
                    .count(),
                usize::from(desired.is_some())
            );
        }
    }
}
fn army(g: &mut GameState, owner: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Veterans")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Army, Subtype::Human])
        .power_toughness(PowerToughness::fixed(1, 2))
        .build();
    g.create_object_from_definition(&d, owner, Zone::Battlefield)
}
fn armies(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            g.current_controller(id) == Some(A)
                && g.calculated_subtypes(id).contains(&Subtype::Army)
        })
        .collect()
}
fn count(g: &GameState, id: ObjectId) -> u32 {
    g.counter_count(id, CounterType::PlusOnePlusOne)
}
fn amass(g: &mut GameState, src: ObjectId, kind: Option<Subtype>, n: i32) {
    let mut ctx = EffectContext::new_default(src, A);
    execute_effect(g, &Effect::amass(kind, n), &mut ctx).unwrap();
}
fn choose(c: &Case, kind: Subtype) {
    for n in [0, 3] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let other = army(&mut g, B);
        let first = army(&mut g, A);
        let second = army(&mut g, A);
        let mut dm = Choose(second);
        let mut ctx = EffectContext::new_default(src, A).with_decision_maker(&mut dm);
        execute_effect(
            &mut g,
            &Effect::amass(Some(kind), n).tag("chosen-army"),
            &mut ctx,
        )
        .unwrap();
        assert_eq!(ctx.get_tagged("chosen-army").unwrap().object_id, second);
        assert_eq!(armies(&g).len(), 2);
        assert_eq!(count(&g, second), n as u32);
        for id in [first, other] {
            assert_eq!(count(&g, id), 0);
            assert!(!g.calculated_subtypes(id).contains(&kind));
        }
        for ty in [Subtype::Army, Subtype::Human, kind] {
            assert!(g.calculated_subtypes(second).contains(&ty));
        }
    }
}
fn make(c: &Case, kind: Subtype) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let other = army(&mut g, B);
    let mut observers = vec![];
    for power in [0, 2] {
        let d = CardDefinitionBuilder::new(CardId::new(), "Entry observer")
            .card_types(vec![CardType::Enchantment])
            .with_trigger(
                Trigger::enters_battlefield(
                    ObjectFilter::creature().with_power(Comparison::Equal(power)),
                    None,
                ),
                vec![],
            )
            .build();
        observers.push(g.create_object_from_definition(&d, A, Zone::Battlefield));
    }
    let default = c.scenario == "default_zombie";
    amass(&mut g, src, if default { None } else { Some(kind) }, 2);
    let [id]: [ObjectId; 1] = armies(&g).try_into().unwrap();
    assert_eq!(g.object(id).unwrap().kind, ObjectKind::Token);
    assert!(g.object_has_card_type(id, CardType::Creature));
    assert_eq!(g.current_colors(id), Some(ColorSet::BLACK));
    assert!(g.calculated_subtypes(id).contains(&kind));
    assert_eq!(count(&g, other), 0);
    assert_eq!(count(&g, id), 2);
    assert_eq!(
        (g.calculated_power(id), g.calculated_toughness(id)),
        (Some(2), Some(2))
    );
    if c.scenario.starts_with("entry_") {
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(
            q.entries
                .iter()
                .filter(|e| e.source == observers[0])
                .count(),
            1,
            "must see the 0/0 entry"
        );
        assert!(!q.entries.iter().any(|e| e.source == observers[1]));
    }
    amass(&mut g, src, Some(Subtype::Orc), 3);
    assert_eq!(armies(&g), vec![id]);
    assert_eq!(count(&g, id), 5);
    for ty in [kind, Subtype::Orc, Subtype::Army] {
        assert!(g.calculated_subtypes(id).contains(&ty));
    }
}
fn resolve(g: &mut GameState, def: &CardDefinition, targets: Vec<Target>) {
    let spell = g.create_object_from_definition(def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, A).with_targets(targets).with_x(0));
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn illegal(c: &Case, kind: Subtype) {
    // The generic note accompanies even nontargeted amass cards. Use a
    // targeted control spell for those, and Bleeding Edge for its own ruling.
    let d = CardDefinitionBuilder::new(CardId::new(), "Targeted amass")
        .card_types(vec![CardType::Sorcery])
        .with_spell_effect(vec![
            Effect::tap(ChooseSpec::target_creature()),
            Effect::amass(Some(kind), 2),
        ])
        .build();
    let actual = c.scenario == "bleeding";
    for legal in [true, false] {
        let mut g = game();
        let id = creature(&mut g, "Target", 4, 4);
        let source =
            g.create_object_from_definition(if actual { &c.def } else { &d }, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(source, A).with_targets(vec![Target::Object(id)]));
        if !legal {
            g.move_object_by_effect(id, Zone::Hand).unwrap();
        }
        resolve_stack_entry_with(&mut g, &mut First)
            .unwrap()
            .expect_complete();
        assert_eq!(armies(&g).len(), usize::from(legal));
        if legal {
            let token = armies(&g)[0];
            assert_eq!(count(&g, token), 2);
            assert!(g.calculated_subtypes(token).contains(&kind));
        }
    }
    if actual {
        let mut g = game();
        resolve(&mut g, &c.def, vec![]);
        assert_eq!(count(&g, armies(&g)[0]), 2);
    }
}
fn named(c: &Case) {
    let mut g = game();
    match c.scenario.as_str() {
        "assault" => {
            for existing in [true, false] {
                let mut g = game();
                let old = existing.then(|| army(&mut g, A));
                resolve(&mut g, &c.def, vec![]);
                let [a]: [ObjectId; 1] = armies(&g).try_into().unwrap();
                assert_eq!(count(&g, a), 0);
                assert!(g.calculated_subtypes(a).contains(&Subtype::Orc));
                check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
                assert_eq!(armies(&g), old.into_iter().collect::<Vec<_>>());
            }
        }
        "bard" | "mauhur" => {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            amass(&mut g, src, Some(Subtype::Orc), 2);
            let mut totals = armies(&g)
                .into_iter()
                .map(|id| count(&g, id))
                .collect::<Vec<_>>();
            totals.sort();
            if c.scenario == "bard" {
                assert_eq!(totals, vec![0, 2]);
                check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
                assert_eq!(armies(&g).len(), 1);
                assert_eq!(count(&g, armies(&g)[0]), 2);
            } else {
                assert_eq!(totals, vec![3]);
            }
        }
        "commence" => {
            for _ in 0..3 {
                g.create_object_from_definition(&c.def, A, Zone::Library);
            }
            g.create_object_from_definition(&c.def, A, Zone::Hand);
            resolve(&mut g, &c.def, vec![]);
            assert_eq!(g.players[0].hand.len(), 3);
            assert_eq!(count(&g, armies(&g)[0]), 3);
        }
        "toll" => {
            resolve(&mut g, &c.def, vec![Target::Player(B)]);
            assert_eq!(count(&g, armies(&g)[0]), 1);
        }
        _ => unreachable!(),
    }
}
fn entry(c: &Case, kind: Subtype, amount: Option<&str>) {
    let mut g = game();
    resolve(&mut g, &c.def, vec![]);
    let permanent = *g.battlefield.iter().next().unwrap();
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert!(armies(&g).is_empty());
    assert_eq!(g.ring_level(A), 0);
    resolve_stack_entry_with(&mut g, &mut First)
        .unwrap()
        .expect_complete();
    if let Some(n) = amount {
        let [id]: [ObjectId; 1] = armies(&g).try_into().unwrap();
        assert!(g.calculated_subtypes(id).contains(&kind));
        assert_eq!(count(&g, id), n.parse::<u32>().unwrap());
    } else {
        assert_eq!(g.current_ring_bearer(A), Some(permanent));
        assert_eq!(g.ring_level(A), 1);
    }
}
pub(super) fn run(c: &Case) {
    let key = c.scenario.as_str();
    let (family, subtype) = key.split_once('_').unwrap_or((key, "zombie"));
    let mut parts = subtype.split('_');
    let kind = match parts.next().unwrap() {
        "goblin" => Subtype::Goblin,
        "orc" => Subtype::Orc,
        "sliver" => Subtype::Sliver,
        _ => Subtype::Zombie,
    };
    match family {
        "etb" => entry(c, kind, parts.next()),
        "ring" => ring(c),
        "choose" | "tagged" => choose(c, kind),
        "create" | "mix" | "entry" | "default" => make(c, kind),
        "illegal" | "bleeding" => illegal(c, kind),
        _ => named(c),
    }
}
