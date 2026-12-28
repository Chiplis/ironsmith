//! Permissions granted before casting and spells cast during resolution.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, CastingMethod, ChooseSpec, DecisionMaker, Effect, EffectContext,
    LegalAction as Action, ManaCost, ManaSymbol as M, ObjectFilter, PlayerFilter, SpecialAction,
    StackEntry, Step, Target, TotalCost, TriggerQueue, check_triggers, compute_legal_actions,
    costs::Cost,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, NumberContext},
    game_loop::{
        add_lore_counters_and_check_chapters, extract_target_requirements_from_program_with_modes,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    generate_step_trigger_events,
    special_actions::{perform, perform_activate_mana_ability},
    static_abilities::StaticAbilityId as K,
    triggers::Trigger,
};
const BF: Zone = Zone::Battlefield;
const HAND: Zone = Zone::Hand;
const TIME: CounterType = CounterType::Time;
fn named(route: &str, name: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn queue(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn simple(t: CardType, n: u32) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Test")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(n));
    if t == CardType::Creature {
        b = b.power_toughness(PowerToughness::fixed(3, 3));
    }
    if matches!(t, CardType::Sorcery | CardType::Instant) {
        b = b.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    b.build()
}
fn offers(g: &GameState, id: ObjectId) -> Vec<Action> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,Action::CastSpell{spell_id,..} if *spell_id==id))
        .collect()
}
fn can(g: &GameState, id: ObjectId) -> bool {
    !offers(g, id).is_empty()
}
fn cast(g: &mut GameState, id: ObjectId) -> ObjectId {
    let key = g.object(id).unwrap().stable_id;
    let a = offers(g, id).into_iter().next().expect("cast offer");
    act(g, A, a, &mut First).unwrap();
    queue(g);
    let x = g.find_object_by_stable_id(key).unwrap();
    assert!(g.stack.iter().any(|s| s.object_id == x && !s.is_ability));
    x
}
fn spell(g: &mut GameState, d: &CardDefinition, targets: Vec<Target>) -> ObjectId {
    let id = put(g, d, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
    id
}
fn counter(g: &mut GameState, id: ObjectId) {
    let x = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        x,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g);
}
fn special(g: &GameState, action: SpecialAction) -> bool {
    compute_legal_actions(g, A)
        .unwrap()
        .contains(&Action::SpecialAction(action))
}
fn foretell(g: &mut GameState, id: ObjectId) -> ObjectId {
    let action = SpecialAction::Foretell { card_id: id };
    assert!(special(g, action.clone()));
    let n = g.stack.len();
    let stable = g.object(id).unwrap().stable_id;
    perform(action, g, A, &mut First).unwrap();
    assert_eq!(g.stack.len(), n);
    let x = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.exile.contains(&x) && g.is_foretold(x) && g.is_face_down(x));
    x
}
fn printed(t: CardType, price: M) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Printed")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_symbols(vec![M::Generic(1), M::Blue]))
        .foretell(ManaCost::from_symbols(vec![price]));
    if t == CardType::Creature {
        b = b.power_toughness(PowerToughness::fixed(2, 2));
    } else {
        b = b.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    b.build()
}
fn costs(d: &mut CardDefinition) {
    d.additional_cost = TotalCost::from_cost(Cost::life(3));
    d.optional_costs
        .push(ironsmith::OptionalCost::kicker(TotalCost::from_cost(
            Cost::life(2),
        )));
    d.alternative_casts.extend(
        CardDefinitionBuilder::new(CardId::new(), "Alternate")
            .overload(ManaCost::new())
            .build()
            .alternative_casts,
    );
}
fn check_extra(g: &mut GameState, id: ObjectId) {
    g.player_mut(A).unwrap().life = 2;
    assert!(!can(g, id));
    g.player_mut(A).unwrap().life = 20;
    assert_eq!(offers(g, id).len(), 1);
    cast(g, id);
    assert!(g.stack[0].optional_costs_paid.was_kicked());
    assert_eq!(g.player(A).unwrap().life, 15);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn devour(c: &Case) {
    let mut g = game();
    let angel = c.id >= 21561;
    let dream = if angel {
        named("dream-devourer", "Dream Devourer")
    } else {
        c.def.clone()
    };
    let src = put(&mut g, &dream, BF);
    let mdfc = matches!(c.id, 18466 | 21566);
    let mut d = if mdfc {
        let faces = subject(
            &json!({"route":"kolvori-god-of-kinship-the-ringhart-crest","faces":["Kolvori, God of Kinship","The Ringhart Crest"]}),
        );
        for f in &faces {
            g.register_linked_face_definition(f);
        }
        faces[0].clone()
    } else if c.id == 21565 {
        printed(CardType::Creature, M::Red)
    } else {
        let mut d = simple(CardType::Creature, 3);
        d.card.mana_cost = Some(ManaCost::from_symbols(vec![
            M::Generic(1),
            M::Green,
            M::Green,
        ]));
        d
    };
    if matches!(c.id, 18467 | 21567) {
        costs(&mut d);
    }
    let x = if angel {
        let id = put(&mut g, &d, Zone::Library);
        let key = g.object(id).unwrap().stable_id;
        spell(&mut g, &c.def, vec![]);
        resolve(&mut g);
        queue(&mut g);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g);
        queue(&mut g);
        assert!(g.stack.is_empty());
        assert!(!g.has_foretold_this_turn(A));
        let ex = g.find_object_by_stable_id(key).unwrap();
        assert!(g.exile.contains(&ex) && g.is_foretold(ex) && g.is_face_down(ex));
        assert!(g.can_player_look_at_face_down_exiled_card(ex, A));
        assert!(!g.can_player_look_at_face_down_exiled_card(ex, B));
        if matches!(c.id, 21561 | 21562) {
            let y = put(&mut g, &printed(CardType::Instant, M::Blue), HAND);
            fund(&mut g, "2");
            let a = g.new_object_id();
            g.push_to_stack(StackEntry::ability(a, B, vec![Effect::gain_life(1)]));
            foretell(&mut g, y);
            queue(&mut g);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, src);
            return;
        }
        ex
    } else {
        let id = put(&mut g, &d, HAND);
        fund(&mut g, "2");
        let a = g.new_object_id();
        g.push_to_stack(StackEntry::ability(a, B, vec![Effect::gain_life(1)]));
        g.turn.active_player = B;
        assert!(!special(&g, SpecialAction::Foretell { card_id: id }));
        g.turn.active_player = A;
        let ex = foretell(&mut g, id);
        queue(&mut g);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].object_id, src);
        resolve(&mut g);
        assert_eq!(g.current_power(src), Some(2));
        resolve(&mut g);
        if c.id != 18469 {
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        }
        ex
    };
    if mdfc {
        g.turn.turn_number += 2;
        fund(&mut g, "g");
        let mut t = g.clone();
        let back = cast(&mut t, x);
        assert_eq!(t.object(back).unwrap().name, "The Ringhart Crest");
        fund(&mut g, "g");
        let a=offers(&g,x).into_iter().find(|a|matches!(a,Action::CastSpell{casting_method,..}if !matches!(casting_method.origin_method(),CastingMethod::SplitOtherHalf|CastingMethod::SplitOtherHalfPlayFrom{..}))).unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        return;
    }
    if c.id == 21565 {
        g.turn.turn_number += 2;
        // Exercise the granted option first, then check that it coexists with the printed cost.
        for cost in ["u", "r"] {
            let mut t = g.clone();
            fund(&mut t, cost);
            assert!(can(&t, x), "foretell cost unavailable with {cost}");
            cast(&mut t, x);
            assert_eq!(t.player(A).unwrap().mana_pool.total(), 0);
        }
        return;
    }
    fund(&mut g, "gg");
    assert!(!can(&g, x));
    g.turn.turn_number += 2;
    let mut t = g.clone();
    t.player_mut(A).unwrap().mana_pool.green = 1;
    t.player_mut(A).unwrap().mana_pool.white = 2;
    assert!(!can(&t, x));
    if matches!(c.id, 18467 | 21567) {
        check_extra(&mut g, x);
    } else {
        cast(&mut g, x);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    }
}
fn charger(c: &Case) {
    for count in 0..=if c.id == 51931 { 1 } else { 3 } {
        let mut g = game();
        for _ in 0..count {
            put(&mut g, &c.def, BF);
        }
        let d = if c.id == 51931 {
            printed(CardType::Instant, M::Blue)
        } else {
            c.def.clone()
        };
        let id = put(&mut g, &d, HAND);
        g.turn.active_player = B;
        let cost = if c.id == 51931 && count == 1 {
            0
        } else {
            2u32.saturating_sub(count)
        };
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        pool.colorless = u64::from(cost);
        let a = SpecialAction::Foretell { card_id: id };
        assert_eq!(special(&g, a.clone()), count > 0 && c.id != 51931);
        g.turn.active_player = A;
        if cost > 0 {
            g.player_mut(A).unwrap().mana_pool.colorless -= 1;
            assert!(!special(&g, a));
            g.player_mut(A).unwrap().mana_pool.colorless += 1;
        }
        let ex = foretell(&mut g, id);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        if c.id == 51931 {
            if count == 1 {
                let next = put(&mut g, &d, HAND);
                assert!(!special(&g, SpecialAction::Foretell { card_id: next }));
            }
        } else {
            g.turn.turn_number += 1;
            fund(&mut g, "1u");
            assert!(!can(&g, ex));
            fund(&mut g, "1");
            cast(&mut g, ex);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
    }
}
fn restricted_source(g: &mut GameState, c: &Case) {
    let x = put(g, &c.def, BF);
    if c.id < 40000 {
        g.remove_summoning_sickness(x);
        let i = compute_legal_actions(g, A)
            .unwrap()
            .iter()
            .find_map(|a| match a {
                Action::ActivateManaAbility {
                    source,
                    ability_index,
                } if *source == x => Some(*ability_index),
                _ => None,
            })
            .unwrap();
        perform_activate_mana_ability(g, A, x, i, &mut First).unwrap();
    } else {
        let mut q = TriggerQueue::new();
        add_lore_counters_and_check_chapters(g, x, 2, &mut q).unwrap();
        try_drain_pending_trigger_events(g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
        while !g.stack.is_empty() {
            resolve(g);
        }
    }
}
fn restricted(c: &Case) {
    let mut g = game();
    let karfell = c.id < 40000;
    if c.id == 45384 {
        restricted_source(&mut g, c);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
        let plain = put(&mut g, &simple(CardType::Creature, 2), HAND);
        assert!(!can(&g, plain));
        let x = put(&mut g, &printed(CardType::Creature, M::Blue), HAND);
        cast(&mut g, x);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        return;
    }
    for t in [CardType::Instant, CardType::Creature] {
        let mut g = game();
        let mut d = printed(t, M::Blue);
        if matches!(c.id, 35972 | 45380) {
            costs(&mut d);
        }
        let id = put(&mut g, &d, HAND);
        restricted_source(&mut g, c);
        if karfell {
            fund(&mut g, "1");
        }
        let x = g.new_object_id();
        g.push_to_stack(StackEntry::ability(x, B, vec![Effect::gain_life(1)]));
        let ex = foretell(&mut g, id);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        resolve(&mut g);
        g.turn.turn_number += 2;
        if c.id == 35973 {
            restricted_source(&mut g, c);
            assert_eq!(can(&g, ex), t == CardType::Instant);
        } else if matches!(c.id, 35972 | 45380) {
            fund(&mut g, "u");
            check_extra(&mut g, ex);
        }
    }
}
struct X(u32);
impl DecisionMaker for X {
    fn decide_number(&mut self, _: &GameState, n: &NumberContext) -> u32 {
        if n.is_x_value {
            self.0.clamp(n.min, n.max)
        } else {
            n.min
        }
    }
    fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
        self.0 > 0 && b.can_accept
    }
}
fn angels(c: &Case) {
    for n in 1..=3 {
        let mut g = game();
        let id = put(&mut g, &c.def, HAND);
        fund(&mut g, "2");
        let ex = foretell(&mut g, id);
        g.turn.turn_number += 2;
        fund(&mut g, "w");
        g.player_mut(A).unwrap().mana_pool.colorless = u64::from(n) * 2;
        let a = offers(&g, ex).remove(0);
        act(&mut g, A, a, &mut X(n)).unwrap();
        assert_eq!(g.stack[0].x_value, Some(n));
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        resolve(&mut g);
        assert_eq!(g.battlefield.len(), n as usize);
        assert!(g.battlefield.iter().all(|x| g.current_power(*x) == Some(4)));
    }
}
fn expertise(c: &Case) {
    let mut g = game();
    let limit = match c.id {
        5181..=5188 => 4,
        35983..=35990 => 2,
        54219..=54227 => 5,
        _ => 3,
    };
    let baral = limit == 4;
    let kari = limit == 2;
    let rishkar = limit == 5;
    let triggers = matches!(c.id, 5182 | 35984 | 54220 | 62183 | 76282);
    let mut targets = vec![];
    let mut witness = None;
    if baral || kari {
        let d = if c.id == 5187 {
            simple(CardType::Creature, 4)
        } else if triggers {
            CardDefinitionBuilder::new(CardId::new(), "Watcher")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(4, 4))
                .mana_cost(ManaCost::from_generic(6))
                .with_trigger(
                    if kari {
                        Trigger::becomes_untapped()
                    } else {
                        Trigger::this_leaves_battlefield()
                    },
                    vec![Effect::gain_life(1)],
                )
                .build()
        } else {
            simple(CardType::Creature, 6)
        };
        let x = put(&mut g, &d, BF);
        if kari {
            g.tap(x);
        }
        targets.push(Target::Object(x));
        witness = Some(x);
    }
    if rishkar && c.id != 54224 {
        creature(&mut g, "Power", 1, 2);
        let draw = if c.id == 54227 {
            simple(CardType::Creature, 4)
        } else {
            simple(CardType::Land, 0)
        };
        put(&mut g, &draw, Zone::Library);
    }
    if triggers {
        let spy = CardDefinitionBuilder::new(CardId::new(), "Spell watcher")
            .card_types(vec![CardType::Enchantment])
            .with_trigger(
                Trigger::spell_cast(None, PlayerFilter::You),
                vec![Effect::gain_life(2)],
            )
            .build();
        put(&mut g, &spy, BF);
        if matches!(c.id, 62183 | 54220) {
            let first = CardDefinitionBuilder::new(CardId::new(), "First effect")
                .card_types(vec![CardType::Enchantment])
                .with_trigger(
                    if rishkar {
                        Trigger::you_draw_card()
                    } else {
                        Trigger::enters_battlefield(ObjectFilter::creature(), None)
                    },
                    vec![Effect::gain_life(1)],
                )
                .build();
            put(&mut g, &first, BF);
        }
        if c.id == 76282 {
            put(
                &mut g,
                &named("endangered-armodon", "Endangered Armodon"),
                BF,
            );
        }
    }
    let src = spell(&mut g, &c.def, targets);
    let key = g.object(src).unwrap().stable_id;
    match c.id {
        5181 | 35983 | 54219 | 62182 | 76281 => {
            for mode in 0..3 {
                let mut t = g.clone();
                let mut d = if mode == 0 {
                    CardDefinitionBuilder::new(CardId::new(), "No cost")
                        .card_types(vec![CardType::Sorcery])
                        .with_spell_effect(vec![Effect::gain_life(1)])
                        .build()
                } else {
                    CardDefinitionBuilder::new(CardId::new(), "Price")
                        .card_types(vec![CardType::Sorcery])
                        .mana_cost(ManaCost::from_symbols(vec![
                            M::Generic((limit + mode - 3) as u8),
                            M::Blue,
                            M::Blue,
                        ]))
                        .overload(ManaCost::new())
                        .with_spell_effect(vec![Effect::gain_life(1)])
                        .build()
                };
                d.additional_cost = TotalCost::from_cost(Cost::life(3));
                put(&mut t, &d, HAND);
                resolve(&mut t);
                assert_eq!(t.stack.len(), usize::from(mode != 2));
                assert_eq!(t.player(A).unwrap().life, if mode != 2 { 17 } else { 20 });
            }
        }
        5183 | 35985 | 54221 | 62184 | 76283 => {
            let x = put(&mut g, &simple(CardType::Land, 0), HAND);
            resolve(&mut g);
            assert!(g.stack.is_empty());
            assert!(g.player(A).unwrap().hand.contains(&x));
        }
        5184 | 35986 => {
            put(&mut g, &simple(CardType::Instant, 1), HAND);
            let mut t = g.clone();
            resolve(&mut t);
            assert_eq!(t.stack.len(), 1);
            g.move_object_by_effect(witness.unwrap(), Zone::Graveyard)
                .unwrap();
            resolve(&mut g);
            assert!(g.stack.is_empty());
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        5188 | 35990 | 54226 | 62187 | 76287 => {
            let mut t = g.clone();
            put(&mut t, &named("reclaim", "Reclaim"), HAND);
            resolve(&mut t);
            assert!(t.stack.is_empty());
            let counterspell = named("counterspell", "Counterspell");
            let counter_id = put(&mut g, &counterspell, HAND);
            let req = extract_target_requirements_from_program_with_modes(
                &g,
                counterspell.spell_effect.as_ref().unwrap(),
                A,
                Some(counter_id),
                None,
            );
            assert!(
                req.iter()
                    .any(|r| r.legal_targets.contains(&Target::Object(src))),
                "Expertise must be a legal Counterspell target immediately before resolution"
            );
            resolve(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].targets, vec![Target::Object(src)]);
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
            resolve(&mut g);
            assert!(g.stack.is_empty());
        }
        5187 | 54227 => {
            resolve(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.object(g.stack[0].object_id).unwrap().name, "Test");
            assert!(g.player(A).unwrap().hand.is_empty());
        }
        54224 | 54225 => {
            let count = if c.id == 54224 { 0 } else { 4 };
            creature(&mut g, "Changed", count, 4);
            for _ in 0..5 {
                put(&mut g, &simple(CardType::Land, 0), Zone::Library);
            }
            put(&mut g, &simple(CardType::Creature, 5), HAND);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), count as usize);
            assert_eq!(g.stack.len(), 1);
        }
        76284 => {
            let x = put(
                &mut g,
                &named("monastery-swiftspear", "Monastery Swiftspear"),
                BF,
            );
            put(&mut g, &named("expedite", "Expedite"), HAND);
            resolve(&mut g);
            assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(!g.battlefield.contains(&x));
            queue(&mut g);
            assert!(g.stack.iter().any(|e| e.is_ability && e.object_id == x));
            resolve(&mut g);
            resolve(&mut g);
            assert!(g.stack.is_empty());
        }
        _ => {
            assert!(triggers);
            put(&mut g, &simple(CardType::Instant, 1), HAND);
            resolve(&mut g);
            queue(&mut g);
            assert!(!g.stack[0].is_ability);
            assert!(g.stack.iter().skip(1).all(|e| e.is_ability));
            assert_eq!(g.stack.len(), if c.id == 62183 { 5 } else { 3 });
        }
    }
}
fn onetime(g: &mut GameState, src: ObjectId, z: Zone) {
    ironsmith::execute_effect(
        g,
        &Effect::may_cast_matching_spell_without_paying_mana_cost(
            PlayerFilter::You,
            ObjectFilter::nonland(),
            z,
        ),
        &mut EffectContext::new(src, A, &mut First),
    )
    .unwrap();
}
fn mastery(c: &Case) {
    let mut g = game();
    creature(&mut g, "Creature", 1, 1);
    let src = put(&mut g, &simple(CardType::Artifact, 1), BF);
    let id = put(&mut g, &c.def, HAND);
    fund(
        &mut g,
        match c.id {
            4986 => "1b",
            16842 => "2ww",
            23421 => "2rr",
            33073 => "2u",
            _ => "3g",
        },
    );
    assert!(offers(&g, id).iter().any(|x| matches!(
        x,
        Action::CastSpell {
            casting_method: CastingMethod::Alternative(_) | CastingMethod::AlternativePrice { .. },
            ..
        }
    )));
    let before = g.player(A).unwrap().mana_pool.total();
    onetime(&mut g, src, HAND);
    assert_eq!(g.stack.len(), 1);
    let s = &g.stack[0];
    assert!(!matches!(
        s.casting_method,
        CastingMethod::Alternative(_) | CastingMethod::AlternativePrice { .. }
    ));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), before);
}
fn access(c: &Case) {
    let mut g = game();
    if matches!(c.id, 2154 | 21714 | 32898) {
        let x = put(&mut g, &c.def, HAND);
        fund(&mut g, "3uu");
        assert!(!can(&g, x));
        if c.id != 21714 {
            assert!(special(&g, SpecialAction::Suspend { card_id: x }));
        }
        let src = put(&mut g, &simple(CardType::Artifact, 1), BF);
        onetime(&mut g, src, HAND);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.object(g.stack[0].object_id).unwrap().name, c.name);
        return;
    }
    if matches!(c.id, 25522 | 40379 | 76380) {
        let z = if c.id == 76380 {
            spell(&mut g, &c.def, vec![]);
            resolve(&mut g);
            Zone::Graveyard
        } else {
            put(&mut g, &c.def, BF);
            Zone::Library
        };
        let mut d = CardDefinitionBuilder::new(CardId::new(), "Suspend and cycle")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .mana_cost(ManaCost::from_generic(1))
            .suspend(1, ManaCost::from_generic(1))
            .build();
        let cycle = named("street-wraith", "Street Wraith");
        d.abilities.extend(
            cycle
                .abilities
                .into_iter()
                .filter(|a| matches!(a.kind, AbilityKind::Activated(_))),
        );
        let x = put(&mut g, &d, z);
        let hand = put(&mut g, &d, HAND);
        fund(&mut g, "2");
        assert!(can(&g, x));
        for (id, yes) in [(hand, true), (x, false)] {
            assert_eq!(special(&g, SpecialAction::Suspend { card_id: id }), yes);
            if c.id == 25522 {
                assert_eq!(
                    compute_legal_actions(&g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,Action::ActivateAbility{source,..} if *source==id)),
                    yes
                );
            }
        }
        return;
    }
    let provider = if matches!(c.id, 67139 | 71263) {
        c.def.clone()
    } else {
        named("underworld-breach", "Underworld Breach")
    };
    put(&mut g, &provider, BF);
    let ty = if c.id == 67139 {
        CardType::Enchantment
    } else {
        CardType::Artifact
    };
    let missing = if matches!(c.id, 67139 | 71263) {
        CardDefinitionBuilder::new(CardId::new(), "Unpriced")
            .card_types(vec![ty])
            .build()
    } else {
        c.def.clone()
    };
    let no = put(&mut g, &missing, Zone::Graveyard);
    let yes = put(&mut g, &simple(ty, 0), Zone::Graveyard);
    for _ in 0..4 {
        put(&mut g, &simple(CardType::Land, 0), Zone::Graveyard);
    }
    fund(&mut g, "2");
    g.refresh_continuous_state().unwrap();
    assert!(can(&g, yes));
    assert!(!can(&g, no));
}
fn timed(t: CardType) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Clock")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(4))
        .suspend(1, ManaCost::from_generic(1));
    if t == CardType::Creature {
        b = b.power_toughness(PowerToughness::fixed(3, 3));
    } else {
        b = b.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    b.build()
}
fn timing(c: &Case) {
    let mut g = game();
    let ty = if c.id == 51288 {
        CardType::Sorcery
    } else {
        CardType::Creature
    };
    let d = timed(ty);
    let x = put(&mut g, &d, HAND);
    fund(&mut g, "2");
    let a = SpecialAction::Suspend { card_id: x };
    assert!(special(&g, a.clone()));
    if matches!(c.id, 47194 | 59119) {
        let id = g.create_object_from_definition(&c.def, B, Zone::Stack);
        let mut entry = StackEntry::new(id, B);
        if c.id == 47194 {
            entry.targets.push(Target::Player(A));
        }
        g.push_to_stack(entry);
        resolve(&mut g);
        g.update_cant_effects();
        assert!(!special(&g, a));
        return;
    }
    g.turn.active_player = B;
    assert!(!special(&g, a.clone()));
    if matches!(c.id, 65658 | 65662) {
        put(&mut g, &c.def, BF);
        g.refresh_continuous_state().unwrap();
        assert!(special(&g, a.clone()));
        if c.id == 65658 {
            spell(
                &mut g,
                &named("sudden-shock", "Sudden Shock"),
                vec![Target::Player(B)],
            );
            assert!(!special(&g, a));
        } else {
            perform(a, &mut g, A, &mut First).unwrap();
            assert_eq!(g.exile.len(), 1);
        }
        return;
    }
    put(&mut g, &simple(CardType::Land, 0), Zone::Library);
    spell(&mut g, &c.def, vec![]);
    resolve(&mut g);
    assert!(special(&g, a.clone()));
    let y = put(&mut g, &d, HAND);
    perform(SpecialAction::Suspend { card_id: y }, &mut g, A, &mut First).unwrap();
    assert!(special(&g, a.clone()));
    let other = put(&mut g, &simple(ty, 0), HAND);
    cast(&mut g, other);
    assert!(!special(&g, a));
}
fn suspended(g: &GameState, id: ObjectId) -> bool {
    let d = named("clockspinning", "Clockspinning");
    let r = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        A,
        None,
        None,
    );
    r[0].legal_targets.contains(&Target::Object(id))
}
fn last(g: &mut GameState, id: ObjectId) {
    let n = g.counter_count(id, TIME);
    assert!(n > 0);
    let (_, event) = g.remove_counters(id, TIME, n, None, None).unwrap();
    let mut q = TriggerQueue::new();
    for t in check_triggers(g, &event) {
        if t.source == id
            && t.ability
                .effects
                .all_effects()
                .into_iter()
                .any(|e| e.0.contains_current_source_suspend_cast())
        {
            q.add(t);
        }
    }
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn upkeep(g: &mut GameState, id: ObjectId) -> usize {
    g.turn.turn_number += 1;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let e = generate_step_trigger_events(g).unwrap();
    let mut q = TriggerQueue::new();
    for t in check_triggers(g, &e) {
        if t.source == id {
            q.add(t);
        }
    }
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn exile(c: &Case) {
    let mut g = game();
    if c.id == 1800 {
        for stop in [true, false] {
            let mut t = g.clone();
            let id = spell(&mut t, &c.def, vec![]);
            let key = t.object(id).unwrap().stable_id;
            if stop {
                counter(&mut t, id);
            } else {
                resolve(&mut t);
            }
            let y = t.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                t.object(y).unwrap().zone,
                if stop { Zone::Graveyard } else { Zone::Exile }
            );
            assert!(!t.is_face_down(y) && !t.is_foretold(y));
        }
        return;
    }
    if c.id == 16347 {
        for z in [HAND, Zone::Exile] {
            let mut t = g.clone();
            let x = put(&mut t, &c.def, z);
            let src = put(&mut t, &simple(CardType::Artifact, 0), BF);
            onetime(&mut t, src, z);
            assert_eq!(t.stack.len(), 1);
            assert_ne!(x, t.stack[0].object_id);
            resolve(&mut t);
            assert_eq!(t.player(B).unwrap().life, if z == HAND { 18 } else { 15 });
        }
        return;
    }
    let z = if c.id == 54882 { Zone::Exile } else { HAND };
    let x = put(&mut g, &c.def, z);
    let key = g.object(x).unwrap().stable_id;
    if z == Zone::Exile {
        let src = put(&mut g, &simple(CardType::Artifact, 0), BF);
        onetime(&mut g, src, z);
        queue(&mut g);
    } else {
        fund(&mut g, "wu");
        cast(&mut g, x);
    }
    if c.id == 54880 {
        assert_eq!(g.stack.len(), 2);
        let t = g.stack[1].target_id();
        spell(&mut g, &named("stifle", "Stifle"), vec![Target::Object(t)]);
        resolve(&mut g);
    } else if c.id == 54879 {
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g);
        let ex = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.counter_count(ex, TIME), 3);
        assert!(suspended(&g, ex));
        last(&mut g, ex);
        resolve(&mut g);
        queue(&mut g);
    }
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g);
    assert!(
        g.battlefield
            .contains(&g.find_object_by_stable_id(key).unwrap())
    );
}
fn clock(g: &mut GameState) -> ObjectId {
    let x = put(g, &timed(CardType::Sorcery), Zone::Exile);
    g.add_counters(x, TIME, 1);
    x
}
fn activate(g: &mut GameState, src: ObjectId) {
    g.remove_summoning_sickness(src);
    let a = compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,Action::ActivateAbility{source,..} if *source==src))
        .unwrap();
    act(g, A, a, &mut First).unwrap();
    queue(g);
}
fn choice(g: &mut GameState, id: ObjectId) {
    assert!(suspended(g, id));
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    last(g, id);
    assert!(!suspended(g, id));
    let mut t = g.clone();
    resolve_stack_entry_with(&mut t, &mut X(0))
        .unwrap()
        .expect_complete();
    assert!(t.exile.contains(&id));
    assert!(t.stack.is_empty());
    assert_eq!(upkeep(&mut t, id), 0);
    resolve(g);
    assert_eq!(g.stack.len(), 1);
    assert!(!g.stack[0].is_ability);
    assert!(!g.exile.contains(&id));
}
fn suspend(c: &Case) {
    let mut g = game();
    match c.id {
        1498..=1500 => {
            let src = put(&mut g, &c.def, BF);
            let d = match c.id {
                1498 => timed(CardType::Creature),
                1499 => simple(CardType::Creature, 4),
                _ => simple(CardType::Land, 0),
            };
            let new = put(&mut g, &d, Zone::Library);
            let key = g.object(new).unwrap().stable_id;
            let old = clock(&mut g);
            g.add_counters(old, TIME, 1);
            let unrelated = put(&mut g, &simple(CardType::Land, 0), Zone::Exile);
            g.add_counters(unrelated, TIME, 3);
            let opp = g.create_object_from_definition(&timed(CardType::Creature), B, Zone::Exile);
            g.add_counters(opp, TIME, 3);
            activate(&mut g, src);
            resolve(&mut g);
            let ex = g.find_object_by_stable_id(key).unwrap();
            assert!(g.exile.contains(&ex));
            assert_eq!(g.counter_count(ex, TIME), if c.id == 1500 { 0 } else { 4 });
            assert_eq!(g.counter_count(old, TIME), 1);
            assert_eq!(g.counter_count(unrelated, TIME), 2);
            assert_eq!(g.counter_count(opp, TIME), 3);
            assert_eq!(upkeep(&mut g, ex), usize::from(c.id == 1498));
            if c.id == 1498 {
                resolve(&mut g);
                assert_eq!(g.counter_count(ex, TIME), 3);
            }
        }
        16330 | 16331 => {
            let mut d = CardDefinitionBuilder::new(CardId::new(), "Before delay")
                .card_types(vec![CardType::Sorcery])
                .mana_cost(ManaCost::from_generic(3))
                .flashback(ManaCost::new())
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            d.additional_cost = TotalCost::from_cost(Cost::life(3));
            let x = put(
                &mut g,
                &d,
                if c.id == 16330 { Zone::Graveyard } else { HAND },
            );
            let key = g.object(x).unwrap().stable_id;
            if c.id == 16331 {
                fund(&mut g, "3");
            }
            let spell_id = cast(&mut g, x);
            assert_eq!(g.player(A).unwrap().life, 17);
            spell(&mut g, &c.def, vec![Target::Object(spell_id)]);
            resolve(&mut g);
            let ex = g.find_object_by_stable_id(key).unwrap();
            assert!(g.exile.contains(&ex));
            assert_eq!(g.counter_count(ex, TIME), 3);
            assert!(suspended(&g, ex));
            last(&mut g, ex);
            let mut poor = g.clone();
            poor.player_mut(A).unwrap().life = 2;
            resolve(&mut poor);
            assert!(poor.stack.is_empty() && poor.exile.contains(&ex));
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, 14);
            assert_eq!(g.stack.len(), 1);
        }
        43114 => {
            let x = clock(&mut g);
            let first = put(&mut g, &simple(CardType::Instant, 0), HAND);
            cast(&mut g, first);
            resolve(&mut g);
            let mut t = g.clone();
            last(&mut t, x);
            resolve(&mut t);
            assert_eq!(t.stack.len(), 1);
            put(&mut g, &c.def, BF);
            g.refresh_continuous_state().unwrap();
            g.update_cant_effects();
            last(&mut g, x);
            resolve(&mut g);
            assert!(g.stack.is_empty() && g.exile.contains(&x));
        }
        53941 | 53942 => {
            for vanishing in [false, true] {
                let mut g = game();
                let src = put(&mut g, &c.def, BF);
                let x = if vanishing {
                    let id = put(&mut g, &named("keldon-marauders", "Keldon Marauders"), BF);
                    g.add_counters(id, TIME, 1);
                    id
                } else {
                    clock(&mut g)
                };
                fund(&mut g, "1r");
                activate(&mut g, src);
                assert_eq!(g.counter_count(x, TIME), 0);
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack[0].object_id, src);
                assert_eq!(g.stack[1].object_id, x);
            }
        }
        53969 => {
            let x = put(&mut g, &c.def, Zone::Exile);
            let key = g.object(x).unwrap().stable_id;
            g.add_counters(x, TIME, 1);
            last(&mut g, x);
            resolve(&mut g);
            resolve(&mut g);
            let id = g.find_object_by_stable_id(key).unwrap();
            assert!(g.current_has_static_ability_id(id, K::Haste));
            g.effect_store.continuous_effects.cleanup_end_of_turn();
            g.turn.turn_number += 1;
            g.refresh_continuous_state().unwrap();
            assert!(g.current_has_static_ability_id(id, K::Haste));
            g.set_current_controller(id, B).unwrap();
            assert!(!g.current_has_static_ability_id(id, K::Haste));
        }
        64423 => {
            g.create_object_from_definition(&simple(CardType::Creature, 2), B, BF);
            let x = put(&mut g, &c.def, Zone::Exile);
            g.add_counters(x, TIME, 1);
            choice(&mut g, x);
        }
        65036 | 65037 | 65038 | 65045 => {
            let src = put(&mut g, &c.def, BF);
            if c.id == 65036 {
                put(&mut g, &named("doubling-season", "Doubling Season"), BF);
            }
            let id = put(&mut g, &simple(CardType::Instant, 0), HAND);
            cast(&mut g, id);
            resolve(&mut g);
            let next = put(&mut g, &simple(CardType::Creature, 1), HAND);
            let key = g.object(next).unwrap().stable_id;
            fund(&mut g, "1");
            let orig = cast(&mut g, next);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, src);
            if c.id == 65045 {
                let mut t = g.clone();
                counter(&mut t, orig);
                resolve(&mut t);
                assert_eq!(t.stack.len(), 1);
                assert_ne!(t.stack[0].object_id, orig);
                resolve(&mut t);
                assert_eq!(t.battlefield.len(), 2);
            }
            resolve(&mut g);
            let ex = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.counter_count(ex, TIME), 4);
            assert!(g.exile.contains(&ex));
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|x| g.object(**x).unwrap().kind == ironsmith::object::ObjectKind::Token)
                    .count(),
                1
            );
            if matches!(c.id, 65037 | 65038) {
                choice(&mut g, ex);
            }
        }
        67637 => {
            for owner in [A, B] {
                for _ in 0..2 {
                    g.create_object_from_definition(
                        &simple(CardType::Creature, 0),
                        owner,
                        Zone::Library,
                    );
                }
            }
            spell(&mut g, &c.def, vec![Target::Player(B)]);
            resolve(&mut g);
            let ex = *g
                .exile
                .iter()
                .find(|x| g.object(**x).unwrap().owner == A)
                .unwrap();
            assert_eq!(g.counter_count(ex, TIME), 0);
            assert!(!suspended(&g, ex));
            assert!(g.stack.is_empty());
            g.add_counters(ex, TIME, 1);
            choice(&mut g, ex);
        }
        69773 => {
            let x = clock(&mut g);
            assert_eq!(upkeep(&mut g, x), 1);
            for _ in 0..2 {
                let t = g.stack[0].target_id();
                spell(&mut g, &c.def, vec![Target::Object(t)]);
                resolve(&mut g);
                assert!(g.stack.is_empty());
                assert!(g.exile.contains(&x));
                if g.counter_count(x, TIME) == 1 {
                    assert_eq!(upkeep(&mut g, x), 1);
                    resolve(&mut g);
                    queue(&mut g);
                    assert_eq!(g.counter_count(x, TIME), 0);
                    assert_eq!(g.stack.len(), 1);
                }
            }
            assert_eq!(upkeep(&mut g, x), 0);
        }
        72073 => {
            let src = put(&mut g, &c.def, BF);
            let d = timed(CardType::Creature);
            let ex = put(&mut g, &d, Zone::Exile);
            g.add_counters(ex, TIME, 1);
            assert!(suspended(&g, ex));
            let x = put(&mut g, &d, BF);
            g.add_counters(x, TIME, 1);
            let spec = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Activated(a) => a.choices.first(),
                    _ => None,
                })
                .unwrap();
            let legal = ironsmith::compute_legal_targets(&g, spec, A, Some(src));
            assert!(legal.contains(&Target::Object(x)));
            assert!(!legal.contains(&Target::Object(ex)));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "devour" => devour(c),
        "charger" => charger(c),
        "restricted" => restricted(c),
        "angels" => angels(c),
        "expertise" => expertise(c),
        "access" => access(c),
        "timing" => timing(c),
        "exile" => exile(c),
        "suspend" => suspend(c),
        "mastery" => mastery(c),
        _ => panic!("unexpected precast scenario"),
    }
}
