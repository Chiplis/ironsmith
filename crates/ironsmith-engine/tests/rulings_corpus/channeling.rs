//! Distinguish tapping as a cost, producing mana and triggering a second ability.
use super::myriad::act;
use super::*;
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    Color, DecisionMaker, Effect, LegalAction, ManaCost,
    ManaSymbol::{self, Blue, Colorless, Green, Red, White},
    StackEntry, Subtype, Supertype, Target, TotalCost, TriggerQueue,
    ability::ActivatedAbilityRuntimeExt,
    compute_legal_actions,
    costs::{Cost, PaymentReason},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::BooleanContext,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    mana_payment::ManaProductionChoice,
    object::AttachmentTarget,
    special_actions::perform_activate_mana_ability,
    turn::execute_cleanup_step,
};
fn named(name: &str) -> CardDefinition {
    super::subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn card(t: CardType) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(3));
    if t == Creature {
        b = b.power_toughness(PowerToughness::fixed(2, 3));
    }
    b.build()
}
fn producer(t: CardType, m: Vec<ManaSymbol>, tap: bool) -> CardDefinition {
    let mut d = card(t);
    let mut a = Ability::mana(TotalCost::from_cost(Cost::tap()), m);
    if !tap {
        let AbilityKind::Activated(a) = &mut a.kind else {
            panic!()
        };
        a.mana_cost = TotalCost::from_cost(Cost::life(1));
    }
    d.abilities.push(a);
    d
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn drain(g: &mut GameState, dm: &mut impl DecisionMaker) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn activate(g: &mut GameState, who: PlayerId, id: ObjectId, n: usize, dm: &mut impl DecisionMaker) {
    let i = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(a) if a.is_runtime_mana_ability(g, id, who) => Some(i),
            _ => None,
        })
        .nth(n)
        .expect("runtime mana ability");
    let height = g.stack.len();
    perform_activate_mana_ability(g, who, id, i, dm).unwrap();
    assert_eq!(height, g.stack.len(), "activation stacked");
}
fn immediate(g: &mut GameState, id: ObjectId, n: usize) {
    activate(g, A, id, n, &mut First);
    drain(g, &mut First);
    assert!(g.stack.is_empty());
}
fn offered(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    compute_legal_actions(g, p)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==id))
}
fn ability(g: &mut GameState, id: ObjectId) {
    let a = compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
        .unwrap();
    act(g, A, a, &mut First).unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, id);
}
struct Pick(Vec<ManaSymbol>);
impl DecisionMaker for Pick {
    fn planned_mana_output(
        &mut self,
        _: &GameState,
        c: &ManaProductionChoice,
    ) -> Result<Option<Vec<ManaSymbol>>, String> {
        if self.0.is_empty() || c.available.len() < 2 {
            return Ok(None);
        }
        let output: Vec<_> = self.0.drain(..c.count as usize).collect();
        assert!(output.iter().all(|m| c.available.contains(m)));
        Ok(Some(output))
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
fn sasaya(c: &Case) {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    let id = put(&mut g, &c.def);
    assert!(g.current_has_supertype(id, Supertype::Legendary) && g.current_is_creature(id));
    if matches!(c.id, 56221 | 56222) {
        g.set_summoning_sick(id);
        for n in [6, 7] {
            let mut t = g.clone();
            let hand: Vec<_> = (0..n)
                .map(|_| t.create_object_from_definition(&card(Land), A, Zone::Hand))
                .collect();
            ability(&mut t, id);
            assert!(!t.is_tapped(id));
            assert!(!t.is_flipped(id));
            assert!(
                hand.iter().all(|&x| t.physical_card_viewable_by(x, B)),
                "hand should stay revealed"
            );
            resolve(&mut t);
            assert_eq!(t.is_flipped(id), n == 7);
            assert!(hand.iter().all(|&x| !t.physical_card_viewable_by(x, B)));
        }
        return;
    }
    assert!(g.flip_permanent(id));
    assert!(
        g.current_has_supertype(id, Supertype::Legendary)
            && g.current_has_card_type(id, Enchantment)
    );
    if c.id == 56215 {
        let hand = g.create_object_from_definition(&c.def, A, Zone::Library);
        assert!(g.current_has_supertype(hand, Supertype::Legendary) && g.current_is_creature(hand));
        return;
    }
    let name = match c.id {
        56217 => "Mossfire Valley",
        56218 => "Brushland",
        56220 => "Wastes",
        _ => "Forest",
    };
    let d = named(name);
    let land = put(&mut g, &d);
    for _ in 1..if c.id == 56218 { 2 } else { 4 } {
        put(&mut g, &d);
    }
    g.create_object_from_definition(&d, B, Zone::Battlefield);
    put(&mut g, &named("Island"));
    let mut dm = Pick(match c.id {
        56217 => {
            g.player_mut(A).unwrap().mana_pool.add(Colorless, 1);
            vec![Red, Green, Green]
        }
        56218 => vec![White],
        _ => vec![],
    });
    activate(&mut g, A, land, usize::from(c.id == 56218), &mut dm);
    drain(&mut g, &mut dm);
    assert!(g.stack.is_empty());
    let p = &g.players[0].mana_pool;
    match c.id {
        56217 => assert_eq!((p.red, p.green, p.total()), (2, 3, 5)),
        56218 => assert_eq!((p.white, p.total()), (2, 2)),
        56220 => assert_eq!((p.colorless, p.total()), (4, 4)),
        _ => assert_eq!((p.green, p.total()), (4, 4)),
    }
}
fn mixed(c: &Case) {
    let actual = matches!(c.id, 4968 | 60588);
    let other = match c.id {
        4968 => Red,
        60588 => Blue,
        _ => Green,
    };
    let first = if actual { Colorless } else { Red };
    for choice in [first, other] {
        let mut g = game();
        let land = if actual {
            put(&mut g, &named("Heartbeat of Spring"));
            put(&mut g, &c.def)
        } else {
            put(&mut g, &c.def);
            put(&mut g, &producer(Land, vec![first, other], true))
        };
        g.untap(land);
        let mut pick = Pick(vec![choice]);
        activate(&mut g, A, land, 0, &mut pick);
        drain(&mut g, &mut pick);
        assert!(g.stack.is_empty());
        let p = &g.players[0].mana_pool;
        assert_eq!(p.total(), 3);
        assert_eq!(
            match choice {
                Colorless => p.colorless,
                Red => p.red,
                Blue => p.blue,
                Green => p.green,
                _ => panic!(),
            },
            2
        );
    }
}
fn nabber(c: &Case) {
    const C: PlayerId = PlayerId(2);
    let mut g = GameState::new(vec!["a".into(), "b".into(), "c".into()], 20);
    g.turn.turn_number = 2;
    g.turn.active_player = if c.id == 69652 { B } else { A };
    g.turn.priority_player = Some(A);
    g.create_object_from_definition(&c.def, B, Zone::Battlefield);
    if matches!(c.id, 69653 | 69655) {
        g.create_object_from_definition(
            &c.def,
            if c.id == 69653 { C } else { B },
            Zone::Battlefield,
        );
    }
    let id = put(&mut g, &producer(Artifact, vec![Blue], true));
    if c.id == 69651 {
        use ironsmith::mana_payment::{
            ManaPaymentExecution, ManaPaymentRequest, execute_mana_payment_plan,
            plan_first_mana_payment,
        };
        let mut test = g.clone();
        let piece = put(&mut test, &card(Artifact));
        test.tap(id);
        let d = CardDefinitionBuilder::new(CardId::new(), "Improvise")
            .card_types(vec![Sorcery])
            .mana_cost(ManaCost::from_generic(1))
            .improvise()
            .build();
        let spell = test.create_object_from_definition(&d, A, Zone::Stack);
        let req = ManaPaymentRequest::new(
            A,
            spell,
            PaymentReason::CastSpell,
            ManaCost::from_generic(1),
        );
        let plan = plan_first_mana_payment(&test, &req).unwrap();
        assert_eq!(
            execute_mana_payment_plan(&mut test, &req, &plan, &mut First).unwrap(),
            ManaPaymentExecution::Paid
        );
        assert!(test.is_tapped(piece));
        drain(&mut test, &mut First);
        assert!(test.stack.is_empty());
    }
    let mut neg = g.clone();
    neg.tap(id);
    drain(&mut neg, &mut First);
    assert!(neg.stack.is_empty());
    activate(&mut g, A, id, 0, &mut First);
    drain(&mut g, &mut First);
    assert_eq!(g.players[0].mana_pool.blue, 1);
    assert_eq!(g.current_controller(id), Some(A));
    assert_eq!(
        g.stack.len(),
        if matches!(c.id, 69653 | 69655) { 2 } else { 1 }
    );
    if c.id == 69654 {
        let x = g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        resolve(&mut g);
        assert_eq!(g.object(x).unwrap().zone, Zone::Graveyard);
        return;
    }
    if g.stack.len() == 2 {
        resolve(&mut g);
        assert_eq!(
            g.current_controller(id),
            Some(if c.id == 69653 { C } else { B })
        );
    }
    resolve(&mut g);
    assert_eq!(g.current_controller(id), Some(B));
    assert!(g.is_tapped(id));
    if c.id == 69656 {
        g.mark_player_lost(B).unwrap();
        assert_eq!(g.current_controller(id), Some(A));
        return;
    }
    for _ in 0..if c.id == 69652 { 3 } else { 1 } {
        execute_cleanup_step(&mut g);
        assert_eq!(g.current_controller(id), Some(B));
        g.next_turn();
    }
    assert_eq!(g.turn.active_player, B);
    execute_cleanup_step(&mut g);
    if c.id == 69653 {
        assert_eq!(g.current_controller(id), Some(C));
        g.next_turn();
        assert_eq!(g.turn.active_player, C);
        execute_cleanup_step(&mut g);
    }
    assert_eq!(g.current_controller(id), Some(A));
}
fn web(c: &Case) {
    let mut g = game();
    g.create_object_from_definition(&c.def, B, Zone::Battlefield);
    let mut d = producer(Land, vec![White], true);
    d.abilities
        .push(Ability::mana(TotalCost::from_cost(Cost::tap()), vec![Blue]));
    let src = put(&mut g, &d);
    let other = put(&mut g, &named("Island"));
    let green = put(&mut g, &named("Forest"));
    activate(&mut g, A, src, 0, &mut First);
    drain(&mut g, &mut First);
    assert_eq!(g.stack.len(), 1);
    assert!(!g.is_tapped(other));
    if c.id == 40631 {
        activate(&mut g, A, other, 0, &mut First);
        drain(&mut g, &mut First);
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g);
    }
    resolve(&mut g);
    assert!(g.is_tapped(other));
    assert!(!g.is_tapped(green));
    assert_eq!(
        g.players[0].mana_pool.total(),
        if c.id == 40631 { 2 } else { 1 }
    );
}
fn spend(g: &mut GameState, t: CardType, n: u32) -> bool {
    let x = g.create_object_from_definition(&card(t), A, Zone::Stack);
    g.try_pay_mana_cost_with_reason(
        A,
        Some(x),
        &ManaCost::from_generic(n),
        0,
        PaymentReason::CastSpell,
    )
    .unwrap()
}
fn sources(g: &mut GameState) -> Vec<ObjectId> {
    g.take_pending_trigger_events()
        .iter()
        .filter_map(|e| {
            e.downcast::<ironsmith::events::ManaUnitSpentEvent>()
                .map(|m| m.mana_source)
        })
        .collect()
}
fn rider(c: &Case) {
    let mut g = game();
    let extra = put(&mut g, &c.def);
    let land = c.id == 42468;
    let mut d = named(if land {
        "Ancient Ziggurat"
    } else {
        "Beastcaller Savant"
    });
    let id = if matches!(c.id, 55054 | 55055) {
        d.card.card_types = vec![Artifact];
        g.create_token_object_from_definition(&d, A, Zone::Battlefield)
    } else {
        put(&mut g, &d)
    };
    g.remove_summoning_sickness(id);
    immediate(&mut g, id, 0);
    assert_eq!(g.players[0].mana_pool.total(), 2);
    assert!(!spend(&mut g.clone(), Sorcery, 2));
    assert!(spend(&mut g, Sorcery, 1));
    if matches!(c.id, 55055 | 36890) {
        assert_eq!(sources(&mut g), vec![extra]);
    }
    assert!(!spend(&mut g, Sorcery, 1));
    assert!(spend(&mut g, Creature, 1));
    if matches!(c.id, 55055 | 36890) {
        assert_eq!(sources(&mut g), vec![id]);
    }
}
fn production(c: &Case) {
    for tap in [false, true] {
        let mut g = game();
        put(&mut g, &c.def);
        let x = if c.id == 55057 {
            g.create_token_object_from_definition(
                &producer(Artifact, vec![Green], tap),
                A,
                Zone::Battlefield,
            )
        } else {
            put(&mut g, &producer(Creature, vec![Green], tap))
        };
        g.remove_summoning_sickness(x);
        immediate(&mut g, x, 0);
        assert_eq!(g.is_tapped(x), tap);
        assert_eq!(g.players[0].mana_pool.green, if tap { 2 } else { 1 });
    }
    if matches!(c.id, 4843 | 38547) {
        for drum in [false, true] {
            let mut g = game();
            put(&mut g, &c.def);
            let id = put(
                &mut g,
                &named(if drum {
                    "Springleaf Drum"
                } else {
                    "Heritage Druid"
                }),
            );
            if !drum {
                for _ in 0..2 {
                    let d = CardDefinitionBuilder::new(CardId::new(), "Elf")
                        .card_types(vec![Creature])
                        .subtypes(vec![Subtype::Elf])
                        .power_toughness(PowerToughness::fixed(1, 1))
                        .build();
                    put(&mut g, &d);
                }
            } else {
                creature(&mut g, "Helper", 1, 1);
            }
            immediate(&mut g, id, 0);
            assert_eq!(g.players[0].mana_pool.total(), if drum { 1 } else { 3 });
        }
    }
}
fn double(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    let f = if c.name == "Mana Reflection" { 2u32 } else { 3 };
    let basic = c.id >= 73240;
    let twice = matches!(c.id, 40620 | 46030 | 73250);
    let trigger = matches!(c.id, 40618 | 46028 | 73243);
    if twice {
        put(&mut g, &c.def);
    }
    if trigger {
        put(&mut g, &named("Heartbeat of Spring"));
    }
    let restriction = matches!(c.id, 40619 | 46029 | 73251);
    let mut d = if restriction {
        named("Ancient Ziggurat")
    } else {
        named("Forest")
    };
    if basic && !d.card.supertypes.contains(&Supertype::Basic) {
        d.card.supertypes.push(Supertype::Basic);
    }
    let x = put(&mut g, &d);
    immediate(&mut g, x, 0);
    let expected = if twice { f * f } else { f + u32::from(trigger) };
    assert_eq!(g.players[0].mana_pool.total(), expected);
    if restriction {
        assert!(!spend(&mut g, Sorcery, 1));
        assert!(spend(&mut g, Creature, expected));
        assert_eq!(sources(&mut g), vec![x; expected as usize]);
    } else {
        assert_eq!(g.players[0].mana_pool.green, expected as u64);
    }
    if matches!(c.id, 40621 | 46031 | 73254) {
        let mut free = producer(Land, vec![Red], false);
        if basic {
            free.card.supertypes.push(Supertype::Basic);
        }
        let witness = put(&mut g, &free);
        immediate(&mut g, witness, 0);
        assert_eq!(g.players[0].mana_pool.red, 1);
        assert!(!g.is_tapped(witness));
    }
}
fn attach(g: &mut GameState, src: ObjectId, target: ObjectId) {
    assert!(g.attach_object_to_target(src, AttachmentTarget::Object(target)));
}
fn bonus(c: &Case) {
    let mut g = game();
    let src = put(&mut g, &c.def);
    let d = match c.id {
        60504 => {
            let mut d = producer(Land, vec![Red], true);
            d.card.subtypes.push(Subtype::Island);
            d
        }
        70903 => named("Wastes"),
        _ => named("Forest"),
    };
    let x = put(&mut g, &d);
    if c.id == 9267 {
        g.set_chosen_color(src, Color::Green);
    }
    if matches!(c.id, 47543 | 58588 | 58589) {
        if c.id == 58589 {
            g.set_chosen_color(src, Color::Blue);
        }
        attach(&mut g, src, x);
    }
    if c.id == 52855 {
        let mut no = g.clone();
        immediate(&mut no, x, 0);
        assert_eq!(no.players[0].mana_pool.total(), 1);
        g.set_monarch(Some(A)).unwrap();
    }
    immediate(&mut g, x, 0);
    let p = &g.players[0].mana_pool;
    match c.id {
        70903 => assert_eq!(p.colorless, 2),
        47543 => assert_eq!(p.green, 3),
        60504 => assert_eq!((p.red, p.blue), (1, 1)),
        58588 => assert_eq!((p.green, p.total()), (1, 1)),
        58589 => assert_eq!((p.green, p.blue), (1, 1)),
        52855 => assert_eq!(p.total(), 2),
        _ => assert_eq!(p.green, 2),
    }
}
fn replacement(c: &Case) {
    let mut g = game();
    let d = producer(Land, vec![White, White], true);
    let x = put(&mut g, &d);
    if c.id == 47836 {
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, A));
        resolve(&mut g);
    } else {
        let s = put(&mut g, &c.def);
        if matches!(c.id, 16124 | 16125) {
            g.player_mut(A).unwrap().mana_pool.add(Blue, 1);
            ability(&mut g, s);
            resolve(&mut g);
        }
        if c.id == 13140 {
            put(&mut g, &named("Heartbeat of Spring"));
            let aura = put(&mut g, &named("Overgrowth"));
            attach(&mut g, aura, x);
        }
    }
    for land in [x, put(&mut g, &d)] {
        immediate(&mut g, land, 0);
        let p = &g.players[0].mana_pool;
        match c.id {
            13140 => assert_eq!(
                (p.black, p.green, p.total()),
                (
                    2,
                    if land == x { 2 } else { 0 },
                    if land == x { 4 } else { 2 }
                )
            ),
            13141 => assert_eq!((p.black, p.total()), (1, 1)),
            32946 => assert_eq!((p.black, p.total()), (2, 2)),
            16124 | 16125 => assert_eq!((p.blue, p.total()), (2, 2)),
            _ => assert_eq!((p.colorless, p.total()), (2, 2)),
        }
        g.empty_mana_pools().unwrap();
    }
    let other = put(&mut g, &producer(Artifact, vec![White, White], true));
    immediate(&mut g, other, 0);
    assert_eq!(g.players[0].mana_pool.white, 2);
}
fn storage(c: &Case) {
    for n in [0, 2] {
        let mut g = game();
        put(&mut g, &named("Manabarbs"));
        let x = put(&mut g, &c.def);
        g.untap(x);
        if n > 0 {
            g.add_counters(x, CounterType::Storage, n).unwrap();
        }
        activate(&mut g, A, x, 0, &mut First);
        drain(&mut g, &mut First);
        assert!(g.is_tapped(x));
        assert_eq!(g.players[0].mana_pool.total(), n);
        assert_eq!(g.stack.len(), usize::from(n > 0));
        if n > 0 {
            resolve(&mut g);
            assert_eq!(g.players[0].life, 19);
        }
    }
}
fn storm(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    let mut d = producer(Land, vec![Red], true);
    let sac = c.id == 62964;
    if sac {
        let AbilityKind::Activated(a) = &mut d.abilities[0].kind else {
            panic!()
        };
        a.mana_cost = TotalCost::from_costs(vec![Cost::tap(), Cost::sacrifice_self()]);
    }
    let x = put(&mut g, &d);
    let key = g.object(x).unwrap().stable_id;
    activate(&mut g, A, x, 0, &mut First);
    drain(&mut g, &mut First);
    assert_eq!(g.players[0].mana_pool.red, 1);
    if !sac {
        assert_eq!(g.stack.len(), 1);
        assert!(g.battlefield.contains(&x));
    }
    if !g.stack.is_empty() {
        resolve(&mut g);
    }
    assert_eq!(
        g.object(g.find_object_by_stable_id(key).unwrap())
            .unwrap()
            .zone,
        if sac { Zone::Graveyard } else { Zone::Hand }
    );
}
fn jaheira(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    let x = g.create_token_object_from_definition(&card(Creature), A, Zone::Battlefield);
    let y = g.create_token_object_from_definition(&card(Artifact), A, Zone::Battlefield);
    let z = put(&mut g, &card(Artifact));
    g.set_summoning_sick(x);
    assert!(!offered(&g, A, x));
    let mut swift = card(Creature);
    swift
        .abilities
        .push(Ability::static_ability(ironsmith::StaticAbility::haste()));
    let h = g.create_token_object_from_definition(&swift, A, Zone::Battlefield);
    g.set_summoning_sick(h);
    assert!(offered(&g, A, h));
    assert!(!offered(&g, A, z));
    assert!(offered(&g, A, y));
    immediate(&mut g, y, 0);
    g.remove_summoning_sickness(x);
    immediate(&mut g, x, 0);
    assert_eq!(g.players[0].mana_pool.green, 2);
}
fn ban(c: &Case) {
    let mut g = game();
    let x = put(
        &mut g,
        &producer(
            if matches!(c.id, 12317 | 45903 | 62946) {
                Artifact
            } else {
                Creature
            },
            vec![Blue],
            true,
        ),
    );
    g.remove_summoning_sickness(x);
    assert!(offered(&g, A, x));
    let y = put(&mut g, &named("Forest"));
    let src = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
    if c.id == 16785 {
        attach(&mut g, src, x);
    }
    assert!(!offered(&g, A, x));
    assert!(offered(&g, A, y));
    g.move_object_by_effect(src, Zone::Graveyard).unwrap();
    assert!(offered(&g, A, x));
}
fn forest(c: &Case) {
    let mut g = game();
    let id = put(&mut g, &c.def);
    if c.id == 3431 {
        g.set_summoning_sick(id);
        g.untap(id);
        g.add_counters(id, CounterType::Slumber, 1).unwrap();
        assert!(g.current_has_card_type(id, Land) && !g.current_is_creature(id));
        assert!(offered(&g, A, id));
        immediate(&mut g, id, 0);
        assert_eq!(
            (g.players[0].mana_pool.green, g.players[0].mana_pool.blue),
            (1, 1)
        );
    } else {
        let x = creature(&mut g, "Dryad", 1, 2);
        g.remove_summoning_sickness(x);
        assert!(g.current_has_subtype(x, Subtype::Forest));
        immediate(&mut g, x, 0);
        assert_eq!(g.players[0].mana_pool.green, 1);
    }
}
fn mana(c: &Case) {
    let mut g = game();
    let n = c.id;
    let d = if matches!(n, 4712 | 8601 | 41307 | 67072) {
        &c.faces[1]
    } else {
        &c.def
    };
    if matches!(n, 37758 | 37760 | 37762) {
        let count = if n == 37762 { 2 } else { 0 };
        for _ in 0..count {
            g.create_object_from_definition(&card(Artifact), A, Zone::Library);
        }
        if count != 0 {
            let source = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                source,
                A,
                vec![Effect::draw(count as i32)],
            ));
            resolve(&mut g);
        }
        assert_eq!(
            g.turn_store.turn_history.cards_drawn_by_player(A) as usize,
            count
        );
        for id in g.player(A).unwrap().hand.clone() {
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        }
        let x = g.create_object_from_definition(&card(Creature), A, Zone::Library);
        g.move_object_by_effect(x, Zone::Hand).unwrap();
        let id = put(&mut g, d);
        g.remove_summoning_sickness(id);
        immediate(&mut g, id, 0);
        assert!(g.is_tapped(id));
        assert_eq!(g.players[0].mana_pool.total(), count as u32);
        return;
    }
    let id = put(&mut g, d);
    g.remove_summoning_sickness(id);
    g.untap(id);
    let expected = match n {
        4712 => 20,
        8601 => {
            creature(&mut g, "Other", 2, 2);
            creature(&mut g, "Other two", 1, 1);
            2
        }
        11035 | 13407 => {
            let mut ruby = card(Instant);
            ruby.card.mana_cost = Some(ManaCost::from_symbols(vec![Red, Red]).add_generic(2));
            g.create_object_from_definition(
                &ruby,
                A,
                if n == 11035 {
                    Zone::Library
                } else {
                    Zone::Graveyard
                },
            );
            if n == 11035 { 2 } else { 1 }
        }
        41307 => {
            for t in [Artifact, Land, Sorcery] {
                g.create_object_from_definition(&card(t), A, Zone::Graveyard);
            }
            2
        }
        14324 | 55069 | 55070 => {
            g.create_object_from_definition(&card(Artifact), A, Zone::Graveyard);
            1
        }
        16956 | 39132 => {
            g.create_object_from_definition(&card(Instant), A, Zone::Hand);
            3
        }
        30674 => {
            let x = creature(&mut g, "Uncolored", 2, 2);
            assert_eq!(g.current_power(x), Some(2));
            0
        }
        31684 => {
            g.start_engines(A);
            g.increase_speed(A, 4);
            assert!(g.has_max_speed(A));
            let mut gob = card(Creature);
            gob.card.subtypes.push(Subtype::Goblin);
            put(&mut g, &gob);
            1 + u32::from(g.current_has_subtype(id, Subtype::Goblin))
        }
        50286 => 1,
        62064 => {
            let mut goat = card(Creature);
            goat.card.subtypes.push(Subtype::Goat);
            put(&mut g, &goat);
            put(&mut g, &goat);
            2
        }
        67072 => {
            use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification};
            let mut zero = g.clone();
            let base = zero.current_power(id).unwrap();
            let effect_source = zero.new_object_id();
            zero.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(
                    effect_source,
                    A,
                    EffectTarget::Specific(id),
                    Modification::ModifyPowerToughness {
                        power: -base,
                        toughness: 0,
                    },
                )
                .until(ironsmith::Until::Forever),
            );
            zero.refresh_continuous_state().unwrap();
            assert_eq!(zero.current_power(id), Some(0));
            immediate(&mut zero, id, 0);
            assert_eq!(zero.players[0].mana_pool.total(), 0);
            creature(&mut g, "Giant", 13, 14);
            13
        }
        72063 => {
            put(&mut g, &named("Forest"));
            3
        }
        _ => panic!(),
    };
    if n == 11035 {
        // CR 605.1a since 2026-09-25 supersedes the historic ruling.
        // Milling as a cost disqualifies this from being a mana ability.
        assert!(!offered(&g, A, id));
        ability(&mut g, id);
        assert_eq!(g.players[0].graveyard.len(), 1);
        assert_eq!(g.players[0].mana_pool.total(), 0);
        resolve(&mut g);
    } else {
        activate(&mut g, A, id, usize::from(n == 62064), &mut First);
    }
    let p = &g.players[0].mana_pool;
    assert_eq!(p.total(), expected);
    if matches!(n, 11035 | 13407) {
        assert_eq!(p.red, expected as u64);
    }
    if matches!(n, 50286 | 62064) {
        assert_eq!(g.players[0].life, 20 + expected as i32);
    }
    if matches!(n, 16956 | 39132) {
        assert!(g.players[0].hand.is_empty());
        assert!(!g.battlefield.contains(&id));
    }
    if n == 72063 {
        assert_eq!(p.green, 3);
        g.empty_mana_pools().unwrap();
        assert_eq!(g.players[0].mana_pool.total(), 0);
    }
    if matches!(n, 55069 | 55070) {
        assert_eq!(g.players[1].life, 20);
        drain(&mut g, &mut First);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g);
        assert_eq!(g.players[1].life, 19);
    }
}
fn barbs(c: &Case) {
    let mut g = game();
    let n = c.id;
    let city = matches!(n, 11534 | 11535);
    let ground = matches!(n, 13137 | 13138);
    let druid = matches!(n, 76789 | 55070);
    if n == 55070 {
        g.create_object_from_definition(&card(Artifact), A, Zone::Graveyard);
    }
    let src = put(&mut g, &c.def);
    g.remove_summoning_sickness(src);
    let ids = if city || druid {
        vec![src]
    } else if ground {
        let x = put(&mut g, &named("Forest"));
        attach(&mut g, src, x);
        vec![x]
    } else {
        vec![
            put(&mut g, &producer(Land, vec![Blue], true)),
            put(&mut g, &producer(Land, vec![Blue], true)),
        ]
    };
    let nlands = ids.len();
    let player = if druid { B } else { A };
    let loss = if ground { 2 } else { 1 };
    let during = matches!(n, 9070 | 40634 | 11534 | 13137 | 76789 | 55070);
    let response = matches!(n, 9071 | 40635 | 11535 | 13138 | 40637);
    if !during {
        let mut control = g.clone();
        control.tap(ids[0]);
        drain(&mut control, &mut First);
        if !city && !ground {
            assert!(control.stack.is_empty());
        }
        for &id in &ids {
            activate(&mut g, A, id, 0, &mut First);
        }
        drain(&mut g, &mut First);
        assert_eq!(g.stack.len(), nlands);
    }
    assert_eq!(g.player(player).unwrap().life, 20);
    if response || during {
        let d = CardDefinitionBuilder::new(CardId::new(), "Response")
            .card_types(vec![Instant])
            .mana_cost(ManaCost::from_generic(nlands as u32))
            .with_spell_effect(vec![Effect::gain_life(4)])
            .build();
        let spell = g.create_object_from_definition(&d, A, Zone::Hand);
        let a = compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==spell))
            .unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        drain(&mut g, &mut First);
        assert_eq!(g.stack.len(), nlands + 1);
        assert_eq!(g.players[0].mana_pool.total(), 0);
        assert!(ids.iter().all(|&x| g.is_tapped(x)));
        assert_eq!(g.stack.last().unwrap().is_ability, during);
        if response {
            resolve(&mut g);
            assert_eq!(g.players[0].life, 24);
        }
    }
    for i in 1..=nlands {
        assert!(g.stack.last().unwrap().is_ability);
        resolve(&mut g);
        assert_eq!(
            g.player(player).unwrap().life,
            (if response { 24 } else { 20 }) - loss * i as i32
        );
    }
    if during {
        assert_eq!(g.stack.len(), 1);
        assert!(!g.stack[0].is_ability);
        resolve(&mut g);
        assert_eq!(
            g.players[0].life,
            if druid { 24 } else { 24 - loss * nlands as i32 }
        );
    }
    assert!(g.stack.is_empty());
}
fn spell(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    for p in c.def.card.mana_cost.as_ref().unwrap().pips() {
        match p[0] {
            ManaSymbol::Generic(n) => g.player_mut(A).unwrap().mana_pool.add(Colorless, n as u32),
            s => g.player_mut(A).unwrap().mana_pool.add(s, 1),
        }
    }
    let target = creature(&mut g, "Target", 3, 3);
    let a = compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
        .unwrap();
    act(&mut g, A, a, &mut First).unwrap();
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.players[0].mana_pool.total(), 0);
    if c.id == 5532 {
        creature(&mut g, "Late arrival", 1, 1);
    }
    resolve(&mut g);
    if c.id == 39183 {
        assert!(!g.battlefield.contains(&target));
        assert_eq!(g.players[0].mana_pool.black, 3);
    } else {
        assert_eq!(g.players[0].mana_pool.red, if c.id == 5532 { 2 } else { 3 });
    }
}
fn power(c: &Case) {
    struct Decline;
    impl DecisionMaker for Decline {}
    for pay in [false, true] {
        let mut g = game();
        put(&mut g, &named("Manabarbs"));
        let land = put(&mut g, &named("Forest"));
        let other = put(&mut g, &producer(Land, vec![Blue], true));
        let blank = put(&mut g, &card(Land));
        let granted = if pay {
            None
        } else {
            let x = put(&mut g, &card(Land));
            let aura = put(&mut g, &named("Gift of Paradise"));
            attach(&mut g, aura, x);
            assert!(offered(&g, A, x));
            Some(x)
        };
        let victim = g.create_object_from_definition(&card(Instant), A, Zone::Stack);
        g.push_to_stack(StackEntry::new(victim, A));
        let source = g.create_object_from_definition(&c.def, B, Zone::Stack);
        g.object_mut(source).unwrap().x_value = Some(1);
        g.push_to_stack(
            StackEntry::new(source, B)
                .with_x(1)
                .with_targets(vec![Target::Object(victim)]),
        );
        if pay {
            resolve(&mut g);
        } else {
            g.player_mut(A).unwrap().mana_pool.add(Blue, 1);
            resolve_stack_entry_with(&mut g, &mut Decline)
                .unwrap()
                .expect_complete();
        }
        drain(&mut g, &mut First);
        assert!(!g.is_tapped(blank));
        if let Some(x) = granted {
            assert!(g.is_tapped(x));
        }
        assert_eq!(g.players[0].mana_pool.total(), 0);
        assert_eq!(g.stack.iter().any(|e| e.object_id == victim), pay);
        if pay {
            assert_ne!(g.is_tapped(land), g.is_tapped(other));
            assert_eq!(g.stack.len(), 2);
        } else {
            assert!(g.stack.is_empty());
            assert!(g.is_tapped(land) && g.is_tapped(other));
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "sasaya" => sasaya(c),
        "nabber" => nabber(c),
        "mixed" => mixed(c),
        "web" => web(c),
        "production" => production(c),
        "double" => double(c),
        "bonus" => bonus(c),
        "replace" => replacement(c),
        "rider" => rider(c),
        "storage" => storage(c),
        "storm" => storm(c),
        "jaheira" => jaheira(c),
        "ban" => ban(c),
        "forest" => forest(c),
        "ability" => mana(c),
        "barbs" => barbs(c),
        "spell" => spell(c),
        "power" => power(c),
        _ => panic!(),
    }
}
