//! Observe ordinary triggered and activated abilities before and after resolution,
//! with immediate mana abilities and short payment plans as controls.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, Effect, LegalAction, ManaCost,
    ManaSymbol::*,
    StackEntry, StaticAbility, Step, Subtype, Target, TriggerEvent, TriggerQueue,
    ability::ActivatedAbilityRuntimeExt,
    apply_attacker_declarations, check_triggers, compute_legal_actions,
    costs::PaymentReason,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, NumberContext, SelectOptionsContext, TargetsContext},
    events::{BeginningOfPrecombatMainPhaseEvent, BeginningOfUpkeepEvent},
    game_loop::{
        add_lore_counters_and_check_chapters, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    mana_payment::{
        ManaPaymentExecution, ManaPaymentRequest, execute_mana_payment_plan,
        plan_first_mana_payment,
    },
    special_actions::perform_activate_mana_ability,
};
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn sample(t: CardType, sub: Option<Subtype>, n: u32) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Payment")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(n));
    if let Some(s) = sub {
        d = d.subtypes(vec![s]);
    }
    if t == Creature {
        d = d.power_toughness(PowerToughness::fixed(2, 3));
    }
    if t == Instant {
        d = d.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    d.build()
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn pool(g: &GameState) -> u32 {
    g.player(A).unwrap().mana_pool.total()
}
fn action(g: &GameState, s: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==s))
}
fn respond(g: &GameState) {
    let mut h = g.clone();
    h.turn.priority_player = Some(B);
    let instant = sample(Instant, None, 0);
    let reply = h.create_object_from_definition(&instant, B, Zone::Hand);
    assert!(
        compute_legal_actions(&h, B)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==reply))
    );
}
struct Choose(usize);
impl DecisionMaker for Choose {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        match self.0 {
            50039 | 50040 | 10795 | 66533 => vec![],
            50041 | 9889 => vec![Target::Player(B)],
            _ => First.decide_targets(g, c),
        }
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        1u32.clamp(c.min, c.max)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.0 == 14475 && c.options.len() == 2 {
            return vec![c.options[1].index];
        }
        First.decide_options(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
fn enqueue(g: &mut GameState, s: ObjectId, mut q: TriggerQueue, c: &Case) {
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Choose(c.id)).unwrap();
}
fn check(g: &mut GameState, s: ObjectId, n: u32) {
    let top = g.stack.last().expect("normal priority window");
    assert!(top.is_ability);
    assert_eq!(top.object_id, s);
    assert_eq!(pool(g), 0);
    respond(g);
    resolve(g);
    assert_eq!(pool(g), n);
}
fn step(c: &Case) {
    let g = &mut game();
    let s = put(g, if c.id == 66100 { &c.faces[1] } else { &c.def });
    let mut q = TriggerQueue::new();
    let n = match c.id {
        3588 | 66533 | 66594 | 66100 => {
            let chapter = match c.id {
                3588 => 2,
                66100 => 4,
                _ => 3,
            };
            creature(g, "Friend", 1, 2);
            add_lore_counters_and_check_chapters(g, s, chapter, &mut q).unwrap();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            q.entries.retain(|t| {
                t.ability
                    .trigger
                    .saga_chapters()
                    .is_some_and(|v| v.contains(&chapter))
            });
            match c.id {
                3588 => 1,
                66533 => 2,
                66100 => 10,
                _ => 2,
            }
        }
        _ => {
            let n = match c.id {
                9889 => {
                    g.create_object_from_definition(
                        &sample(Land, Some(Subtype::Island), 0),
                        B,
                        Zone::Battlefield,
                    );
                    1
                }
                34942 => 1,
                36050 => {
                    // Karn counts itself. A second artifact arrives in response.
                    assert!(g.current_has_card_type(s, Artifact));
                    2
                }
                43863 => {
                    put(g, &sample(Creature, Some(Subtype::Raccoon), 1));
                    2
                }
                46711 => {
                    let d = CardDefinitionBuilder::new(CardId::new(), "Colored")
                        .card_types(vec![Instant])
                        .mana_cost(ManaCost::from_symbols(vec![Red, Red, Red]))
                        .build();
                    g.create_object_from_definition(&d, A, Zone::Library);
                    3
                }
                _ => unreachable!(),
            };
            let event = if c.id == 36050 {
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Upkeep);
                TriggerEvent::new_with_provenance(
                    BeginningOfUpkeepEvent::new(A),
                    Default::default(),
                )
            } else {
                TriggerEvent::new_with_provenance(
                    BeginningOfPrecombatMainPhaseEvent::new(A),
                    Default::default(),
                )
            };
            q.entries.extend(check_triggers(g, &event));
            n
        }
    };
    enqueue(g, s, q, c);
    if c.id == 36050 {
        put(g, &sample(Artifact, None, 1));
    }
    if c.id == 66594 {
        for _ in 0..2 {
            put(g, &sample(Creature, Some(Subtype::Berserker), 1));
        }
    }
    check(g, s, n);
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let list = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations(g, &mut combat, &mut q, &list).unwrap();
    g.combat = Some(combat);
    q
}
fn real_cast(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Hand);
    let a = action(g, x).expect("affordable spell");
    act(g, A, a, &mut First).unwrap();
    g.stack[0].object_id
}
fn event(c: &Case) {
    let g = &mut game();
    if matches!(c.id, 12065 | 24122 | 34367 | 40926 | 14475) {
        if c.id == 24122 {
            let id = g.new_object_id();
            g.push_to_stack(StackEntry::ability(id, B, vec![Effect::lose_life(1)]));
            resolve(g);
        }
        if c.id == 40926 {
            let a = creature(g, "Raid", 1, 1);
            attack(g, &[a]);
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
        }
        for pip in c.def.card.mana_cost.as_ref().unwrap().pips() {
            let pool = &mut g.player_mut(A).unwrap().mana_pool;
            match pip[0] {
                Generic(n) => pool.add(Colorless, n as u32),
                s => pool.add(s, 1),
            }
        }
        let spell = real_cast(g, &c.def);
        let key = g.object(spell).unwrap().stable_id;
        resolve(g);
        let s = g.find_object_by_stable_id(key).unwrap();
        enqueue(g, s, TriggerQueue::new(), c);
        check(
            g,
            s,
            match c.id {
                24122 | 14475 => 2,
                34367 => 5,
                _ => 3,
            },
        );
        return;
    }
    if c.id == 18234 {
        let a = creature(g, "Attacker", 2, 3);
        attack(g, &[a]);
        fund(g, "2r");
        real_cast(g, &c.def);
        assert_eq!(pool(g), 0);
        respond(g);
        resolve(g);
        assert_eq!(pool(g), 1);
        return;
    }
    let s = put(g, &c.def);
    let mut q = TriggerQueue::new();
    let n = match c.id {
        6143 => {
            let ev = g.add_counters(s, CounterType::PlusOnePlusOne, 1).unwrap();
            q.entries.extend(check_triggers(g, &ev));
            1
        }
        10216 => {
            g.move_object_by_effect(s, Zone::Graveyard).unwrap();
            3
        }
        40607 => {
            let d = sample(Creature, Some(Subtype::Bear), 1);
            let x = g.create_object_from_definition(&d, A, Zone::Hand);
            g.move_object_by_effect(x, Zone::Battlefield).unwrap();
            2
        }
        37117 | 51097 | 51426 => {
            let x = creature(g, "Also attacks", 3, 4);
            q = attack(g, &[s, x]);
            enqueue(g, s, q, c);
            g.move_object_by_effect(x, Zone::Exile).unwrap();
            let n = match c.id {
                37117 => g.current_power(s).unwrap() as u32,
                51097 => 1,
                _ => 2,
            };
            check(g, s, n);
            return;
        }
        _ => {
            let n = if c.id == 43298 { 5 } else { 1 };
            g.player_mut(A).unwrap().mana_pool.add(Colorless, n);
            real_cast(g, &sample(Instant, None, n));
            if g.stack.len() == 1 {
                enqueue(g, s, q, c);
            }
            let expected = match c.id {
                43298 => g.current_power(s).unwrap() as u32 + 1,
                54601 => 2,
                _ => 1,
            };
            check(g, s, expected);
            assert_eq!(g.stack.len(), 1);
            return;
        }
    };
    enqueue(g, s, q, c);
    if c.id == 40607 {
        put(g, &sample(Creature, Some(Subtype::Bear), 1));
    }
    check(g, s, n);
}
fn ordinary(g: &mut GameState, s: ObjectId, k: usize, dm: &mut impl DecisionMaker) {
    let a = compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
        .nth(k)
        .expect("priority activation");
    act(g, A, a, dm).unwrap();
}
fn mana(g: &mut GameState, s: ObjectId) {
    let i = g
        .current_abilities(s)
        .unwrap()
        .iter()
        .position(
            |a| matches!(&a.kind,AbilityKind::Activated(p) if p.is_runtime_mana_ability(g,s,A)),
        )
        .unwrap();
    perform_activate_mana_ability(g, A, s, i, &mut First).unwrap();
    assert!(g.stack.is_empty());
}
fn active(c: &Case) {
    let g = &mut game();
    let s = put(g, &c.def);
    g.remove_summoning_sickness(s);
    for _ in 0..4 {
        g.create_object_from_definition(&sample(Instant, None, 1), A, Zone::Library);
    }
    match c.id {
        50044 => {
            let elf = sample(Creature, Some(Subtype::Elf), 2);
            put(g, &elf);
            g.create_object_from_definition(&elf, B, Zone::Battlefield);
            creature(g, "Other", 2, 2);
            mana(g, s);
            assert_eq!(pool(g), 3);
        }
        22259 => {
            assert!(
                !compute_legal_actions(g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==s))
            );
            let x = g.create_object_from_definition(
                &sample(Creature, Some(Subtype::Eldrazi), 3),
                A,
                Zone::Hand,
            );
            assert!(action(g, x).is_none());
            fund(g, "1");
            assert!(action(g, x).is_some());
        }
        9566 | 37625 => {
            let land = put(g, &sample(Land, None, 0));
            let n = if c.id == 37625 { 2 } else { 1 };
            for _ in 0..7 {
                g.create_object_from_definition(&sample(Instant, None, 1), A, Zone::Graveyard);
            }
            for index in 0..n {
                g.untap(s);
                g.tap(land);
                if c.id == 9566 {
                    fund(g, "1");
                }
                struct Pick(ObjectId);
                impl DecisionMaker for Pick {
                    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                        vec![Target::Object(self.0)]
                    }
                    fn decide_number(&mut self, _: &GameState, _: &NumberContext) -> u32 {
                        1
                    }
                }
                ordinary(g, s, index, &mut Pick(land));
                assert!(g.is_tapped(land));
                check(g, s, 0);
                assert!(!g.is_tapped(land));
            }
        }
        50039 | 50040 | 50041 => {
            creature(g, "A", 1, 1);
            creature(g, "B", 1, 1);
            ordinary(g, s, 0, &mut Choose(c.id));
            assert_eq!(g.stack[0].targets.len(), usize::from(c.id == 50041));
            check(g, s, 2);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(
                g.player(B).unwrap().life,
                if c.id == 50041 { 18 } else { 20 }
            );
        }
        74636 => {
            let walker = put(
                g,
                &CardDefinitionBuilder::new(CardId::new(), "Walker")
                    .card_types(vec![Planeswalker])
                    .loyalty(3)
                    .build(),
            );
            g.refresh_continuous_state().unwrap();
            ordinary(g, walker, 0, &mut First);
            check(g, walker, 1);
        }
        61035 => {
            for i in 1..=3 {
                fund(g, "r");
                ordinary(g, s, 0, &mut First);
                check(g, s, if i == 3 { 4 } else { 0 });
            }
        }
        75612 => {
            ordinary(g, s, 0, &mut First);
            assert_eq!(g.stack[0].targets, vec![Target::Player(B)]);
            check(g, s, 4);
            assert_eq!(g.current_controller(s), Some(B));
        }
        _ => {
            ordinary(g, s, 0, &mut Choose(c.id));
            if c.id == 10795 {
                assert!(g.stack[0].targets.is_empty());
            }
            check(g, s, if c.id == 10795 { 1 } else { 3 });
        }
    }
}
fn react(c: &Case) {
    let g = &mut game();
    let src = put(
        g,
        &CardDefinitionBuilder::new(CardId::new(), "Artifact")
            .card_types(vec![Artifact])
            .taps_for(Blue)
            .with_activated(
                ironsmith::TotalCost::mana(ManaCost::from_generic(1)),
                vec![Effect::gain_life(2)],
            )
            .build(),
    );
    mana(g, src);
    assert_eq!(pool(g), 1);
    let d = if c.id == 20330 { &c.faces[1] } else { &c.def };
    let counter = g.create_object_from_definition(d, B, Zone::Hand);
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let p = &mut g.player_mut(B).unwrap().mana_pool;
        match pip[0] {
            Generic(n) => p.add(Colorless, n as u32),
            s => p.add(s, 1),
        }
    }
    let can = |g: &GameState| {
        compute_legal_actions(g, B)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==counter))
    };
    g.turn.priority_player = Some(B);
    if c.id != 27193 {
        assert!(!can(g));
    }
    g.turn.priority_player = Some(A);
    ordinary(g, src, 0, &mut First);
    assert_eq!(g.stack.len(), 1);
    g.turn.priority_player = Some(B);
    assert!(can(g));
    let a = compute_legal_actions(g, B)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==counter))
        .unwrap();
    act(g, B, a, &mut First).unwrap();
    resolve(g);
    assert!(g.stack.is_empty());
    assert_eq!(g.player(A).unwrap().life, 20);
}
fn pay(g: &mut GameState, r: &ManaPaymentRequest) {
    let plan = plan_first_mana_payment(g, r).unwrap();
    assert_eq!(
        execute_mana_payment_plan(g, r, &plan, &mut First).unwrap(),
        ManaPaymentExecution::Paid
    );
}
fn tap_cost(c: &Case) {
    let g = &mut game();
    if c.id == 30408 {
        let s = put(g, &c.def);
        let available = |g: &GameState| {
            compute_legal_actions(g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
        };
        for sacrifice in [false, true] {
            let mut h = g.clone();
            let d = if sacrifice {
                named("wild-cantor", "Wild Cantor")
            } else {
                CardDefinitionBuilder::new(CardId::new(), "Druid")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .taps_for(Colorless)
                    .build()
            };
            let x = put(&mut h, &d);
            h.remove_summoning_sickness(x);
            fund(&mut h, "2");
            mana(&mut h, x);
            assert!(!available(&h));
            let helper = creature(&mut h, "Fresh", 1, 1);
            ordinary(&mut h, s, 0, &mut First);
            assert!(h.is_tapped(helper));
            assert_eq!(pool(&h), 0);
        }
        return;
    }
    let (s, price, reason) = match c.id {
        67585 => {
            let d = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Static(a) => a.ward_cost()?.mana_cost().cloned(),
                    _ => None,
                })
                .unwrap();
            (
                g.create_object_from_definition(&c.def, B, Zone::Battlefield),
                d,
                PaymentReason::Effect,
            )
        }
        75123 | 24455 => {
            if c.id == 24455 {
                let x = put(g, &c.def);
                let q = attack(g, &[x]);
                enqueue(g, x, q, c);
                resolve(g);
                g.tap(x);
            }
            let d = named("chord-of-calling", "Chord of Calling");
            let s = g.create_object_from_definition(&d, A, Zone::Stack);
            (s, ManaCost::from_generic(2), PaymentReason::CastSpell)
        }
        _ => (
            g.create_object_from_definition(&c.def, A, Zone::Stack),
            ManaCost::from_generic(2),
            PaymentReason::CastSpell,
        ),
    };
    let mut r = ManaPaymentRequest::new(A, s, reason, price);
    if matches!(c.id, 41347 | 53718) {
        r.cost = ManaCost::from_symbols(vec![X, Red, Red, Red]);
        r.x_value = 3;
        fund(g, "1rrr");
    }
    if matches!(c.id, 30408 | 67585) {
        fund(g, "2");
    }
    let helper = if c.id == 75123 {
        put(g, &c.def)
    } else if matches!(c.id, 41347 | 53718) {
        put(g, &sample(Artifact, None, 1))
    } else {
        let d = CardDefinitionBuilder::new(CardId::new(), "Druid")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .taps_for(Colorless)
            .build();
        put(g, &d)
    };
    g.remove_summoning_sickness(helper);
    if matches!(c.id, 30408 | 67585 | 75123) {
        mana(g, helper);
    }
    assert!(
        plan_first_mana_payment(g, &r).is_err(),
        "one helper cannot pay two pips"
    );
    let t = if matches!(c.id, 41347 | 53718) {
        Artifact
    } else {
        Creature
    };
    let extra = put(g, &sample(t, None, 1));
    if c.id == 9282 {
        let mut h = g.clone();
        let third = creature(&mut h, "Unused", 1, 1);
        let mut color = r.clone();
        color.cost = ManaCost::from_symbols(vec![Generic(1), Red]);
        assert!(plan_first_mana_payment(&h, &color).is_err());
        pay(&mut h, &r);
        assert_eq!(
            [helper, extra, third]
                .iter()
                .filter(|&&x| h.is_tapped(x))
                .count(),
            2
        );
    }
    pay(g, &r);
    assert!(g.is_tapped(extra));
    assert_eq!(pool(g), 0);
    if c.id == 75123 {
        assert!(!g.battlefield.contains(&helper));
    } else {
        assert!(g.is_tapped(helper));
    }
}
fn delve(c: &Case) {
    for positive in [false, true] {
        let g = &mut game();
        let d = match c.id {
            18221 | 51764 => {
                g.create_object_from_definition(
                    &c.def,
                    if c.id == 18221 { B } else { A },
                    Zone::Battlefield,
                );
                named("gurmag-angler", "Gurmag Angler")
            }
            66255 => {
                put(g, &c.def);
                let tax = named("sphere-of-resistance", "Sphere of Resistance");
                if positive {
                    put(g, &tax);
                }
                CardDefinitionBuilder::new(CardId::new(), "Spell")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .mana_cost(ManaCost::from_symbols(vec![Generic(2), Black]))
                    .build()
            }
            _ => c.def.clone(),
        };
        let n = d.card.mana_cost.as_ref().unwrap().generic_mana_total()
            + u32::from(c.id == 66255 && positive);
        let donor = match c.id {
            18221 => d.clone(),
            61056 => {
                let red = CardDefinitionBuilder::new(CardId::new(), "Red")
                    .card_types(vec![Enchantment])
                    .mana_cost(ManaCost::from_symbols(vec![Red]))
                    .build();
                put(g, &red);
                if positive {
                    named("youthful-knight", "Youthful Knight")
                } else {
                    named("battle-brawler", "Battle Brawler")
                }
            }
            _ => sample(Instant, None, 2),
        };
        for _ in 0..n {
            g.create_object_from_definition(&donor, A, Zone::Graveyard);
        }
        if c.id == 18221 && positive {
            g.create_object_from_definition(&d, A, Zone::Graveyard);
        }
        if c.id == 51764 && !positive {
            fund(g, "2");
        }
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        let key = g.object(id).unwrap().stable_id;
        assert!(action(g, id).is_none());
        fund(
            g,
            match c.id {
                61056 => "bb",
                21556 => "uu",
                _ => "b",
            },
        );
        let a = action(g, id).expect("sufficient graveyard payment");
        act(g, A, a, &mut First).unwrap();
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
        let exiled = g.exile.len();
        assert!(exiled >= 1 && exiled <= n as usize);
        if c.id != 51764 {
            assert_eq!(exiled, n as usize);
        }
        match c.id {
            18221 => {
                assert_eq!(g.stack.len(), 1 + usize::from(positive));
                if positive {
                    resolve(g);
                    assert_eq!(g.player(A).unwrap().life, 10);
                }
            }
            51764 => {
                assert_eq!(g.stack.len(), 2);
                let s = g.stack[1].object_id;
                resolve(g);
                assert_eq!(
                    g.counter_count(s, CounterType::PlusOnePlusOne),
                    exiled as u32
                );
            }
            66255 => {
                assert_eq!(pool(g), 0);
                assert!(g.player(A).unwrap().graveyard.is_empty());
                assert_eq!(
                    g.object(g.stack[0].object_id)
                        .unwrap()
                        .mana_spent_to_cast
                        .total(),
                    1
                );
            }
            61056 => {
                resolve(g);
                let x = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(
                    g.object_has_ability(x, &StaticAbility::first_strike()),
                    positive
                );
            }
            21556 => {
                resolve(g);
                let x = g.find_object_by_stable_id(key).unwrap();
                let q = attack(g, &[x]);
                enqueue(g, x, q, c);
                if positive {
                    g.move_object_by_effect(x, Zone::Exile).unwrap();
                }
                resolve(g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            _ => unreachable!(),
        }
    }
}
fn knight(c: &Case) {
    for removed in [false, true] {
        let g = &mut game();
        let a = creature(g, "Helper", 1, 1);
        let b = creature(g, "Helper", 1, 1);
        for n in [1, 2, 3, 4, 5, 6] {
            g.create_object_from_definition(&sample(Creature, None, n), A, Zone::Library);
        }
        fund(g, "2w");
        let x = real_cast(g, &c.def);
        let key = g.object(x).unwrap().stable_id;
        assert!(g.is_tapped(a) && g.is_tapped(b));
        resolve(g);
        let src = g.find_object_by_stable_id(key).unwrap();
        enqueue(g, src, TriggerQueue::new(), c);
        if removed {
            for h in [a, b] {
                g.move_object_by_effect(h, Zone::Exile).unwrap();
            }
        }
        #[derive(Default)]
        struct Reveal {
            offered: Vec<u32>,
        }
        impl DecisionMaker for Reveal {
            fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                c.can_accept
            }
            fn decide_objects(
                &mut self,
                g: &GameState,
                c: &ironsmith::decisions::context::SelectObjectsContext,
            ) -> Vec<ObjectId> {
                let mut ids: Vec<_> = c
                    .candidates
                    .iter()
                    .filter(|v| v.legal)
                    .map(|v| v.id)
                    .collect();
                ids.sort_by_key(|x| {
                    g.object(*x)
                        .unwrap()
                        .mana_cost_owned()
                        .unwrap()
                        .mana_value()
                });
                self.offered = ids
                    .iter()
                    .map(|x| {
                        g.object(*x)
                            .unwrap()
                            .mana_cost_owned()
                            .unwrap()
                            .mana_value()
                    })
                    .collect();
                ids.truncate(c.max.unwrap_or(2).min(2));
                ids
            }
        }
        let mut pick = Reveal::default();
        resolve_stack_entry_with(g, &mut pick)
            .unwrap()
            .expect_complete();
        let hand = &g.player(A).unwrap().hand;
        assert_eq!(
            hand.len(),
            2,
            "helpers removed={removed}, offered {:?}",
            pick.offered
        );
        for &id in hand {
            assert!(
                g.object(id)
                    .unwrap()
                    .mana_cost_owned()
                    .unwrap()
                    .mana_value()
                    <= 2
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "step" => step(c),
        "event" => event(c),
        "active" => active(c),
        "react" => react(c),
        _ => match c.id {
            18221 | 21556 | 51764 | 61056 | 66255 => delve(c),
            37224 => knight(c),
            _ => tap_cost(c),
        },
    }
}
