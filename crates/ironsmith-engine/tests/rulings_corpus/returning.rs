//! Distinguish costs paid before priority, triggers, and instructions on resolution.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind,
    CardType::*,
    CastingMethod, DecisionMaker, Effect, LegalAction, PlayerFilter, StackEntry, Subtype, Target,
    TriggerQueue, Until, compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{SelectObjectsContext, TargetsContext},
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    ids::StableId,
    object::{AttachmentTarget, ObjectKind},
    triggers::Trigger,
};
fn piece(types: &[CardType]) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Witness").card_types(types.to_vec());
    if types.contains(&Creature) {
        b = b.power_toughness(PowerToughness::fixed(2, 4));
    }
    if types.contains(&Planeswalker) {
        b = b.loyalty(4);
    }
    b.build()
}
fn add(g: &mut GameState, p: PlayerId, types: &[CardType]) -> ObjectId {
    g.create_object_from_definition(&piece(types), p, Zone::Battlefield)
}
fn key(g: &GameState, id: ObjectId) -> StableId {
    g.object(id).unwrap().stable_id
}
fn now(g: &GameState, s: StableId) -> ObjectId {
    g.find_object_by_stable_id(s).unwrap()
}
fn zone(g: &GameState, s: StableId) -> Zone {
    g.object(now(g, s)).unwrap().zone
}
fn modify(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn ability(
    g: &GameState,
    src: ObjectId,
    activated: bool,
    index: usize,
    ts: Vec<Target>,
) -> StackEntry {
    let (i, program) = g
        .current_abilities(src)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if activated => Some((i, a.effects)),
            AbilityKind::Triggered(a) if !activated => Some((i, a.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let mut e = StackEntry::ability(src, g.current_controller(src).unwrap(), program.clone())
        .with_ability_index(i);
    if !ts.is_empty() {
        let req = requirements(g, &program, e.controller, Some(src), None);
        e.target_assignments = build_target_assignments(&req, &ts, 0).unwrap();
        e.targets = ts;
    }
    e
}
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn spawn(g: &mut GameState, p: PlayerId, creator: PlayerId) {
    effect(
        g,
        p,
        Effect::create_tokens_player(
            piece(&[Artifact, Creature]),
            1,
            PlayerFilter::Specific(creator),
        ),
    );
}
struct Choose(ObjectId);
impl DecisionMaker for Choose {
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        assert!(
            c.candidates.iter().any(|o| o.legal && o.id == self.0),
            "{c:?}"
        );
        vec![self.0]
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let t = Target::Object(self.0);
        assert!(c.requirements[0].legal_targets.contains(&t));
        vec![t]
    }
}
struct Decline;
impl DecisionMaker for Decline {}
fn web(c: &Case) {
    let mut g = game();
    let witness = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(1, 2))
        .with_trigger(
            Trigger::this_leaves_battlefield(),
            vec![Effect::gain_life(2)],
        )
        .build();
    let id = g.create_object_from_definition(&witness, A, Zone::Battlefield);
    let k = key(&g, id);
    if c.id == 61583 {
        let t = g.create_object_from_definition(&piece(&[Sorcery]), B, Zone::Stack);
        g.push_to_stack(StackEntry::new(t, B));
    }
    let prior = g.stack.len();
    let spell = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let s = key(&g, spell);
    fund(
        &mut g,
        match c.id {
            2772 | 61575 => "w",
            56504 => "rg",
            59158 | 61566 => "1gw",
            61570 => "2g",
            61583 => "u",
            61588 => "2w",
            61596 => "4gg",
            _ => unreachable!(),
        },
    );
    g.tap(id);
    let a=compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==spell && matches!(casting_method.origin_method(),CastingMethod::Alternative(_)))).expect("web-slinging with one tapped creature");
    act(&mut g, A, a, &mut First).unwrap();
    drain(&mut g);
    assert_eq!(zone(&g, k), Zone::Hand);
    assert_eq!(g.stack.len(), prior + 2);
    assert_eq!(key(&g, g.stack[prior].object_id), s);
    assert_eq!(g.player(A).unwrap().life, 20);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().life, 22);
    assert_eq!(zone(&g, s), Zone::Stack);
    assert_eq!(key(&g, g.stack.last().unwrap().object_id), s);
}
fn bounce_trigger(c: &Case) {
    for spare in [false, true] {
        let mut g = game();
        let x = add(&mut g, A, &[Land, Artifact, Creature, Enchantment]);
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let k = key(&g, src);
        let e = ability(&g, src, false, 0, vec![]);
        assert!(
            requirements(&g, e.ability_effects.as_ref().unwrap(), A, Some(src), None).is_empty()
        );
        g.push_to_stack(e);
        if !spare {
            g.move_object_by_effect(x, Zone::Exile).unwrap();
        }
        resolve_stack_entry_with(&mut g, &mut Choose(src))
            .unwrap()
            .expect_complete();
        assert_eq!(zone(&g, k), Zone::Hand);
        if spare {
            assert!(g.battlefield.contains(&x));
        }
    }
}
fn limited(c: &Case) {
    for count in 0..=2 {
        let mut g = game();
        let gem = c.id == 36636;
        let src = if gem {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield)
        } else {
            let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
            g.move_object_by_effect(hand, Zone::Battlefield).unwrap()
        };
        let k = key(&g, src);
        let e = ability(&g, src, false, 0, vec![]);
        assert!(
            requirements(&g, e.ability_effects.as_ref().unwrap(), A, Some(src), None).is_empty()
        );
        if gem {
            g.push_to_stack(e);
        } else {
            drain(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, src);
        }
        // These permanents appeared after the trigger went on the stack.
        let mut ks = vec![];
        for _ in 0..count {
            let x = add(&mut g, A, &[if gem { Land } else { Artifact }]);
            ks.push(key(&g, x));
        }
        if !gem && count == 2 {
            resolve_stack_entry_with(&mut g, &mut Decline)
                .unwrap()
                .expect_complete();
        } else {
            resolve(&mut g);
        }
        let keep = gem || count == 1;
        assert_eq!(
            zone(&g, k),
            if keep {
                Zone::Battlefield
            } else {
                Zone::Graveyard
            }
        );
        for t in ks {
            assert_eq!(
                zone(&g, t),
                if keep { Zone::Hand } else { Zone::Battlefield }
            );
        }
    }
}
fn action(g: &GameState, src: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
        .max_by_key(|a| match a {
            LegalAction::ActivateAbility { ability_index, .. } => *ability_index,
            _ => unreachable!(),
        })
}
fn cost(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let k = key(&g, src);
    g.remove_summoning_sickness(src);
    let host = creature(&mut g, "Host", 1, 3);
    match c.id {
        37555 => {
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(host)));
            fund(&mut g, "1gu");
        }
        40345 => {
            g.add_counters(src, CounterType::Eon, 2).unwrap();
        }
        41387 => fund(&mut g, "3"),
        41207 => {
            g.add_counters(src, CounterType::PlusOnePlusOne, 1).unwrap();
            fund(&mut g, "u");
        }
        _ => unreachable!(),
    }
    let a = action(&g, src).unwrap();
    act(&mut g, A, a, &mut First).unwrap();
    assert_eq!(g.stack.len(), 1);
    assert_eq!(zone(&g, k), Zone::Hand);
    assert!(action(&g, now(&g, k)).is_none());
    if c.id == 41207 {
        resolve(&mut g);
        assert_eq!(zone(&g, k), Zone::Battlefield);
        let id = now(&g, k);
        assert_ne!(id, src);
        assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 0);
    }
}
fn sage(c: &Case) {
    for nonbasic in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.remove_summoning_sickness(src);
        let d = CardDefinitionBuilder::new(CardId::new(), "Nonbasic Forest")
            .card_types(vec![Land])
            .subtypes(vec![Subtype::Forest])
            .build();
        let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let k = key(&g, id);
        if nonbasic {
            modify(
                &mut g,
                id,
                Modification::AddSubtypes(vec![if c.id == 75816 {
                    Subtype::Cave
                } else {
                    Subtype::Gate
                }]),
            );
        }
        let extra = if c.id == 75816 {
            Subtype::Cave
        } else {
            Subtype::Gate
        };
        assert!(g.current_has_subtype(id, Subtype::Forest));
        assert_eq!(g.current_has_subtype(id, extra), nonbasic);
        g.create_object_from_definition(&piece(&[Artifact]), A, Zone::Library);
        let a = action(&g, src).unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        assert_eq!(zone(&g, k), Zone::Hand);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        resolve(&mut g);
        let p = g.player(A).unwrap();
        assert!(p.library.is_empty());
        assert_eq!(
            p.graveyard.len(),
            usize::from(!nonbasic),
            "nonbasic subtype before paying cost = {nonbasic}"
        );
        assert_eq!(p.hand.len(), 1 + usize::from(nonbasic));
    }
}
fn effect(g: &mut GameState, p: PlayerId, e: Effect) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, p, vec![e]));
    resolve(g);
}
fn discard(c: &Case) {
    for extra in [false, true] {
        let mut g = game();
        let horror = matches!(c.id, 17139 | 17140);
        let draw = c.id == 65873;
        let token = c.id == 17139;
        let p = if horror || c.id == 12561 { B } else { A };
        let z = CardDefinitionBuilder::new(CardId::new(), "Zombie")
            .card_types(vec![Artifact, Creature])
            .subtypes(vec![Subtype::Zombie])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let x = if token {
            spawn(&mut g, B, B);
            tokens(&g)[0]
        } else {
            g.create_object_from_definition(&z, p, Zone::Battlefield)
        };
        let k = key(&g, x);
        if extra {
            if horror {
                g.create_object_from_definition(&piece(&[Land]), B, Zone::Hand);
            } else {
                g.create_object_from_definition(&z, A, Zone::Battlefield);
            }
        }
        if draw {
            g.create_object_from_definition(&piece(&[Land]), A, Zone::Library);
        }
        let ts = vec![Target::Object(x)];
        let e = if horror {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            ability(&g, src, false, 0, ts)
        } else {
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            StackEntry::new(id, A).with_targets(ts)
        };
        g.push_to_stack(e);
        resolve(&mut g);
        if token {
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(g.find_object_by_stable_id(k).is_none());
            assert_eq!(g.player(B).unwrap().graveyard.len(), usize::from(extra));
            assert!(g.player(B).unwrap().hand.is_empty());
        } else if horror {
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
            assert_eq!(g.player(B).unwrap().hand.len(), usize::from(extra));
            if !extra {
                assert_eq!(zone(&g, k), Zone::Graveyard);
            }
        } else if draw {
            assert_eq!(zone(&g, k), Zone::Hand);
            assert_eq!(g.player(A).unwrap().hand.len(), 1 + usize::from(extra));
        } else {
            assert_eq!(
                zone(&g, k),
                if extra { Zone::Graveyard } else { Zone::Hand }
            );
        }
    }
}
fn targets(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(src);
    if c.id == 11415 {
        creature(&mut g, "Sacrifice", 2, 2);
    }
    fund(
        &mut g,
        match c.id {
            12129 => "5",
            50576 => "4w",
            _ => "",
        },
    );
    let before = compute_legal_actions(&g, A).unwrap();
    let d = if c.id == 11415 {
        piece(&[Creature])
    } else {
        c.def.clone()
    };
    let t = g.create_object_from_definition(&d, A, Zone::Graveyard);
    let a = action(&g, src).expect("activation with a legal graveyard target");
    let LegalAction::ActivateAbility {
        ability_index: i, ..
    } = &a
    else {
        unreachable!()
    };
    assert!(!before.iter().any(|v|matches!(v,LegalAction::ActivateAbility{source,ability_index,..} if *source==src&&ability_index==i)),"activation available with no graveyard target");
    let k = key(&g, src);
    act(&mut g, A, a, &mut ChooseGrave(t)).unwrap();
    assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(t)]);
    assert_eq!(
        zone(&g, k),
        if c.id == 11415 {
            Zone::Hand
        } else {
            Zone::Graveyard
        }
    );
}
struct ChooseGrave(ObjectId);
impl DecisionMaker for ChooseGrave {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let t = Target::Object(self.0);
        assert_eq!(c.requirements[0].legal_targets, vec![t.clone()]);
        vec![t]
    }
}
fn split(c: &Case) {
    for mask in 0..4 {
        let mut g = game();
        let ids = [add(&mut g, A, &[Land]), add(&mut g, B, &[Land])];
        let keys = ids.map(|x| key(&g, x));
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let req = requirements(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(src), None);
        let mut e = StackEntry::new(src, A).with_targets(ids.map(Target::Object).to_vec());
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
        g.push_to_stack(e);
        for (i, t) in ids.into_iter().enumerate() {
            if mask & (1 << i) != 0 {
                g.move_object_by_effect(t, Zone::Exile).unwrap();
            }
        }
        resolve(&mut g);
        for (i, k) in keys.into_iter().enumerate() {
            assert_eq!(
                zone(&g, k),
                if mask & (1 << i) != 0 {
                    Zone::Exile
                } else {
                    Zone::Hand
                }
            );
        }
    }
}
fn sacrifice(c: &Case) {
    for (self_target, self_sac) in [(true, true), (true, false), (false, true)] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let other = add(&mut g, A, &[Artifact]);
        let t = if self_target { src } else { other };
        let s = if self_sac { src } else { other };
        let tk = key(&g, t);
        let sk = key(&g, s);
        fund(&mut g, "1");
        struct Pay(ObjectId, ObjectId);
        impl DecisionMaker for Pay {
            fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
                Choose(self.0).decide_targets(g, c)
            }
            fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
                Choose(self.1).decide_objects(g, c)
            }
        }
        let a = action(&g, src).unwrap();
        act(&mut g, A, a, &mut Pay(t, s)).unwrap();
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(t)]);
        assert_eq!(zone(&g, sk), Zone::Graveyard);
        resolve(&mut g);
        assert_eq!(
            zone(&g, tk),
            if t == s { Zone::Graveyard } else { Zone::Hand }
        );
        assert_eq!(g.player(A).unwrap().hand.len(), usize::from(t != s));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "web" => web(c),
        "mandatory" => bounce_trigger(c),
        "limited" => limited(c),
        "cost" => cost(c),
        "sage" => sage(c),
        "discard" => discard(c),
        "targets" => targets(c),
        "split" => split(c),
        "sacrifice" => sacrifice(c),
        _ => panic!(),
    }
}
