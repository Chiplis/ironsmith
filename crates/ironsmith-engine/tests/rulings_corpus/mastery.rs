//! Resolve competing prices and test turn limits against actual spell history.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, CastingMethod, ChooseSpec, DecisionMaker, Effect, EffectContext,
    LegalAction as Action, ManaCost, ManaSymbol as M, ObjectFilter, PlayerFilter, StackEntry, Step,
    Subtype, Supertype, TotalCost, TriggerQueue, UnifiedObjectSnapshot, compute_legal_actions,
    costs::Cost,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, NumberContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    grant::Grantable,
    object::AttachmentTarget,
    static_abilities::StaticAbilityId as K,
};
const FIELD: Zone = Zone::Battlefield;
fn named(route: &str, name: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn make(t: CardType, n: u32) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Probe")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(n));
    if t == CardType::Creature {
        b = b.power_toughness(PowerToughness::fixed(2, 3));
    }
    if matches!(t, CardType::Instant | CardType::Sorcery) {
        b = b.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    b.build()
}
fn insert(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn lands(g: &mut GameState, n: usize) {
    for _ in 0..n {
        insert(g, &make(CardType::Land, 0), FIELD);
    }
}
fn casts(g: &GameState, p: PlayerId, id: ObjectId) -> Vec<Action> {
    compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .filter(|x| matches!(x,Action::CastSpell{spell_id,..} if *spell_id==id))
        .collect()
}
fn can(g: &GameState, id: ObjectId) -> bool {
    !casts(g, A, id).is_empty()
}
fn activation(g: &GameState, p: PlayerId, id: ObjectId) -> Option<Action> {
    compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|x| matches!(x,Action::ActivateAbility{source,..}if *source==id))
}
struct Choice(bool);
impl DecisionMaker for Choice {
    fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
        self.0 && b.can_accept
    }
    fn decide_number(&mut self, _: &GameState, n: &NumberContext) -> u32 {
        if n.is_x_value { 2.min(n.max) } else { n.min }
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn cast(g: &mut GameState, p: PlayerId, id: ObjectId) -> ObjectId {
    g.turn.priority_player = Some(p);
    let a = casts(g, p, id).into_iter().next().expect("cast offer");
    let stable = g.object(id).unwrap().stable_id;
    act(g, p, a, &mut First).unwrap();
    drain(g);
    let x = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(x).unwrap().zone, Zone::Stack);
    x
}
fn prior(g: &mut GameState, p: PlayerId) -> ObjectId {
    let id = g.create_object_from_definition(&make(CardType::Instant, 0), p, Zone::Hand);
    cast(g, p, id)
}
fn counter(g: &mut GameState, id: ObjectId) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g);
    assert!(!g.stack.iter().any(|e| e.object_id == id && !e.is_ability));
}
fn history(g: &GameState, p: PlayerId) -> u32 {
    g.turn_store.turn_history.spells_cast_by_player(p)
}
fn fresh(g: &mut GameState) {
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
fn extra(g: &mut GameState) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Ability")
        .card_types(vec![CardType::Artifact])
        .with_activated(TotalCost::mana(ManaCost::new()), vec![Effect::gain_life(1)])
        .build();
    let src = insert(g, &d, FIELD);
    let land = insert(g, &make(CardType::Land, 0), Zone::Hand);
    fresh(g);
    assert!(activation(g, A, src).is_some());
    assert!(
        compute_legal_actions(g, A)
            .unwrap()
            .contains(&Action::PlayLand { land_id: land })
    );
}
fn deny(g: &mut GameState, src: ObjectId) {
    let id = insert(g, &make(CardType::Instant, 4), Zone::Exile);
    let depth = g.stack.len();
    ironsmith::execute_effect(
        g,
        &Effect::may_cast_matching_spell_without_paying_mana_cost(
            PlayerFilter::You,
            ObjectFilter::nonland(),
            Zone::Exile,
        ),
        &mut EffectContext::new(src, A, &mut First),
    )
    .unwrap();
    assert_eq!(g.stack.len(), depth);
    assert!(g.exile.contains(&id));
}
fn limits(c: &Case) {
    let mut g = game();
    let fires = c.name == "Fires of Invention";
    let feat = c.name == "Irencrag Feat";
    let cap = if fires { 2 } else { 1 };
    if feat {
        if c.id == 34354 {
            insert(&mut g, &named("rule-of-law", "Rule of Law"), FIELD);
        } else {
            prior(&mut g, A);
            resolve(&mut g);
        }
        let id = insert(&mut g, &c.def, Zone::Hand);
        fund(&mut g, "1rrr");
        let spell = cast(&mut g, A, id);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().mana_pool.red, 7);
        let next = insert(&mut g, &make(CardType::Creature, 1), Zone::Hand);
        fresh(&mut g);
        assert_eq!(can(&g, next), c.id != 34354);
        if c.id != 34354 {
            cast(&mut g, A, next);
            resolve(&mut g);
            fresh(&mut g);
            let third = insert(&mut g, &make(CardType::Instant, 1), Zone::Hand);
            assert!(!can(&g, third));
            deny(&mut g, spell);
            extra(&mut g);
        }
        return;
    }
    if matches!(c.id, 12242 | 23967 | 31040 | 43115 | 55151) {
        if fires {
            prior(&mut g, A);
            resolve(&mut g);
        }
        let id = insert(&mut g, &c.def, Zone::Hand);
        fund(
            &mut g,
            match c.id {
                12242 => "2bb",
                23967 => "3r",
                31040 => "1w",
                43115 => "1wu",
                _ => "2w",
            },
        );
        cast(&mut g, A, id);
        resolve(&mut g);
        let next = insert(&mut g, &make(CardType::Instant, 0), Zone::Hand);
        fresh(&mut g);
        assert_eq!(history(&g, A), cap);
        assert!(!can(&g, next));
    }
    for before in [false, true] {
        let mut g = game();
        let first = insert(&mut g, &make(CardType::Instant, 0), Zone::Hand);
        if before {
            cast(&mut g, A, first);
            resolve(&mut g);
        }
        let src = insert(&mut g, &c.def, FIELD);
        if c.id == 14710 {
            assert!(g.attach_object_to_target(src, AttachmentTarget::Player(A)));
        }
        fresh(&mut g);
        if fires {
            let mut opp = g.clone();
            opp.turn.active_player = B;
            let instant = insert(&mut opp, &make(CardType::Instant, 0), Zone::Hand);
            assert!(!can(&opp, instant));
            deny(&mut opp, src);
        }
        let exempt = match c.name.as_str() {
            "Deafening Silence" => Some(CardType::Creature),
            "Ethersworn Canonist" => Some(CardType::Artifact),
            _ => None,
        };
        if let Some(ty) = exempt {
            for _ in 0..2 {
                let x = insert(&mut g, &make(ty, 0), Zone::Hand);
                cast(&mut g, A, x);
                resolve(&mut g);
            }
        }
        if !before {
            let x = cast(&mut g, A, first);
            if c.id == 21586 {
                let second = insert(&mut g, &make(CardType::Instant, 0), Zone::Hand);
                assert!(!can(&g, second));
            }
            counter(&mut g, x);
        }
        if fires {
            let second = insert(&mut g, &make(CardType::Instant, 0), Zone::Hand);
            cast(&mut g, A, second);
            resolve(&mut g);
        }
        fresh(&mut g);
        let next = insert(&mut g, &make(CardType::Instant, 0), Zone::Hand);
        assert!(!can(&g, next));
        if let Some(ty) = exempt {
            let x = insert(&mut g, &make(ty, 0), Zone::Hand);
            assert!(can(&g, x));
        }
        if fires {
            deny(&mut g, src);
            extra(&mut g);
        }
    }
    if c.id == 23973 {
        let mut g = game();
        insert(&mut g, &c.def, FIELD);
        let d = CardDefinitionBuilder::new(CardId::new(), "Returning")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::new())
            .with_spell_effect(vec![Effect::move_to_zone(
                ChooseSpec::Source,
                Zone::Hand,
                false,
            )])
            .build();
        let x = insert(&mut g, &d, Zone::Hand);
        let stable = g.object(x).unwrap().stable_id;
        for _ in 0..2 {
            let x = g.find_object_by_stable_id(stable).unwrap();
            cast(&mut g, A, x);
            resolve(&mut g);
        }
        fresh(&mut g);
        assert_eq!(history(&g, A), 2);
        assert!(!can(&g, g.find_object_by_stable_id(stable).unwrap()));
    }
}
fn price(c: &Case) {
    let mut g = game();
    let src = insert(&mut g, &c.def, FIELD);
    let rainbow = matches!(c.id,24066..=24069|35345..=35347|38565|38566);
    if c.name == "As Foretold" && !matches!(c.id, 3739 | 3740 | 3743) {
        g.add_counters(src, CounterType::Time, if c.id == 3738 { 3 } else { 5 });
    }
    if c.name == "Fires of Invention" {
        lands(&mut g, 5);
    }
    fresh(&mut g);
    match c.id {
        3738 => {
            let mut d = make(CardType::Creature, 3);
            d.card.mana_cost = Some(ManaCost::from_symbols(vec![
                M::Generic(1),
                M::Blue,
                M::Blue,
            ]));
            d.additional_cost = TotalCost::from_cost(Cost::life(3));
            let x = insert(&mut g, &d, Zone::Hand);
            let y = insert(&mut g, &make(CardType::Creature, 4), Zone::Hand);
            assert!(!can(&g, y));
            let id = cast(&mut g, A, x);
            assert_eq!(g.player(A).unwrap().life, 17);
            assert_eq!(
                UnifiedObjectSnapshot::from_object_id(&g, id)
                    .unwrap()
                    .mana_value(),
                3
            );
        }
        3739 => {
            let x = insert(&mut g, &make(CardType::Instant, 1), Zone::Hand);
            g.add_counters(src, CounterType::Charge, 1);
            assert!(!can(&g, x));
            let mut q = TriggerQueue::new();
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            resolve(&mut g);
            assert_eq!(g.counter_count(src, CounterType::Time), 1);
            assert!(can(&g, x));
            let other = creature(&mut g, "Counter remover", 1, 1);
            g.remove_counters(src, CounterType::Time, 1, Some(other), Some(A))
                .unwrap();
            assert!(!can(&g, x));
        }
        3740 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Unpriced")
                .card_types(vec![CardType::Sorcery])
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let x = insert(&mut g, &d, Zone::Hand);
            let id = cast(&mut g, A, x);
            assert_eq!(
                UnifiedObjectSnapshot::from_object_id(&g, id)
                    .unwrap()
                    .mana_value(),
                0
            );
        }
        3741 | 24067 | 24069 | 35345 => {
            let mut d = make(CardType::Instant, 1);
            d.card.mana_cost = Some(ManaCost::from_symbols(if rainbow {
                vec![M::X, M::Generic(7)]
            } else {
                vec![M::X, M::Blue, M::Blue]
            }));
            let x = insert(&mut g, &d, Zone::Hand);
            if rainbow {
                fund(&mut g, "wubrg");
            } else {
                fund(&mut g, "2");
            }
            // Try a small nonzero X if the engine allows it. Avoid
            // SelectFirst's unbounded-number sentinel.
            let offer = casts(&g, A, x)
                .into_iter()
                .next()
                .expect("alternative price");
            act(&mut g, A, offer, &mut Choice(true)).unwrap();
            assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
            assert_eq!(
                g.player(A).unwrap().mana_pool.total(),
                if rainbow { 0 } else { 2 }
            );
        }
        3742 => {
            let src2 = insert(&mut g, &c.def, FIELD);
            g.add_counters(src2, CounterType::Time, 1);
            for n in [4, 1] {
                let x = insert(&mut g, &make(CardType::Instant, n), Zone::Hand);
                cast(&mut g, A, x);
                resolve(&mut g);
            }
            let x = insert(&mut g, &make(CardType::Instant, 1), Zone::Hand);
            assert!(!can(&g, x));
        }
        3743 => {
            let faces =
                subject(&json!({"route":"breaking-entering","faces":["Breaking","Entering"]}));
            for f in &faces {
                g.register_linked_face_definition(f);
            }
            let x = insert(&mut g, &faces[0], Zone::Hand);
            g.add_counters(src, CounterType::Time, 2);
            let has = |g: &GameState, right| {
                casts(g,A,x).into_iter().any(|a|matches!(a,Action::CastSpell{casting_method,..}if matches!(casting_method.origin_method(),CastingMethod::SplitOtherHalf|CastingMethod::SplitOtherHalfPlayFrom{..})==right))
            };
            assert!(has(&g, false));
            assert!(!has(&g, true));
            g.add_counters(src, CounterType::Time, 4);
            assert!(has(&g, true));
        }
        24068 | 35346 | 38566 => {
            let x = insert(&mut g, &make(CardType::Instant, 8), Zone::Hand);
            fund(&mut g, "ggggg");
            assert!(!can(&g, x));
            let orrery = insert(
                &mut g,
                &named("chromatic-orrery", "Chromatic Orrery"),
                FIELD,
            );
            // Disable the competing payment route. Only the five green
            // mana already in the pool can pay the alternative cost.
            g.tap(orrery);
            fresh(&mut g);
            let id = cast(&mut g, A, x);
            assert_eq!(g.object(id).unwrap().mana_spent_to_cast.green, 5);
        }
        15451 => {
            let x = insert(&mut g, &make(CardType::Creature, 6), Zone::Hand);
            assert!(can(&g, x));
            g.turn.active_player = B;
            assert!(!can(&g, x));
            let y = insert(&mut g, &make(CardType::Instant, 6), Zone::Hand);
            assert!(can(&g, y));
        }
        23974 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Racer")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 3))
                .mana_cost(ManaCost::from_generic(3))
                .blitz(ManaCost::from_generic(2))
                .build();
            let id = insert(&mut g, &d, Zone::Hand);
            for (n, a) in [(0, 0), (2, 1), (3, 2)] {
                let mut t = g.clone();
                t.player_mut(A).unwrap().mana_pool.colorless = n;
                let offers = casts(&t, A, id);
                assert!(offers.len() > a);
                let choice=offers.into_iter().find(|x|matches!(x,Action::CastSpell{casting_method,..}if match n{0=>true,2=>matches!(casting_method,CastingMethod::Alternative(_)),_=>matches!(casting_method,CastingMethod::Normal)})).unwrap();
                act(&mut t, A, choice, &mut First).unwrap();
                assert_eq!(t.player(A).unwrap().mana_pool.total(), 0);
            }
        }
        _ => {
            let flash = CardDefinitionBuilder::new(CardId::new(), "Flashback")
                .card_types(vec![CardType::Sorcery])
                .mana_cost(ManaCost::from_generic(1))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .flashback(ManaCost::from_generic(6))
                .build();
            let grave = insert(&mut g, &flash, Zone::Graveyard);
            if rainbow {
                fund(&mut g, "wubrg");
            }
            assert!(!can(&g, grave));
            let mut t = g.clone();
            fund(&mut t, if rainbow { "1" } else { "6" });
            assert!(can(&t, grave));
            let mut d = CardDefinitionBuilder::new(CardId::new(), "Kicker")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(3, 3))
                .mana_cost(ManaCost::from_generic(if rainbow { 8 } else { 4 }))
                .kicker(TotalCost::from_cost(Cost::life(2)))
                .build();
            d.additional_cost = TotalCost::from_cost(Cost::life(3));
            let x = insert(&mut g, &d, Zone::Hand);
            g.player_mut(A).unwrap().life = 2;
            assert!(!can(&g, x));
            g.player_mut(A).unwrap().life = 20;
            cast(&mut g, A, x);
            assert!(g.stack[0].optional_costs_paid.was_kicked());
            assert_eq!(g.player(A).unwrap().life, 15);
        }
    }
}
fn once(c: &Case) {
    let mut g = game();
    if c.id == 59735 {
        let x = insert(&mut g, &c.def, Zone::Hand);
        for symbol in [M::White, M::Blue, M::Red] {
            let mut d = make(CardType::Creature, 1);
            d.card.mana_cost = Some(ManaCost::from_symbols(vec![symbol]));
            insert(&mut g, &d, FIELD);
        }
        let ids = g.battlefield.clone();
        insert(&mut g, &body_land(), Zone::Library);
        assert!(activation(&g, A, x).is_none());
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        let a = activation(&g, A, x).unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        assert!(g.is_tapped(ids[0]) && g.is_tapped(ids[1]) && !g.is_tapped(ids[2]));
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 2);
        g.untap(ids[0]);
        g.untap(ids[1]);
        assert!(activation(&g, A, x).is_none());
        return;
    }
    let src = insert(&mut g, &c.def, FIELD);
    if matches!(c.id, 3982 | 46857) {
        let lib = c.id == 3982;
        let z = if lib { Zone::Library } else { Zone::Hand };
        let cost = if lib { 0 } else { 4 };
        for duplicate in [true, false] {
            let mut t = g.clone();
            for _ in 0..3 {
                insert(&mut t, &make(CardType::Creature, cost), z);
            }
            let top = |g: &GameState| {
                if lib {
                    *g.player(A).unwrap().library.last().unwrap()
                } else {
                    g.player(A).unwrap().hand[0]
                }
            };
            let x = top(&t);
            cast(&mut t, A, x);
            resolve(&mut t);
            fresh(&mut t);
            assert!(!can(&t, top(&t)));
            if duplicate {
                insert(&mut t, &c.def, FIELD);
            } else {
                let x = t.move_object_by_effect(src, Zone::Exile).unwrap();
                t.move_object_by_effect(x, FIELD).unwrap();
            }
            fresh(&mut t);
            let y = top(&t);
            cast(&mut t, A, y);
            resolve(&mut t);
            fresh(&mut t);
            assert!(!can(&t, top(&t)));
        }
        return;
    }
    lands(&mut g, 2);
    g.create_object_from_definition(&body_land(), B, FIELD);
    g.remove_summoning_sickness(src);
    let a = activation(&g, A, src).unwrap();
    act(&mut g, A, a, &mut First).unwrap();
    resolve(&mut g);
    g.untap(src);
    assert!(activation(&g, A, src).is_none());
    if c.id == 11383 {
        let y = insert(&mut g, &c.def, FIELD);
        assert!(activation(&g, A, y).is_some());
    } else {
        g.set_current_controller(src, B).unwrap();
        g.remove_summoning_sickness(src);
        g.untap(src);
        g.turn.priority_player = Some(B);
        assert!(activation(&g, B, src).is_none());
    }
}
fn body_land() -> CardDefinition {
    make(CardType::Land, 0)
}
fn flash(c: &Case) {
    let mut g = game();
    let eq = insert(&mut g, &named("skullclamp", "Skullclamp"), FIELD);
    creature(&mut g, "Bearer", 2, 3);
    fund(&mut g, "1");
    assert!(activation(&g, A, eq).is_some());
    g.turn.active_player = B;
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let t = if matches!(c.id, 25821 | 38611 | 59625) {
        CardType::Artifact
    } else {
        CardType::Sorcery
    };
    let probe = insert(&mut g, &make(t, 0), Zone::Hand);
    assert!(!can(&g, probe));
    if matches!(c.id, 7965 | 12572) {
        insert(&mut g, &body_land(), Zone::Library);
        let id = insert(&mut g, &c.def, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A));
        resolve(&mut g);
    } else {
        insert(
            &mut g,
            if c.id == 30468 {
                c.faces.last().unwrap()
            } else {
                &c.def
            },
            FIELD,
        );
    }
    fresh(&mut g);
    assert!(can(&g, probe));
    assert!(activation(&g, A, eq).is_none());
}
fn zone(c: &Case) {
    let mut g = game();
    let grant = g.new_object_id();
    let d = if matches!(c.id, 1517 | 31978 | 72041) {
        CardDefinitionBuilder::new(CardId::new(), "Returned")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::from_generic(2))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .flashback(ManaCost::new())
            .build()
    } else {
        g.effect_store
            .grant_registry
            .grant_to_filter_until_end_of_turn(
                ObjectFilter::default().with_type(CardType::Creature),
                Zone::Graveyard,
                A,
                Grantable::play_from(),
                grant,
                g.turn.turn_number,
            );
        fund(&mut g, "g");
        CardDefinitionBuilder::new(CardId::new(), "Dragon")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Dragon])
            .power_toughness(PowerToughness::fixed(2, 2))
            .mana_cost(ManaCost::from_symbols(vec![M::Green]))
            .build()
    };
    let id = insert(&mut g, &d, Zone::Graveyard);
    assert!(can(&g, id));
    g.turn.active_player = B;
    assert!(!can(&g, id));
    let src = insert(&mut g, &c.def, FIELD);
    if matches!(c.id, 1517 | 75406) {
        let fx = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(a) if !a.is_mana_ability() => Some(a.effects.clone()),
                _ => None,
            })
            .unwrap();
        g.push_to_stack(StackEntry::ability(src, A, fx));
        resolve(&mut g);
    }
    fresh(&mut g);
    cast(&mut g, A, id);
}
fn timing(c: &Case) {
    let mut g = game();
    let id = insert(&mut g, &make(CardType::Creature, 2), Zone::Hand);
    fund(&mut g, "2");
    if c.id == 1885 {
        insert(&mut g, &c.def, FIELD);
        fresh(&mut g);
        assert!(casts(&g, A, id).len() >= 2);
        g.turn.active_player = B;
        let offers = casts(&g, A, id);
        assert!(!offers.is_empty());
        for offer in offers {
            let mut trial = g.clone();
            let method = format!("{offer:?}");
            act(&mut trial, A, offer, &mut First).unwrap();
            assert_eq!(trial.stack.len(), 1);
            assert_eq!(
                trial.player(A).unwrap().mana_pool.total(),
                2,
                "Aluren offered a paid off-turn cast via {method}"
            );
        }
        return;
    }
    if c.id == 68524 {
        let card = insert(&mut g, &c.def, Zone::Hand);
        fund(&mut g, "1u");
        assert!(can(&g, card));
        g.turn.active_player = B;
        assert!(!can(&g, card));
        g.turn.active_player = A;
    }
    let instant = insert(&mut g, &make(CardType::Instant, 0), Zone::Hand);
    let skill = CardDefinitionBuilder::new(CardId::new(), "Ability")
        .card_types(vec![CardType::Artifact])
        .with_activated(TotalCost::mana(ManaCost::new()), vec![Effect::gain_life(1)])
        .build();
    let src = insert(&mut g, &skill, FIELD);
    let enemy = g.create_object_from_definition(&c.def, B, FIELD);
    if matches!(c.id, 68522..=68526) {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        fresh(&mut g);
        assert!(!g.current_has_static_ability_id(id, K::Flash));
        let mut t = g.clone();
        let obj = cast(&mut t, A, id);
        let stable = t.object(obj).unwrap().stable_id;
        t.move_object_by_effect(enemy, Zone::Exile).unwrap();
        resolve(&mut t);
        assert_eq!(
            t.object(t.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            FIELD
        );
    }
    insert(&mut g, &named("vedalken-orrery", "Vedalken Orrery"), FIELD);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    fresh(&mut g);
    assert!(can(&g, id) && can(&g, instant));
    if matches!(c.id, 65660 | 65661 | 65676) {
        let mut t = g.clone();
        let x = t.new_object_id();
        t.push_to_stack(StackEntry::ability(x, B, vec![Effect::gain_life(1)]));
        assert!(!can(&t, id) && !can(&t, instant));
    }
    if matches!(c.id, 5380 | 65660 | 65661 | 65676) {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        fresh(&mut g);
        assert!(!can(&g, id) && !can(&g, instant));
    }
    if c.id != 5380 {
        g.turn.active_player = B;
        fresh(&mut g);
        assert!(!can(&g, id) && !can(&g, instant));
    }
    let a = activation(&g, A, src).unwrap();
    act(&mut g, A, a, &mut First).unwrap();
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().life, 21);
}
fn triggers(g: &GameState, depth: usize, src: ObjectId) -> usize {
    g.stack
        .iter()
        .skip(depth)
        .filter(|e| e.is_ability && e.object_id == src)
        .count()
}
fn first(c: &Case) {
    let p = if matches!(c.id, 21373 | 67375) { B } else { A };
    let turns: &[PlayerId] = match c.id {
        3373 | 18543 | 42727 | 62775 | 74561 => &[B],
        47726 | 52095 | 72907 => &[A, B],
        _ => &[A],
    };
    for &turn in turns {
        for n in 0..=2 {
            let mut g = game();
            g.turn.active_player = turn;
            creature(&mut g, "Target", 2, 2);
            for _ in 0..n {
                prior(&mut g, p);
                resolve(&mut g);
            }
            let src = insert(&mut g, &c.def, FIELD);
            fresh(&mut g);
            prior(&mut g, p);
            let yes = match c.id {
                3044 | 26310 => n >= 1,
                43412 => n == 1,
                _ => n == 0,
            };
            assert_eq!(
                triggers(&g, 0, src),
                usize::from(yes),
                "after {n} previous casts"
            );
        }
    }
}
fn second(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    if c.id == 43420 {
        let x = prior(&mut g, B);
        counter(&mut g, x);
        let src = insert(&mut g, &c.def, FIELD);
        prior(&mut g, B);
        assert_eq!(triggers(&g, 0, src), 1);
        return;
    }
    let src = insert(&mut g, &c.def, FIELD);
    fresh(&mut g);
    for i in 1..=4 {
        for p in [B, PlayerId(2)] {
            let depth = g.stack.len();
            prior(&mut g, p);
            let yes = if c.id == 35324 {
                i == 1 && p == B
            } else {
                i == 2
            };
            assert_eq!(
                triggers(&g, depth, src),
                usize::from(yes),
                "player {p:?} cast {i}"
            );
        }
    }
}
fn choose_two(g: &mut GameState, id: ObjectId) {
    let a = casts(g, A, id).into_iter().next().expect("can cast X");
    act(g, A, a, &mut Choice(true)).unwrap();
    drain(g);
    assert_eq!(g.stack[0].x_value, Some(2));
}
fn cost(c: &Case) {
    let mut g = game();
    if matches!(c.id, 12740 | 15158) {
        let sphere = c.id == 15158;
        if sphere {
            for _ in 0..2 {
                prior(&mut g, A);
                resolve(&mut g);
            }
        }
        let id = insert(&mut g, &c.def, Zone::Hand);
        fund(&mut g, if sphere { "2" } else { "6" });
        cast(&mut g, A, id);
        while !g.stack.is_empty() {
            resolve(&mut g);
        }
        assert!(
            g.battlefield
                .iter()
                .any(|x| g.object(*x).unwrap().name == c.name)
        );
        fresh(&mut g);
        let y = insert(
            &mut g,
            &make(
                if sphere {
                    CardType::Instant
                } else {
                    CardType::Creature
                },
                if sphere { 0 } else { 3 },
            ),
            Zone::Hand,
        );
        if sphere {
            assert_eq!(history(&g, A), 3);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        fund(&mut g, "2");
        let discounted = can(&g, y);
        fund(&mut g, "1");
        cast(&mut g, A, y);
        assert!(
            !discounted,
            "two mana wrongly offered for fourth spell, actual mana remaining after casting with three: {}",
            g.player(A).unwrap().mana_pool.total()
        );
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        return;
    }
    if c.id == 15160 {
        for _ in 0..2 {
            prior(&mut g, A);
            resolve(&mut g);
        }
        insert(&mut g, &c.def, FIELD);
        insert(
            &mut g,
            &named("helm-of-awakening", "Helm of Awakening"),
            FIELD,
        );
        let d = CardDefinitionBuilder::new(CardId::new(), "Flashback")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_generic(1))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .flashback(ManaCost::from_generic(2))
            .build();
        let id = insert(&mut g, &d, Zone::Graveyard);
        fresh(&mut g);
        fund(&mut g, "2");
        assert!(!can(&g, id));
        fund(&mut g, "1");
        let x = cast(&mut g, A, id);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        assert_eq!(
            UnifiedObjectSnapshot::from_object_id(&g, x)
                .unwrap()
                .mana_value(),
            1
        );
        return;
    }
    insert(&mut g, &c.def, FIELD);
    if matches!(c.id, 20117 | 20118) {
        for _ in 0..2 {
            let x = insert(&mut g, &body_land(), FIELD);
            g.add_counters(x, CounterType::Flood, 1);
        }
        let mut d = make(CardType::Instant, 3);
        if c.id == 20118 {
            d.card.mana_cost = Some(ManaCost::from_symbols(vec![M::Generic(2), M::Blue]));
        }
        let id = insert(&mut g, &d, Zone::Hand);
        fresh(&mut g);
        assert!(!can(&g, id));
        fund(&mut g, "1");
        cast(&mut g, A, id);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        let other = insert(&mut g, &make(CardType::Instant, 2), Zone::Hand);
        assert!(!can(&g, other));
        return;
    }
    if matches!(c.id, 12746 | 51415) {
        let x = insert(&mut g, &make(CardType::Sorcery, 0), Zone::Hand);
        cast(&mut g, A, x);
        resolve(&mut g);
    }
    if c.id == 12744 {
        insert(&mut g, &c.def, FIELD);
    }
    fresh(&mut g);
    let mut d = make(CardType::Creature, if c.id == 12744 { 5 } else { 3 });
    if matches!(c.id, 12742 | 51409) {
        d.card.mana_cost = Some(ManaCost::from_symbols(vec![M::X, M::Green]));
        let id = insert(&mut g, &d, Zone::Hand);
        fund(&mut g, "g");
        choose_two(&mut g, id);
    } else {
        if c.id == 12741 {
            d.card.mana_cost = Some(ManaCost::from_symbols(vec![M::Generic(2), M::Green]));
        }
        let id = insert(&mut g, &d, Zone::Hand);
        assert!(!can(&g, id));
        fund(&mut g, if c.id == 12741 { "wug" } else { "1" });
        let x = cast(&mut g, A, id);
        assert_eq!(g.object(x).unwrap().mana_spent_to_cast.total(), 1);
    }
    resolve(&mut g);
    fresh(&mut g);
    let next = insert(&mut g, &make(CardType::Creature, 3), Zone::Hand);
    assert!(!can(&g, next));
}
fn prior_required(c: &Case) {
    let mut g = game();
    if c.id == 40616 {
        insert(&mut g, &c.def, FIELD);
        fresh(&mut g);
        fund(&mut g, "rrg");
        for (symbol, yes) in [(M::Red, true), (M::Red, false), (M::Green, true)] {
            let mut d = make(CardType::Instant, 1);
            d.card.mana_cost = Some(ManaCost::from_symbols(vec![symbol]));
            let x = insert(&mut g, &d, Zone::Hand);
            assert_eq!(can(&g, x), yes);
            if yes {
                cast(&mut g, A, x);
                resolve(&mut g);
                fresh(&mut g);
            }
        }
        return;
    }
    insert(&mut g, &named("vedalken-orrery", "Vedalken Orrery"), FIELD);
    fresh(&mut g);
    fund(&mut g, "2u");
    let x = insert(&mut g, &c.def, Zone::Hand);
    assert!(!can(&g, x));
    let y = prior(&mut g, A);
    assert!(can(&g, x));
    counter(&mut g, y);
    cast(&mut g, A, x);
}
fn legendary(cost: ManaCost) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Legend")
        .card_types(vec![CardType::Creature])
        .supertypes(vec![Supertype::Legendary])
        .mana_cost(cost)
        .power_toughness(PowerToughness::fixed(2, 3))
        .build()
}
fn unify(c: &Case) {
    let mut g = game();
    let src = insert(&mut g, &c.def, FIELD);
    let wanted = if c.id != 35353 {
        let x = insert(&mut g, &legendary(ManaCost::from_generic(3)), Zone::Library);
        Some(g.object(x).unwrap().stable_id)
    } else {
        None
    };
    insert(&mut g, &legendary(ManaCost::from_generic(4)), Zone::Library);
    insert(&mut g, &make(CardType::Creature, 1), Zone::Library);
    let mut d = legendary(ManaCost::from_generic(4));
    if c.id == 35355 {
        d.card.mana_cost = Some(ManaCost::from_symbols(vec![M::Generic(2), M::X]));
        d.additional_cost = TotalCost::mana(ManaCost::from_generic(1));
        fund(&mut g, "5");
    } else {
        fund(&mut g, "4");
    }
    let id = insert(&mut g, &d, Zone::Hand);
    fresh(&mut g);
    let orig = if c.id == 35355 {
        choose_two(&mut g, id);
        g.stack[0].object_id
    } else {
        cast(&mut g, A, id)
    };
    assert_eq!(triggers(&g, 0, src), 1);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    if c.id == 35348 {
        counter(&mut g, orig);
    }
    let accept = matches!(c.id, 35348 | 35355);
    resolve_stack_entry_with(&mut g, &mut Choice(accept))
        .unwrap()
        .expect_complete();
    assert_eq!(g.player(A).unwrap().library.len(), 2);
    if let Some(key) = wanted {
        let result = g.find_object_by_stable_id(key).unwrap();
        if accept {
            assert_eq!(g.stack.last().unwrap().object_id, result);
            resolve(&mut g);
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                FIELD
            );
        } else {
            assert!(g.exile.contains(&result));
            resolve(&mut g);
            fund(&mut g, "3");
            fresh(&mut g);
            assert!(!can(&g, result));
        }
    } else {
        assert!(g.exile.is_empty());
    }
    if c.id == 35348 {
        assert!(g.stack.is_empty());
    } else if matches!(c.id, 35353 | 35355) {
        assert_eq!(g.stack[0].object_id, orig);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "price" => price(c),
        "limits" => limits(c),
        "flash" => flash(c),
        "zone" => zone(c),
        "timing" => timing(c),
        "first" => first(c),
        "second" => second(c),
        "cost" => cost(c),
        "prior" => prior_required(c),
        "once" => once(c),
        "unify" => unify(c),
        _ => panic!("unexpected mastery scenario"),
    }
}
