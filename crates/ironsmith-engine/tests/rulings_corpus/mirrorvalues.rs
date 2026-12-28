//! Copyable values are checked against the donor as printed and after
//! transient changes. Cast-sensitive triggers use the ordinary priority loop.
use super::*;
use ironsmith::{
    AbilityKind, ChooseSpec, ColorSet, DecisionMaker, Effect, EffectContext, LegalAction,
    ManaSymbol, ObjectKind, PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry,
    StaticAbility, Subtype, Supertype, Target, TriggerQueue, Until, compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, DecisionContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        CastStage, apply_decision_context_with_dm as answer,
        apply_priority_response_with_dm as respond, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    triggers::Trigger,
};
const BF: Zone = Zone::Battlefield;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Pick(ObjectId, bool);
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if c.requirements.len() == 1
            && c.requirements[0]
                .legal_targets
                .contains(&Target::Object(self.0))
        {
            return vec![Target::Object(self.0)];
        }
        First.decide_targets(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.1
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.1 {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == "Don't copy")
            {
                return vec![o.index];
            }
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id == Some(self.0))
        {
            return vec![o.index];
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min)
            .map(|o| o.index)
            .collect()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if !self.1 && c.min == 0 {
            return vec![];
        }
        if c.min <= 1 && c.candidates.iter().any(|o| o.legal && o.id == self.0) {
            return vec![self.0];
        }
        First.decide_objects(g, c)
    }
}
fn card(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn enter(g: &mut GameState, d: &CardDefinition, pick: ObjectId, yes: bool) -> ObjectId {
    let hand = g.create_object_from_definition(d, A, Zone::Hand);
    let s = g.object(hand).unwrap().stable_id;
    let step = g
        .move_object_with_etb_processing_with_dm(hand, Zone::Battlefield, &mut Pick(pick, yes))
        .unwrap();
    assert!(!step.pending && step.programs.is_empty());
    let x = g.find_object_by_stable_id(s).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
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
fn cast(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn perform(g: &mut GameState, a: LegalAction, optional: u32, mut dm: Pick) -> TriggerQueue {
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
            if optional==2{
                let result=respond(g,&mut q,&mut state,&PriorityResponse::OptionalCosts(vec![(0,2)]),&mut dm);
                assert!(matches!(result,Err(ironsmith::game_loop::GameLoopError::ActionCancelled(ref s))if s.contains("nonrepeatable optional cost")),"{result:?}");
                return q;
            }
            let costs = if optional>0 { vec![(0,optional)] } else { vec![] };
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
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn counter(g: &mut GameState, victim: ObjectId) {
    let source = g.new_object_id();
    let mut ctx = EffectContext::new_default(source, B);
    ironsmith::effects::execute_effect(
        g,
        &Effect::counter(ChooseSpec::SpecificObject(victim)),
        &mut ctx,
    )
    .unwrap();
    assert!(!g.stack.iter().any(|e| e.target_id() == victim));
}

fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}

fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
        .collect()
}

fn resolve(g: &mut GameState, x: ObjectId) {
    resolve_stack_entry_with(g, &mut Pick(x, true))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pt(g: &GameState, x: ObjectId) -> (i32, i32) {
    (
        g.calculated_power(x).unwrap(),
        g.calculated_toughness(x).unwrap(),
    )
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn ability(g: &GameState, x: ObjectId, trigger: bool, n: usize) -> StackEntry {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects)),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let obj = g.object(x).unwrap();
    StackEntry::ability(x, A, p)
        .with_ability_index(i)
        .with_source_info(obj.stable_id, obj.name.to_string())
}
fn volrath(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def, BF);
    assert_eq!(pt(&g, x), (0, 1));
    let land = put(&mut g, &card("Mountain"), Zone::Graveyard);
    g.refresh_continuous_state().unwrap();
    assert_eq!(pt(&g, x), (0, 1));
    assert_eq!(g.current_colors(x), Some(ColorSet::BLUE));
    if c.id == 73797 {
        let v = put(&mut g, &card("Serra Angel"), Zone::Graveyard);
        g.refresh_continuous_state().unwrap();
        assert_eq!(pt(&g, x), (4, 4));
        g.move_object_by_effect(v, Zone::Hand).unwrap();
        g.refresh_continuous_state().unwrap();
        assert_eq!(pt(&g, x), (0, 1));
        return;
    }
    let donor = put(&mut g, &card("Solemn Simulacrum"), Zone::Graveyard);
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.current_name(x).as_deref(), Some("Solemn Simulacrum"));
    assert_eq!(pt(&g, x), (2, 2));
    assert_eq!(g.current_colors(x), Some(ColorSet::COLORLESS));
    assert!(g.current_has_card_type(x, CardType::Artifact));
    assert!(
        g.current_abilities(x)
            .unwrap()
            .iter()
            .any(|a| matches!(a.kind, AbilityKind::Activated(_)))
    );
    assert!(pending(&mut g).entries.iter().all(|e| e.source != x));
    if matches!(c.id, 73794 | 73799) {
        assert_eq!(g.calculated_copiable_values(x).unwrap().name, c.name);
        let y = enter(&mut g, &card("Clone"), x, true);
        g.move_object_by_effect(donor, Zone::Exile).unwrap();
        g.refresh_continuous_state().unwrap();
        assert_eq!(pt(&g, y), (0, 1));
        assert_eq!(g.current_name(y).as_deref(), Some(c.name.as_str()));
    }
    assert!(g.object(land).is_some());
}
fn clones(c: &Case) {
    for paid in [true, false] {
        let mut g = game();
        if c.id == 15915 {
            for _ in 0..4 {
                creature(&mut g, "Witness", 2, 3);
            }
        }
        let x = put(&mut g, &c.def, BF);
        g.add_counters(x, PLUS, 7).unwrap();
        let d = card("Clone");
        let y = if paid {
            let h = put(&mut g, &d, Zone::Hand);
            let key = g.object(h).unwrap().stable_id;
            fund(&mut g, "CCCU");
            let a = cast(&g, h).unwrap();
            perform(&mut g, a, 0, Pick(x, true));
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, x);
            g.find_object_by_stable_id(key).unwrap()
        } else {
            enter(&mut g, &d, x, true)
        };
        assert_eq!(g.current_name(y).as_deref(), Some(c.name.as_str()));
        match c.id {
            10659 | 29495 | 34853 | 37737 | 37741 | 62074 | 72677 => {
                let n = if !paid || c.id == 34853 {
                    0
                } else if matches!(c.id, 10659 | 62074) {
                    1
                } else {
                    4
                };
                assert_eq!(g.counter_count(y, PLUS), n, "paid={paid}");
            }
            _ => {
                let q = pending(&mut g);
                assert_eq!(
                    q.entries.iter().filter(|a| a.source == y).count(),
                    usize::from(paid),
                    "paid={paid}"
                );
            }
        }
    }
}
fn nested(c: &Case) {
    let mut g = game();
    let donor = CardDefinitionBuilder::new(CardId::new(), "Ancestral donor")
        .card_types(vec![CardType::Creature, CardType::Artifact])
        .subtypes(vec![Subtype::Elf])
        .power_toughness(PowerToughness::fixed(5, 6))
        .flying()
        .build();
    let x = put(&mut g, &donor, BF);
    let y = enter(&mut g, &card("Clone"), x, true);
    if c.id == 40573 {
        change(&mut g, y, Modification::ChangeController(B));
    }
    g.add_counters(y, PLUS, 2).unwrap();
    assert_eq!(pt(&g, y), (7, 8));
    if c.scenario == "decline" {
        let z = enter(&mut g, &c.def, y, false);
        assert_eq!(g.current_name(z).as_deref(), Some(c.name.as_str()));
        if matches!(c.id, 16007 | 43112) {
            assert_eq!(pt(&g, z), (1, 1));
            assert!(g.object_has_ability(z, &StaticAbility::flying()));
            assert!(g.current_has_subtype(
                z,
                if c.id == 16007 {
                    Subtype::Dragon
                } else {
                    Subtype::Bird
                }
            ));
        } else {
            assert_eq!(g.calculated_toughness(z), Some(0));
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
            assert!(!g.battlefield.contains(&z));
        }
    } else if c.scenario == "nested" {
        let z = enter(&mut g, &c.def, y, true);
        assert_eq!(g.current_name(z).as_deref(), Some("Ancestral donor"));
        assert!(g.current_has_subtype(z, Subtype::Elf));
        assert!(g.object_has_ability(z, &StaticAbility::flying()));
        match c.id {
            12359 => assert_eq!(pt(&g, z), (0, 0)),
            31730 => assert_eq!(pt(&g, z), (7, 7)),
            17813 => assert_eq!(pt(&g, z), (7, 8)),
            _ => assert_eq!(pt(&g, z), (5, 6)),
        }
        match c.id {
            16006 => assert!(g.current_has_subtype(z, Subtype::Dragon)),
            40573 => assert!(g.current_has_subtype(z, Subtype::Faerie)),
            43109 => assert!(g.current_has_subtype(z, Subtype::Bird)),
            64888 => assert!(g.current_has_subtype(z, Subtype::Synth)),
            73294 => assert!(g.current_has_subtype(z, Subtype::Rogue)),
            _ => {}
        }
    } else {
        let mut e = if matches!(c.id, 12188 | 42691) {
            let s = put(&mut g, &c.def, BF);
            ability(&g, s, false, if c.id == 12188 { 0 } else { 2 })
        } else {
            let d = if c.id == 53263 {
                c.faces.last().unwrap()
            } else {
                &c.def
            };
            let s = put(&mut g, d, Zone::Stack);
            if c.id == 17939 {
                g.object_mut(s).unwrap().x_value = Some(1);
            }
            StackEntry::new(s, A).with_x(1)
        };
        e.targets = vec![if c.id == 22363 {
            Target::Player(A)
        } else {
            Target::Object(y)
        }];
        g.push_to_stack(e);
        resolve(&mut g, y);
        let ts = tokens(&g);
        assert_eq!(ts.len(), if c.id == 22363 { 2 } else { 1 });
        for t in ts {
            assert_eq!(g.current_name(t).as_deref(), Some("Ancestral donor"));
            assert_eq!(pt(&g, t), (5, 6));
            assert!(g.current_has_subtype(t, Subtype::Elf));
        }
    }
}
fn watcher(g: &mut GameState) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Cast witness")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::spell_cast(None, PlayerFilter::You),
            vec![Effect::gain_life(1)],
        )
        .build();
    put(g, &d, BF)
}
// The priority loop can already have stacked these triggers. Both belong to
// A, so put the cast witness last and resolve it before testing the copy.
fn witness(g: &mut GameState, mut q: TriggerQueue, watch: ObjectId) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.iter().filter(|e|e.object_id==watch).count(),1);
    let at=g.stack.iter().position(|e|e.object_id==watch).unwrap();
    assert!(at>0);
    let top=g.stack.len()-1;
    g.stack.swap(at,top);
    let before=g.player(A).unwrap().life;
    resolve(g, watch);
    assert_eq!(g.player(A).unwrap().life,before+1);
}
fn rally(c: &Case) {
    let green = ColorSet::GREEN;
    let blue = ColorSet::BLUE;
    for (i, (a, b)) in [
        (green, blue),
        (green, green),
        (blue, blue),
        (green.union(ColorSet::RED), blue.union(ColorSet::WHITE)),
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 && c.id != 51826 {
            break;
        }
        let mut g = game();
        let watch = watcher(&mut g);
        let [r, x, y] =
            [(ColorSet::RED, "Ineligible"), (a, "First"), (b, "Second")].map(|(color, name)| {
                let d = CardDefinitionBuilder::new(CardId::new(), name)
                    .card_types(vec![CardType::Creature])
                    .color_indicator(color)
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .build();
                put(&mut g, &d, BF)
            });
        let h = put(&mut g, &c.def, Zone::Hand);
        fund(&mut g, "CCGU");
        let action = cast(&g, h).unwrap();
        let q = perform(&mut g, action, 1, Pick(x, true));
        witness(&mut g,q,watch);
        assert_eq!(g.stack.len(), 2);
        assert!(g.is_tapped(x) && g.is_tapped(y) && !g.is_tapped(r));
        assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
        let original = g.stack[0].object_id;
        if c.id == 51833 {
            let trig = g.stack[1].target_id();
            counter(&mut g, trig);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, x);
            assert_eq!(tokens(&g).len(), 1);
            return;
        }
        resolve(&mut g, y);
        assert_eq!(g.stack.len(), 2);
        if c.id == 51827 {
            assert_eq!(g.stack[1].targets, vec![Target::Object(y)]);
        }
        assert!(pending(&mut g).entries.iter().all(|e| e.source != watch));
        if c.id == 51823 {
            let copy = g.stack[1].target_id();
            for victim in [original, copy] {
                let mut h = g.clone();
                counter(&mut h, victim);
                assert_eq!(h.stack.len(), 1);
                resolve(&mut h, x);
                assert_eq!(tokens(&h).len(), 1);
            }
        } else {
            resolve(&mut g, y);
            resolve(&mut g, x);
            assert_eq!(tokens(&g).len(), 2);
        }
    }
}
fn zinnia(c: &Case) {
    let mut g = game();
    let grant = put(&mut g, &c.def, BF);
    let watch = watcher(&mut g);
    let h = put(&mut g, &card("Grizzly Bears"), Zone::Hand);
    fund(&mut g, if c.id == 76850 { "CCCCCG" } else { "CCCG" });
    let a = cast(&g, h).unwrap();
    let q = perform(&mut g, a, if c.id == 76850 { 2 } else { 1 }, Pick(h, true));
    if c.id == 76850 {
        assert!(g.stack.is_empty());
        return;
    }
    witness(&mut g,q,watch);
    assert_eq!(g.stack.len(), 1);
    let id = g.stack[0].object_id;
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert_eq!(g.stack[0].optional_costs_paid.times_paid(0), 1);
    if c.id == 76841 {
        counter(&mut g, id);
        assert!(g.stack.is_empty());
        assert!(pending(&mut g).entries.is_empty());
        assert!(tokens(&g).is_empty());
        return;
    }
    if c.id == 76843 {
        put(&mut g, &card("Humility"), BF);
    }
    let key = g.object(id).unwrap().stable_id;
    resolve(&mut g, id);
    let x = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&x));
    let mut q = pending(&mut g);
    if c.id == 76843 {
        assert!(q.entries.is_empty());
        assert!(tokens(&g).is_empty());
        return;
    }
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    if c.id == 76842 {
        g.move_object_by_effect(x, Zone::Exile).unwrap();
    }
    let before = pt(&g, grant);
    resolve(&mut g, x);
    let ts = tokens(&g);
    assert_eq!(ts.len(), 1);
    assert_eq!(pt(&g, ts[0]), (1, 1));
    assert_eq!(g.current_name(ts[0]).as_deref(), Some("Grizzly Bears"));
    assert!(pending(&mut g).entries.iter().all(|e| e.source != watch));
    if c.id == 76845 {
        assert_eq!(pt(&g, grant), (before.0 + 1, before.1));
    }
}
fn exceptions(c: &Case) {
    let mut g = game();
    let donor = CardDefinitionBuilder::new(CardId::new(), "Donor")
        .card_types(vec![CardType::Creature, CardType::Artifact])
        .subtypes(vec![Subtype::Elf])
        .supertypes(vec![Supertype::Snow])
        .power_toughness(PowerToughness::fixed(3, 6))
        .color_indicator(ColorSet::RED)
        .mana_cost(ironsmith::ManaCost::from_generic(1))
        .build();
    let x = match c.id {
        6079 => g.create_object_from_definition(&donor, B, BF),
        38408 => put(&mut g, &donor, Zone::Library),
        46443 => {
            let old = put(&mut g, &donor, BF);
            g.add_counters(old, PLUS, 4).unwrap();
            change(
                &mut g,
                old,
                Modification::AddAbility(StaticAbility::flying()),
            );
            g.move_object_by_effect(old, Zone::Graveyard).unwrap()
        }
        _ => put(&mut g, &donor, Zone::Graveyard),
    };
    let e = match c.id {
        31621 => {
            let s = put(&mut g, &c.def, Zone::Stack);
            g.object_mut(s).unwrap().x_value = Some(1);
            StackEntry::new(s, A)
                .with_x(1)
                .with_targets(vec![Target::Object(x)])
        }
        6079 => {
            let s = put(&mut g, &c.def, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A));
            ability(&g, s, true, 0)
        }
        38208 => {
            let s = put(&mut g, &c.def, BF);
            ability(&g, s, false, 2)
                .with_x(1)
                .with_targets(vec![Target::Object(x)])
        }
        38408 => {
            let s = put(&mut g, &c.def, BF);
            ability(&g, s, false, 1)
        }
        _ => {
            let s = put(&mut g, &c.def, BF);
            ability(&g, s, true, 0).with_targets(vec![Target::Object(x)])
        }
    };
    g.push_to_stack(e);
    resolve(&mut g, x);
    let ts = tokens(&g);
    assert_eq!(ts.len(), 1);
    let t = ts[0];
    let y = enter(&mut g, &card("Clone"), t, true);
    for z in [t, y] {
        assert_eq!(g.current_name(z).as_deref(), Some("Donor"));
        assert!(g.current_has_supertype(z, Supertype::Snow));
        match c.id {
            3360 | 6079 | 31621 | 38208 => {
                let (size, kind, color) = match c.id {
                    3360 => ((5, 5), Subtype::Demon, ColorSet::BLACK),
                    6079 => ((3, 6), Subtype::Eldrazi, ColorSet::COLORLESS),
                    _ => ((4, 4), Subtype::Zombie, ColorSet::BLACK),
                };
                assert_eq!(pt(&g, z), size);
                assert_eq!(g.current_colors(z), Some(color));
                assert!(g.current_has_subtype(z, kind) && !g.current_has_subtype(z, Subtype::Elf));
                if c.id == 6079 {
                    assert!(!g.current_has_card_type(z, CardType::Artifact));
                }
            }
            38408 => {
                assert_eq!(pt(&g, z), (0, 2));
                assert!(
                    g.current_has_subtype(z, Subtype::Thopter)
                        && g.current_has_subtype(z, Subtype::Elf)
                );
                assert!(g.object_has_ability(z, &StaticAbility::flying()));
            }
            _ => {
                assert_eq!(pt(&g, z), (1, 1));
                assert_eq!(g.counter_count(z, PLUS), 0);
                assert!(!g.object_has_ability(z, &StaticAbility::flying()));
                assert_eq!(g.object_has_ability(z, &StaticAbility::haste()), z == t);
            }
        }
    }
}
fn identity(c: &Case) {
    let mut g = game();
    match c.id {
        32598 | 32599 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
                .card_types(vec![CardType::Creature, CardType::Planeswalker])
                .loyalty(4)
                .subtypes(vec![Subtype::Jace, Subtype::Human, Subtype::Soldier])
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            let x = g.create_object_from_definition(&d, B, BF);
            let y = enter(&mut g, &c.def, x, true);
            assert_eq!(g.current_name(y).as_deref(), Some("Walker"));
            assert!(
                g.current_has_card_type(y, CardType::Artifact)
                    && g.current_has_subtype(y, Subtype::Vehicle)
            );
            assert!(
                !g.current_has_card_type(y, CardType::Creature)
                    && !g.current_has_card_type(y, CardType::Planeswalker)
            );
            change(
                &mut g,
                y,
                Modification::AddCardTypes(vec![CardType::Creature]),
            );
            for k in [Subtype::Jace, Subtype::Human, Subtype::Soldier] {
                assert!(!g.current_has_subtype(y, k));
            }
        }
        51308 => {
            let x = put(&mut g, &card("Forest"), BF);
            change(
                &mut g,
                x,
                Modification::AddCardTypes(vec![CardType::Creature]),
            );
            let y = enter(&mut g, &c.def, x, true);
            assert!(g.current_has_card_type(y, CardType::Land) && !g.current_is_creature(y));
            assert_eq!(g.calculated_power(y), None);
            let s = put(&mut g, &card("Hydroform"), Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(y)]));
            resolve(&mut g, y);
            assert_eq!(pt(&g, y), (3, 3));
        }
        _ => {
            let x = put(&mut g, &card("Elvish Visionary"), Zone::Graveyard);
            let s = put(&mut g, &c.def, BF);
            g.add_counters(s, PLUS, 2).unwrap();
            change(&mut g, s, Modification::AddAbility(StaticAbility::haste()));
            let e = ability(&g, s, false, usize::from(c.id == 38953))
                .with_x(2)
                .with_targets(vec![Target::Object(x)]);
            g.push_to_stack(e);
            resolve(&mut g, x);
            assert_eq!(pt(&g, s), (3, 3));
            assert!(g.object_has_ability(s, &StaticAbility::haste()));
            assert!(pending(&mut g).entries.iter().all(|e| e.source != s));
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "volrath" => volrath(c),
        "rally" => rally(c),
        "zinnia" => zinnia(c),
        "clone" => clones(c),
        "nested" | "decline" | "token" => nested(c),
        "exceptions" => exceptions(c),
        "identity" => identity(c),
        _ => unreachable!(),
    }
}
