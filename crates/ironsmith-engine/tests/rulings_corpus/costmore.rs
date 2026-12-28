//! Exercise conditions before announcement, after paying costs, and at resolution.
use super::*;
use ironsmith::{
    DecisionMaker, LegalAction, ManaCost, ManaSymbol, PriorityLoopState, PriorityResponse,
    StackEntry, Step, Subtype, Target, TriggerQueue, compute_legal_actions,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::{
        BooleanContext, DecisionContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        CastStage, apply_decision_context_with_dm as answer,
        apply_priority_response_with_dm as respond, resolve_stack_entry_with,
    },
};
fn symbol(p: u8) -> ManaSymbol {
    use ManaSymbol::*;
    match p {
        b'C' => Colorless,
        b'U' => Blue,
        b'R' => Red,
        b'B' => Black,
        b'G' => Green,
        b'W' => White,
        _ => panic!("invalid color"),
    }
}
fn fund(g: &mut GameState, pips: &str) {
    for p in pips.bytes() {
        g.player_mut(A).unwrap().mana_pool.add(symbol(p), 1);
    }
}
fn body(types: Vec<Subtype>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Subject")
        .card_types(vec![CardType::Creature])
        .subtypes(types)
        .power_toughness(PowerToughness::fixed(3, 3))
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
fn abilities(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    compute_legal_actions(g,A).unwrap().into_iter().filter(|a|matches!(a,LegalAction::ActivateAbility{source,..}|LegalAction::ActivateManaAbility{source,..} if *source==id)).collect()
}
fn activate(g: &GameState, id: ObjectId) -> LegalAction {
    abilities(g, id)
        .into_iter()
        .find(|a| matches!(a, LegalAction::ActivateAbility { .. }))
        .expect("ordinary activation")
}

#[derive(Default)]
struct Pay {
    target: Option<ObjectId>,
    preferred: Vec<ObjectId>,
    seen: Vec<(PlayerId, Vec<ObjectId>)>,
    yes: bool,
}
impl DecisionMaker for Pay {
    fn decide_number(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        // Direct mana activations announce X synchronously inside the special action.
        if c.is_x_value
            && self.preferred.len() == 1
            && g.object(self.preferred[0])
                .is_some_and(|o| o.kind == ironsmith::ObjectKind::Token)
        {
            assert!(
                (c.min..=c.max).contains(&1),
                "one fresh token must allow X=1"
            );
            return 1;
        }
        SelectFirstDecisionMaker.decide_number(g, c)
    }

    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if c.requirements.len() == 1 {
            let r = &c.requirements[0];
            if let Some(id) = self.target {
                assert!(r.legal_targets.contains(&Target::Object(id)));
                return vec![Target::Object(id)];
            }
            if r.min_targets == 0 {
                return vec![];
            }
            if r.legal_targets.contains(&Target::Player(B)) {
                return vec![Target::Player(B)];
            }
        }
        SelectFirstDecisionMaker.decide_targets(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v = c
            .candidates
            .iter()
            .filter(|a| a.legal)
            .map(|a| a.id)
            .collect::<Vec<_>>();
        self.seen.push((c.player, v.clone()));
        v.sort_by_key(|x| {
            self.preferred
                .iter()
                .position(|i| i == x)
                .unwrap_or(usize::MAX)
        });
        v.truncate(if self.yes {
            c.max.unwrap_or(v.len())
        } else if c.min == 0 && self.preferred.len() == 1 && v.first() == self.preferred.first() {
            c.max.unwrap_or(1).min(1)
        } else {
            c.min
        });
        v
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description == "Confirm payment")
        {
            return vec![o.index];
        }
        SelectFirstDecisionMaker.decide_options(g, c)
    }
}
fn cast(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
fn perform(g: &mut GameState, a: LegalAction, optional: bool) -> Pay {
    perform_aimed(g, a, optional, None)
}
fn perform_aimed(
    g: &mut GameState,
    a: LegalAction,
    optional: bool,
    target: Option<ObjectId>,
) -> Pay {
    prepare(g, a, optional, target, vec![])
}
fn prepare(
    g: &mut GameState,
    a: LegalAction,
    optional: bool,
    target: Option<ObjectId>,
    preferred: Vec<ObjectId>,
) -> Pay {
    let mut dm = Pay {
        target,
        preferred,
        ..Default::default()
    };
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();

    let mut progress = respond(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        &mut dm,
    )
    .unwrap();
    for _ in 0..32 {
        if state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
            && state.pending_mana_ability.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("announcement stalled")
        };
        assert_eq!(ctx.player(), A);
        assert_ne!(g.turn.priority_player, Some(B));
        progress = if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            let costs = if optional { vec![(0, 1)] } else { vec![] };
            respond(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::OptionalCosts(costs),
                &mut dm,
            )
        } else if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            respond(g, &mut q, &mut state, &PriorityResponse::XValue(1), &mut dm)
        } else {
            answer(g, &mut q, &mut state, &ctx, &mut dm)
        }
        .unwrap();
    }
    assert!(
        state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
            && state.pending_mana_ability.is_none()
    );
    if !q.entries.is_empty() {
        ironsmith::game_loop::put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
    }
    dm
}
fn shared(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
use ironsmith::{
    AbilityKind,
    CardType::{Artifact, Creature, Enchantment, Instant, Land, Sorcery},
    CounterType::PlusOnePlusOne as PLUS,
    decision::SelectFirstDecisionMaker as First,
};
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn actions(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    abilities(g, x)
        .into_iter()
        .filter(|a| matches!(a, LegalAction::ActivateAbility { .. }))
        .collect()
}
fn act(g: &mut GameState, x: ObjectId) {
    let a = activate(g, x);
    perform(g, a, false);
}
fn simple(t: CardType, sub: Vec<Subtype>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Fixture")
        .card_types(vec![t])
        .subtypes(sub)
        .build()
}
fn live(g: &mut GameState, c: &Case) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn extra(g: &mut GameState, t: CardType) -> ObjectId {
    g.create_object_from_definition(&simple(t, vec![]), A, Zone::Battlefield)
}
fn witness(g: &mut GameState, name: &str, route: &str) -> ObjectId {
    g.create_object_from_definition(&shared(name, route), A, Zone::Battlefield)
}
fn at(g: &GameState, x: ObjectId, index: usize) -> Option<LegalAction> {
    let i = g
        .current_abilities(x)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| matches!(a.kind, AbilityKind::Activated(_)).then_some(i))
        .nth(index)
        .unwrap();
    actions(g, x)
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{ability_index,..} if *ability_index==i))
}
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L};

use ironsmith::StaticAbility;
fn aimed(g: &mut GameState, x: ObjectId, y: ObjectId) {
    let a = activate(g, x);
    perform_aimed(g, a, false, Some(y));
}
fn gone(g: &mut GameState, y: ObjectId) {
    g.move_object_by_effect(y, X).unwrap();
}
fn put(g: &mut GameState, z: Zone) -> ObjectId {
    g.create_object_from_definition(&body(vec![]), A, z)
}
fn probe(types: Vec<CardType>, sub: Vec<Subtype>, pips: Vec<ManaSymbol>) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Cost probe")
        .subtypes(sub)
        .mana_cost(ManaCost::from_symbols(pips));
    if types.contains(&Creature) {
        b = b.power_toughness(PowerToughness::fixed(2, 2));
    }
    if types.contains(&Instant) || types.contains(&Sorcery) {
        b = b.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    b.card_types(types).build()
}
use ManaSymbol::{Black, Generic, White};
use ironsmith::{ChooseSpec, Effect};
fn object(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn pay(g: &mut GameState, x: ObjectId, costs: Vec<ObjectId>, target: Option<ObjectId>) {
    let a = activate(g, x);
    prepare(g, a, false, target, costs);
}
fn choose(g: &mut GameState, x: ObjectId, i: usize) {
    let a = at(g, x, i).unwrap();
    perform(g, a, false);
}
fn take(g: &mut GameState, dm: &mut Pay) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn yes() -> Pay {
    Pay {
        yes: true,
        ..Default::default()
    }
}
fn stage(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
    ironsmith::game_loop::put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn etb(g: &mut GameState, c: &Case) -> ObjectId {
    let x = object(g, &c.def, Zone::Stack);
    let k = g.object(x).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(x, A));
    resolve(g);
    stage(g);
    g.find_object_by_stable_id(k).unwrap()
}
fn left_battlefield(g: &GameState, id: ObjectId) -> bool {
    !g.battlefield.contains(&id)
}
fn additional(c: &Case) {
    let mut g = game();
    let x = object(&mut g, &c.def, if c.id == 54266 { G } else { H });
    let mut target = None;
    let price = match c.id {
        2170 => "CCUU",
        7124 => "CCCB",
        13329 => "UB",
        27657 | 68332 => "R",
        43588 | 43589 => "CBB",
        58758 => "CR",
        69201 => "CCB",
        69538 => "CR",
        54266 => "CCWB",
        _ => "CCR",
    };
    fund(&mut g, price);
    if c.id == 13329 {
        let y = put(&mut g, F);
        let a = cast(&g, x).unwrap();
        perform(&mut g, a, false);
        assert!(g.battlefield.contains(&y));
        resolve(&mut g);
        assert_eq!(g.battlefield.len(), 2);
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert_eq!(g.battlefield.len(), 1);
        assert!(g.battlefield.contains(&y));
        return;
    }
    if matches!(c.id, 23679 | 54266) {
        target = Some(g.create_object_from_definition(&body(vec![]), B, F));
    }
    if c.id == 54266 {
        assert!(cast(&g, x).is_none());
    }
    let mut recovery = None;
    let y = match c.id {
        27657 => object(&mut g, &body(vec![Subtype::Goblin]), F),
        2170 | 58758 => extra(&mut g, Artifact),
        23679 => object(
            &mut g,
            &probe(vec![Creature, Enchantment], vec![], vec![Generic(1)]),
            F,
        ),
        43588 | 43589 => {
            for _ in 0..6 {
                put(&mut g, L);
            }
            object(&mut g, &probe(vec![Artifact], vec![], vec![Generic(3)]), F)
        }
        69538 | 69539 => {
            let price = if c.id == 69538 {
                witness(&mut g, "Ruby Medallion", "ruby-medallion")
            } else {
                extra(&mut g, Artifact)
            };
            assert!(cast(&g, x).is_none());
            let y = object(&mut g, &simple(Artifact, vec![]), G);
            target = Some(y);
            recovery = Some(g.object(y).unwrap().stable_id);
            price
        }
        _ => put(&mut g, F),
    };
    let k = g.object(y).unwrap().stable_id;
    if c.id == 69201 {
        for _ in 0..4 {
            g.create_object_from_definition(&body(vec![]), B, H);
        }
    }
    let a = cast(&g, x).expect("payable additional cost");
    perform_aimed(&mut g, a, false, target);
    assert!(left_battlefield(&g, y));
    assert_eq!(
        g.players[0].graveyard.len(),
        1 + usize::from(recovery.is_some())
    );
    if let Some(id) = recovery {
        assert_eq!(
            g.stack[0].targets,
            [Target::Object(g.find_object_by_stable_id(id).unwrap())]
        );
    }
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.players[0].mana_pool.total(), 0);
    if c.id == 43588 {
        let orig = g.stack[0].object_id;
        let t = g.new_object_id();
        g.push_to_stack(StackEntry::ability(
            t,
            A,
            vec![Effect::copy_spell_n(ChooseSpec::SpecificObject(orig), 1)],
        ));
        resolve(&mut g);
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g);
        assert_eq!(g.players[0].hand.len(), 3);
    }
    take(&mut g, &mut yes());
    match c.id {
        2170 => assert_eq!(g.players[0].graveyard.len(), 2),
        7124 => assert!(
            g.battlefield
                .contains(&g.find_object_by_stable_id(k).unwrap())
        ),
        23679 => assert_eq!(g.damage_on(target.unwrap()), 5),
        27657 | 58758 => assert_eq!(g.players[1].life, 15),
        36300 | 68332 => assert_eq!(g.players[1].life, 17),
        43588 | 43589 => assert_eq!(g.players[0].hand.len(), if c.id == 43588 { 6 } else { 3 }),
        54266 => assert_eq!(g.exile.len(), 2),
        69201 => assert_eq!(g.players[1].hand.len(), 1),
        69538 | 69539 => assert!(
            g.battlefield
                .contains(&g.find_object_by_stable_id(recovery.unwrap()).unwrap())
        ),
        _ => unreachable!(),
    }
}
fn discard(c: &Case) {
    let mut g = game();
    let x = live(&mut g, c);
    match c.id {
        4225 => {
            for _ in 0..3 {
                put(&mut g, L);
            }
            act(&mut g, x);
            assert_eq!(g.players[0].hand.len(), 1);
            let card = g.players[0].hand[0];
            gone(&mut g, card);
            resolve(&mut g);
            assert!(g.players[0].hand.is_empty());
            assert_eq!(g.players[0].graveyard.len(), 3);
        }
        9410 => {
            for _ in 0..3 {
                put(&mut g, H);
            }
            for p in [A, B] {
                g.turn.active_player = p;
                g.turn.phase = Phase::FirstMain;
                g.turn.priority_player = Some(A);
                fund(&mut g, "CC");
                act(&mut g, x);
                resolve(&mut g);
                assert!(actions(&g, x).is_empty());
                g.next_turn();
            }
            assert_eq!(g.battlefield.len(), 3);
        }
        28633 | 28635 => {
            let n = if c.id == 28633 { 2 } else { 5 };
            for _ in 0..n {
                put(&mut g, L);
            }
            creature(&mut g, "Sacrifice", n, 3);
            act(&mut g, x);
            assert!(g.players[0].hand.is_empty());
            let mut dm = Pay::default();
            take(&mut g, &mut dm);
            assert_eq!(g.players[0].hand.len(), (n - 3).max(0) as usize);
            assert!(g.players[0].library.is_empty());
            if n == 5 {
                assert!(dm.seen.iter().any(|(_, v)| v.len() == 5));
            }
        }
        36620 => {
            put(&mut g, H);
            act(&mut g, x);
            assert!(g.stack[0].targets.is_empty());
            assert!(g.players[0].hand.is_empty());
            resolve(&mut g);
            assert!(g.is_tapped(x));
        }
        41701 => {
            fund(&mut g, "CCR");
            assert!(actions(&g, x).is_empty());
            put(&mut g, H);
            put(&mut g, L);
            put(&mut g, L);
            act(&mut g, x);
            assert!(g.players[0].hand.is_empty());
            resolve(&mut g);
            let face = c.faces.last().unwrap();
            let spell = object(&mut g, face, Zone::Stack);
            g.push_to_stack(StackEntry::new(spell, A));
            let held = g.players[0].hand[0];
            let late = put(&mut g, H);
            let mut dm = yes();
            dm.preferred = vec![late];
            take(&mut g, &mut dm);
            assert!(g.players[0].hand.contains(&held));
            assert!(!g.players[0].hand.contains(&late));
            assert_eq!(g.players[0].hand.len(), 2);
        }
        46222 => {
            let z = creature(&mut g, "Target", 4, 4);
            extra(&mut g, Land);
            put(&mut g, H);
            fund(&mut g, "CC");
            aimed(&mut g, x, z);
            assert_eq!(g.players[0].hand.len(), 2);
            resolve(&mut g);
            assert_eq!(g.current_power(z), Some(2));
        }
        54846 => {
            fund(&mut g, "CC");
            assert!(actions(&g, x).is_empty());
            let t = object(
                &mut g,
                &probe(vec![Instant], vec![], vec![Generic(1)]),
                Zone::Stack,
            );
            g.push_to_stack(StackEntry::new(t, A));
            aimed(&mut g, x, t);
            assert_eq!(g.players[0].hand.len(), 1);
            resolve(&mut g);
            assert_eq!(g.stack.len(), 2);
        }
        59936 => {
            for _ in 0..3 {
                put(&mut g, H);
            }
            for _ in 0..3 {
                act(&mut g, x);
            }
            assert_eq!(g.stack.len(), 3);
            assert_eq!(g.players[0].graveyard.len(), 3);
            for _ in 0..3 {
                resolve(&mut g);
            }
            assert_eq!(g.players[0].hand.len(), 1);
        }
        63550 => {
            fund(&mut g, "CR");
            choose(&mut g, x, 1);
            assert!(g.is_tapped(x));
            resolve(&mut g);
            assert!(g.players[0].graveyard.is_empty());
        }
        _ => unreachable!(),
    }
}
fn settle(g: &mut GameState) {
    stage(g);
    for _ in 0..g.stack.len() {
        resolve(g);
    }
}
fn sacrifice(c: &Case) {
    let mut g = game();
    let x = if c.id == 44767 {
        object(&mut g, &c.def, G)
    } else {
        live(&mut g, c)
    };
    match c.id {
        16616 => {
            fund(&mut g, "CG");
            let y = put(&mut g, F);
            aimed(&mut g, x, y);
            assert!(left_battlefield(&g, x));
            resolve(&mut g);
            assert_eq!(g.counter_count(y, PLUS), 2);
        }
        20591 => {
            act(&mut g, x);
            assert!(g.battlefield.is_empty());
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.current_power(g.battlefield[0]), Some(3));
        }
        21158 => {
            let y = put(&mut g, F);
            fund(&mut g, "CB");
            aimed(&mut g, x, y);
            stage(&mut g);
            assert!(left_battlefield(&g, y));
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[0].targets, vec![Target::Object(y)]);
            resolve(&mut g);
            resolve(&mut g);
            assert!(g.stack.is_empty());
        }
        22550 | 59226 => {
            for n in 1..=if c.id == 59226 { 2 } else { 1 } {
                let y = object(&mut g, &body(vec![Subtype::Human]), F);
                pay(&mut g, x, vec![y], None);
                resolve(&mut g);
                assert_eq!(g.counter_count(x, PLUS), n);
                assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
            }
        }
        40398 => {
            fund(&mut g, "G");
            for _ in 0..2 {
                witness(&mut g, "Grizzly Bears", "grizzly-bears");
                object(&mut g, &shared("Grizzly Bears", "grizzly-bears"), L);
            }
            act(&mut g, x);
            assert_eq!(g.players[0].graveyard.len(), 2);
            take(&mut g, &mut yes());
            assert_eq!(g.players[0].library.len(), 1);
        }
        44767 => {
            put(&mut g, F);
            fund(&mut g, "CCCBB");
            assert!(actions(&g, x).is_empty());
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            act(&mut g, x);
            assert!(g.battlefield.is_empty());
            resolve(&mut g);
            assert_eq!(g.current_name(g.battlefield[0]).unwrap(), c.name);
        }
        48401 | 48402 => {
            fund(&mut g, "C");
            // Keep this 0/0 alive through priority, even after paying the cost.
            g.add_counters(x, PLUS, 1).unwrap();
            if c.id == 48401 {
                g.add_counters(x, PLUS, 1).unwrap();
                choose(&mut g, x, 0);
                assert_eq!(g.counter_count(x, PLUS), 1);
                resolve(&mut g);
                assert!(g.battlefield.contains(&x));
                assert_eq!(g.battlefield.len(), 2);
                assert!(
                    g.battlefield
                        .iter()
                        .any(|&id| id != x && g.current_has_subtype(id, Subtype::Pentavite))
                );
            } else {
                let y = object(&mut g, &body(vec![Subtype::Pentavite]), F);
                choose(&mut g, x, 1);
                assert!(left_battlefield(&g, y));
                resolve(&mut g);
                assert_eq!(g.counter_count(x, PLUS), 2);
            }
        }
        58022 => {
            fund(&mut g, "B");
            let others = (0..6).map(|_| live(&mut g, c)).collect();
            pay(&mut g, x, others, None);
            assert!(g.battlefield.contains(&x));
            assert_eq!(g.players[0].graveyard.len(), 6);
        }
        66298 => {
            for _ in 0..2 {
                object(
                    &mut g,
                    &probe(vec![Creature], vec![], vec![White, Black]),
                    F,
                );
            }
            let y = g.create_object_from_definition(&body(vec![]), B, F);
            aimed(&mut g, x, y);
            stage(&mut g);
            assert_eq!(g.players[0].graveyard.len(), 3);
            assert_eq!(g.stack.len(), 3);
            for _ in 0..3 {
                resolve(&mut g);
            }
            assert_eq!(g.battlefield.len(), 2);
            assert_eq!(g.exile.len(), 1);
        }
        67856 | 68277 | 68634 | 74063 => {
            match c.id {
                67856 => fund(&mut g, "C"),
                74063 => {
                    fund(&mut g, "G");
                    put(&mut g, L);
                }
                68634 => {
                    for _ in 0..4 {
                        extra(&mut g, Artifact);
                    }
                }
                _ => {}
            }
            act(&mut g, x);
            assert!(left_battlefield(&g, x));
            assert_eq!(
                g.players[0].graveyard.len(),
                if c.id == 68634 { 5 } else { 1 }
            );
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
            match c.id {
                67856 => {
                    assert_eq!(g.players[0].life, 21);
                    assert_eq!(g.battlefield.len(), 1);
                }
                74063 => assert_eq!(g.players[0].hand.len(), 1),
                68634 => assert_eq!(g.turn_store.extra_turns.len(), 1),
                _ => assert!(g.stack.is_empty()),
            }
        }
        74983 | 74984 => {
            put(&mut g, F);
            assert!(actions(&g, x).is_empty());
            let y = put(&mut g, G);
            aimed(&mut g, x, y);
            assert_eq!(g.players[0].graveyard.len(), 3);
            assert!(g.battlefield.is_empty());
            assert_eq!(g.stack[0].targets, vec![Target::Object(y)]);
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.current_name(g.battlefield[0]).unwrap(), "Subject");
        }
        75638 => {
            let y = creature(&mut g, "Baker", 1, 4);
            act(&mut g, x);
            assert!(left_battlefield(&g, y));
            assert_eq!(g.battlefield.len(), 1);
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), 3);
        }
        _ => unreachable!(),
    }
}
fn payments(c: &Case) {
    let mut g = game();
    let x = if c.id == 27452 {
        etb(&mut g, c)
    } else {
        live(&mut g, c)
    };
    match c.id {
        8485 => {
            let y = extra(&mut g, Artifact);
            put(&mut g, L);
            pay(&mut g, x, vec![y], None);
            assert!(left_battlefield(&g, y));
            assert!(g.is_tapped(x));
        }
        14203 => {
            let y = put(&mut g, F);
            fund(&mut g, "CCB");
            g.add_counters(x, PLUS, 1).unwrap();
            let a = at(&g, x, 1).unwrap();
            perform_aimed(&mut g, a, false, Some(y));
            assert_eq!(g.counter_count(x, PLUS), 0);
            resolve(&mut g);
            assert_eq!(g.damage_on(y), 1);
        }
        16229 => {
            let y = object(
                &mut g,
                &probe(vec![Artifact, Creature], vec![], vec![Generic(1)]),
                F,
            );
            pay(&mut g, x, vec![y], None);
            resolve(&mut g);
            assert!(left_battlefield(&g, y));
            assert_eq!(g.counter_count(x, PLUS), 1);
        }
        23884 => {
            let y = put(&mut g, F);
            let z = live(&mut g, c);
            g.remove_summoning_sickness(y);
            for a in [x, z] {
                assert!(
                    g.attach_object_to_target(a, ironsmith::object::AttachmentTarget::Object(y))
                );
            }
            assert!(!actions(&g, y).is_empty());
            act(&mut g, y);
            assert!(g.is_tapped(y));
            assert!(actions(&g, y).is_empty());
            resolve(&mut g);
            assert_eq!(g.players[1].life, 19);
        }
        27452 => {
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), 2);
            fund(&mut g, "CG");
            let p = g.current_power(x).unwrap();
            act(&mut g, x);
            assert_eq!(g.battlefield.len(), 1);
            resolve(&mut g);
            assert_eq!(g.current_power(x), Some(p + 2));
        }
        27758 => {
            for _ in 0..2 {
                object(&mut g, &body(vec![Subtype::Goblin]), F);
            }
            for n in 1..=2 {
                fund(&mut g, "CCR");
                act(&mut g, x);
                resolve(&mut g);
                assert_eq!(g.battlefield.len(), 3 + n);
            }
        }
        29010 => {
            put(&mut g, F);
            put(&mut g, F);
            fund(&mut g, "CCGW");
            assert!(actions(&g, x).is_empty());
            let mana = abilities(&g, x)
                .into_iter()
                .find(|a| matches!(a, LegalAction::ActivateManaAbility { .. }))
                .unwrap();
            perform(&mut g, mana, false);
            assert!(g.is_tapped(x));
            assert!(actions(&g, x).is_empty());
            g.untap(x);
            assert!(!actions(&g, x).is_empty());
        }
        30131 => {
            let y = g.create_token_object_from_definition(&body(vec![]), A, F);
            let a = abilities(&g, x)
                .into_iter()
                .find(|a| matches!(a, LegalAction::ActivateManaAbility { .. }))
                .unwrap();
            prepare(&mut g, a, false, None, vec![y]);
            assert!(g.is_tapped(y));
            assert_eq!(g.players[0].life, 18);
            assert_eq!(g.players[0].mana_pool.total(), 1);
        }
        36513 => {
            for _ in 0..2 {
                fund(&mut g, "C");
                let y = put(&mut g, F);
                pay(&mut g, x, vec![y], None);
                settle(&mut g);
                assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
            }
        }
        39958 => {
            let y = put(&mut g, F);
            assert!(g.attach_object_to_target(x, ironsmith::object::AttachmentTarget::Object(y)));
            for z in [x, y] {
                let mut h = g.clone();
                fund(&mut h, "C");
                pay(&mut h, y, vec![z], None);
                assert!(left_battlefield(&h, z));
                resolve(&mut h);
                if z == x {
                    assert!(h.object_has_ability(y, &StaticAbility::flying()));
                }
            }
        }
        40087 | 40088 => {
            let y = if c.id == 40087 {
                put(&mut g, F)
            } else {
                object(&mut g, &probe(vec![Creature], vec![], vec![Black]), F)
            };
            let z = put(&mut g, F);
            put(&mut g, L);
            fund(&mut g, "CC");
            pay(&mut g, x, vec![y], Some(z));
            assert_eq!(g.stack[0].targets, vec![Target::Object(z)]);
            if c.id == 40088 {
                gone(&mut g, z);
            }
            resolve(&mut g);
            assert!(g.players[0].hand.is_empty());
            if c.id == 40087 {
                assert_eq!(g.damage_on(z), 0);
            }
        }
        40471 => {
            let pet = witness(&mut g, "Blood Pet", "blood-pet");
            let mut h = g.clone();
            let a = abilities(&h, pet)
                .into_iter()
                .find(|a| matches!(a, LegalAction::ActivateManaAbility { .. }))
                .unwrap();
            perform(&mut h, a, false);
            assert!(left_battlefield(&h, pet));
            assert_eq!(h.players[0].mana_pool.total(), 1);
            assert!(
                actions(&h, x).is_empty(),
                "no victim remains after generating mana"
            );
            fund(&mut g, "C");
            act(&mut g, x);
            assert_eq!(g.players[0].mana_pool.total(), 0);
            resolve(&mut g);
            assert_eq!(g.players[1].life, 19);
        }
        55367 => {
            put(&mut g, L);
            let d = ironsmith::cards::tokens::treasure_token_definition();
            for _ in 0..3 {
                g.create_token_object_from_definition(&d, A, F);
            }
            choose(&mut g, x, 1);
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.players[0].mana_pool.total(), 0);
            resolve(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
        }
        67961 => {
            assert!(actions(&g, x).is_empty());
            put(&mut g, L);
            act(&mut g, x);
            assert_eq!(g.exile.len(), 1);
            assert!(actions(&g, x).is_empty());
        }
        69745 => {
            g.tap(x);
            put(&mut g, H);
            g.add_counters(x, CounterType::Hatchling, 2).unwrap();
            act(&mut g, x);
            assert!(left_battlefield(&g, x));
            assert_eq!(g.stack.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn exile(c: &Case) {
    let mut g = game();
    let x = live(&mut g, c);
    match c.id {
        13370 => {
            for n in 1..=2 {
                fund(&mut g, "CB");
                put(&mut g, G);
                act(&mut g, x);
                assert_eq!(g.exile.len(), n);
                resolve(&mut g);
                assert_eq!(g.battlefield.len(), n + 1);
                for &id in &g.battlefield {
                    if id != x {
                        assert_eq!(g.current_power(id), Some(2));
                    }
                }
            }
        }
        18729 | 45212 => {
            fund(&mut g, if c.id == 45212 { "C" } else { "B" });
            put(&mut g, G);
            g.create_object_from_definition(&body(vec![]), B, G);
            assert!(actions(&g, x).is_empty());
            put(&mut g, G);
            act(&mut g, x);
            assert_eq!(g.exile.len(), 2);
            assert_eq!(g.players[1].graveyard.len(), 1);
            assert_eq!(g.battlefield.len(), 1);
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), 2);
        }
        45338 => {
            act(&mut g, x);
            assert_eq!(g.stack[0].targets, vec![Target::Player(B)]);
            assert!(g.players[1].graveyard.is_empty());
            settle(&mut g);
            assert!(g.exile.is_empty());
        }
        53022 => {
            let a = g.create_object_from_definition(&body(vec![]), B, G);
            act(&mut g, x);
            assert_eq!(g.stack[0].targets, vec![Target::Player(B)]);
            let b = g.create_object_from_definition(&body(vec![]), B, G);
            let mut dm = yes();
            dm.preferred.push(b);
            take(&mut g, &mut dm);
            assert!(dm.seen.iter().any(|(p, v)| *p == B && v.contains(&b)));
            assert_eq!(g.players[1].graveyard.len(), 1);
            assert!(g.players[1].graveyard.contains(&a));
        }
        53023 | 62932 => {
            fund(&mut g, "CC");
            put(&mut g, L);
            if c.id == 62932 {
                put(&mut g, G);
                g.create_object_from_definition(&body(vec![]), B, G);
                act(&mut g, x);
            } else {
                choose(&mut g, x, 1);
            }
            assert!(g.stack[0].targets.is_empty());
            resolve(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
            if c.id == 62932 {
                assert_eq!(g.players[1].graveyard.len(), 1);
                assert!(g.exile.is_empty());
            }
        }
        56552 => {
            let k = g.object(x).unwrap().stable_id;
            fund(&mut g, "CC");
            act(&mut g, x);
            assert_eq!(g.players[0].graveyard.len(), 1);
            resolve(&mut g);
            assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
        }
        64894 | 64895 => {
            fund(&mut g, "CU");
            let d = probe(vec![Instant], vec![], vec![Generic(1)]);
            object(&mut g, &d, H);
            assert!(actions(&g, x).is_empty());
            let y = object(&mut g, &d, Zone::Stack);
            let k = g.object(y).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(y, A));
            g.create_object_from_definition(&probe(vec![Creature], vec![], vec![Generic(2)]), B, L);
            act(&mut g, x);
            assert_eq!(g.stack.len(), 1);
            assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
            take(&mut g, &mut Pay::default());
            assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
        }
        _ => unreachable!(),
    }
}
fn trigger(c: &Case) {
    let mut g = game();
    let x = if c.id == 34680 {
        etb(&mut g, c)
    } else {
        live(&mut g, c)
    };
    match c.id {
        4869 | 4870 => {
            let y = put(&mut g, F);
            assert!(actions(&g, x).is_empty());
            fund(&mut g, "CC");
            put(&mut g, L);
            act(&mut g, x);
            stage(&mut g);
            assert!(left_battlefield(&g, y));
            assert_eq!(g.stack.len(), 2);
            if c.id == 4870 {
                let id = g.players[0].graveyard[0];
                g.move_object_by_effect(id, H).unwrap();
            }
            resolve(&mut g);
            assert_eq!(g.exile.len(), usize::from(c.id == 4869));
            assert_eq!(g.players[0].library.len(), 1);
            resolve(&mut g);
            assert!(g.players[0].library.is_empty());
        }
        7036 => {
            let y = put(&mut g, F);
            assert!(actions(&g, x).is_empty());
            fund(&mut g, "CR");
            pay(&mut g, x, vec![y], Some(x));
            stage(&mut g);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.counter_count(x, PLUS), 0);
            resolve(&mut g);
            assert_eq!(g.counter_count(x, PLUS), 1);
            assert_eq!(g.damage_on(x), 0);
        }
        9911 | 30193 => {
            for own in [false, true] {
                let mut h = g.clone();
                object(&mut h, &shared("Forest", "forest"), L);
                if own {
                    fund(&mut h, "CC");
                    act(&mut h, x);
                } else {
                    let z = witness(&mut h, "Makeshift Munitions", "makeshift-munitions");
                    fund(&mut h, "C");
                    pay(&mut h, z, vec![x], None);
                }
                stage(&mut h);
                assert_eq!(h.stack.len(), 2);
                take(&mut h, &mut yes());
                let sub = if c.id == 9911 {
                    Subtype::Rabbit
                } else {
                    Subtype::Forest
                };
                assert!(h.battlefield.iter().any(|&i| h.current_has_subtype(i, sub)));
            }
        }
        31475 | 76349 => {
            let harvest = c.id == 76349;
            let n = if harvest { 2 } else { 1 };
            for _ in 0..n {
                object(&mut g, &shared("Forest", "forest"), L);
            }
            let y = put(&mut g, L);
            let k = g.object(y).unwrap().stable_id;
            fund(&mut g, if harvest { "CC" } else { "CCG" });
            act(&mut g, x);
            stage(&mut g);
            assert_eq!(g.stack.len(), 2);
            take(&mut g, &mut yes());
            assert_eq!(g.players[0].hand.len(), if harvest { 2 } else { 1 });
            assert_eq!(
                g.players[0]
                    .hand
                    .contains(&g.find_object_by_stable_id(k).unwrap()),
                !harvest
            );
            take(&mut g, &mut yes());
            assert_eq!(g.players[0].hand.len(), n + 1);
        }
        34680 => {
            assert_eq!(g.stack.len(), 1);
            put(&mut g, L);
            put(&mut g, F);
            fund(&mut g, "BG");
            act(&mut g, x);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g);
            assert_eq!(g.players[0].life, 21);
            resolve(&mut g);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&id| g.current_has_subtype(id, Subtype::Insect))
                    .count(),
                1
            );
        }
        36509 | 36511 | 36512 => {
            let y = if c.id == 36509 { x } else { put(&mut g, F) };
            assert!(actions(&g, x).is_empty());
            put(&mut g, L);
            put(&mut g, L);
            fund(&mut g, "C");
            pay(&mut g, x, vec![y], None);
            stage(&mut g);
            assert!(left_battlefield(&g, y));
            assert_eq!(g.stack.len(), 2);
            fund(&mut g, "UU");
            take(&mut g, &mut yes());
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(g.players[0].mana_pool.total(), 1);
        }
        53016 => {
            object(&mut g, &body(vec![Subtype::Cleric]), F);
            put(&mut g, L);
            fund(&mut g, "CC");
            act(&mut g, x);
            stage(&mut g);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g);
            assert_eq!((g.players[0].life, g.players[1].life), (21, 19));
            assert!(g.players[0].hand.is_empty());
            resolve(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "additional" => additional(c),
        "discard" => discard(c),
        "self" => sacrifice(c),
        "payments" => payments(c),
        "exile" => exile(c),
        "trigger" => trigger(c),
        _ => unreachable!(),
    }
}
