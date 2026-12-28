//! Test legal actions independently from what happens on resolution.
use super::myriad::act;
use super::*;
use ironsmith::{
    Ability,
    CardType::*,
    CastingMethod, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol,
    ObjectFilter, StackEntry, StaticAbility, Step, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    cost::TotalCost,
    costs::Cost,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
        TextInputContext,
    },
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
fn real(name: &str) -> CardDefinition {
    super::subject(
        &serde_json::json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]}),
    )
    .remove(0)
}
#[derive(Default)]
struct Pick {
    targets: Vec<Target>,
    named: bool,
}
impl DecisionMaker for Pick {
    fn decide_text(&mut self, g: &GameState, c: &TextInputContext) -> String {
        assert!(c.allows_card_name(g, "Prodigal Sorcerer"));
        self.named = true;
        "Prodigal Sorcerer".into()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        2.min(c.max).max(c.min)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .take(c.max.unwrap_or(usize::MAX))
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min.max(1))
            .map(|x| x.index)
            .collect()
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        for t in &self.targets {
            assert!(
                c.requirements.iter().any(|r| r.legal_targets.contains(t)),
                "target not offered: {t:?}"
            );
        }
        self.targets.clone()
    }
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn pop(g: &mut GameState) {
    resolve(g, &mut Pick::default())
}
fn queue(g: &mut GameState, targets: Vec<Target>) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            targets,
            ..Default::default()
        },
    )
    .unwrap();
}
fn spell(
    g: &mut GameState,
    d: &CardDefinition,
    targets: Vec<Target>,
    mode: Option<usize>,
) -> ObjectId {
    let src = g.create_object_from_definition(d, A, Zone::Stack);
    let mut e = StackEntry::new(src, A);
    e.chosen_modes = mode.map(|i| vec![i]);
    let r = reqs(
        g,
        d.spell_effect.as_ref().unwrap(),
        A,
        Some(src),
        e.chosen_modes.as_deref(),
    );
    e.target_assignments = build_target_assignments(&r, &targets, 0).unwrap();
    e.targets = targets;
    g.push_to_stack(e);
    src
}
fn probe(ty: CardType) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Prodigal Sorcerer")
        .card_types(vec![ty])
        .mana_cost(ManaCost::new());
    if ty == Creature || ty == Artifact {
        let mut b = b
            .with_ability(Ability::activated(
                TotalCost::free(),
                vec![Effect::gain_life(1)],
            ))
            .with_ability(Ability::mana(
                TotalCost::from_costs(vec![Cost::tap()]),
                vec![ManaSymbol::Green],
            ))
            .with_trigger(Trigger::becomes_tapped(), vec![Effect::gain_life(2)])
            .flying();
        if ty == Creature {
            b = b.power_toughness(PowerToughness::fixed(3, 4));
        }
        b.build()
    } else {
        b.with_spell_effect(vec![Effect::gain_life(1)]).build()
    }
}
fn actions(g: &mut GameState, p: PlayerId) -> Vec<LegalAction> {
    g.turn.priority_player = Some(p);
    ironsmith::compute_legal_actions(g, p).unwrap()
}
fn can(g: &mut GameState, p: PlayerId, i: ObjectId) -> bool {
    actions(g, p)
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==i))
}
fn cast(g: &mut GameState, p: PlayerId, i: ObjectId, targets: Vec<Target>) {
    let action = LegalAction::CastSpell {
        spell_id: i,
        casting_method: CastingMethod::Normal,
        from_zone: Zone::Hand,
    };
    assert!(actions(g, p).contains(&action));
    act(
        g,
        p,
        action,
        &mut Pick {
            targets,
            ..Default::default()
        },
    )
    .unwrap()
}
fn allowed(g: &mut GameState, p: PlayerId, i: ObjectId) -> (bool, bool) {
    let a = actions(g, p);
    (
        a.iter()
            .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==i)),
        a.iter()
            .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==i)),
    )
}
fn main_phase(g: &mut GameState, p: PlayerId) {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
}
fn cleanup(g: &mut GameState) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::Cleanup);
    ironsmith::turn::execute_cleanup_step(g);
    g.refresh_continuous_state().unwrap();
}
fn witness(g: &mut GameState, ty: CardType) -> ObjectId {
    let mut source = probe(ty);
    source.abilities.push(Ability::activated(
        TotalCost::free(),
        vec![Effect::gain_life(3)],
    ));
    let id = g.create_object_from_definition(&source, B, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    assert_eq!(allowed(g, B, id), (true, true));
    id
}
fn retained(g: &mut GameState, id: ObjectId) {
    assert!(g.object_has_ability(id, &StaticAbility::flying()));
    let before = g.players[1].life;
    // GameState::tap only updates the tapped flag. Resolve an actual tap
    // effect so the becomes-tapped trigger receives its event.
    assert!(!g.is_tapped(id));
    let helper = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        helper,
        A,
        vec![Effect::tap(ChooseSpec::SpecificObject(id))],
    ));
    pop(g);
    assert!(g.is_tapped(id));
    queue(g, vec![]);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].object_id, id);
    pop(g);
    assert_eq!(g.players[1].life, before + 2);
}
fn spells(g: &mut GameState, p: PlayerId) -> [ObjectId; 3] {
    [Instant, Sorcery, Creature]
        .map(|ty| g.create_object_from_definition(&probe(ty), p, Zone::Hand))
}
fn available(g: &mut GameState, ids: [ObjectId; 3]) -> [bool; 3] {
    ids.map(|i| can(g, B, i))
}
fn abeyance(c: &Case) {
    let mut g = game();
    main_phase(&mut g, B);
    let ids = spells(&mut g, B);
    let id = witness(&mut g, Creature);
    let cycle = g.create_object_from_definition(&real("Tranquil Thicket"), B, Zone::Hand);
    g.player_mut(B).unwrap().mana_pool.add(ManaSymbol::Green, 1);
    assert_eq!(available(&mut g, ids), [true; 3]);
    assert!(allowed(&mut g, B, cycle).0);
    g.create_object_from_definition(&probe(Instant), A, Zone::Library);
    let extra = g.create_object_from_definition(&probe(Instant), B, Zone::Hand);
    cast(&mut g, B, extra, vec![]);
    spell(&mut g, &c.def, vec![Target::Player(B)], None);
    let reply = g.create_object_from_definition(&probe(Instant), B, Zone::Hand);
    cast(&mut g, B, reply, vec![]);
    pop(&mut g);
    assert_eq!(g.players[1].life, 21);
    pop(&mut g);
    assert_eq!(g.players[0].hand.len(), 1);
    assert_eq!(g.stack.len(), 1);
    pop(&mut g);
    assert_eq!(g.players[1].life, 22);
    assert_eq!(available(&mut g, ids), [false, false, true]);
    assert_eq!(allowed(&mut g, B, id), (false, true));
    assert!(!allowed(&mut g, B, cycle).0);
    assert!(g.can_attack(id) && g.can_block(id));
    retained(&mut g, id);
    cleanup(&mut g);
    main_phase(&mut g, B);
    assert_eq!(available(&mut g, ids), [true; 3]);
}
fn named(c: &Case) {
    let mut g = game();
    main_phase(&mut g, B);
    let x = witness(&mut g, Creature);
    if c.id == 17425 {
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A));
        let mut dm = Pick::default();
        resolve(&mut g, &mut dm);
        assert!(dm.named);
        assert_eq!(allowed(&mut g, B, x), (false, true));
        return;
    }
    let d = probe(Creature);
    let a = g.create_object_from_definition(&d, A, Zone::Hand);
    let b = g.create_object_from_definition(&d, B, Zone::Hand);
    assert!(can(&mut g, B, b));
    let prior = g.create_object_from_definition(&d, B, Zone::Hand);
    cast(&mut g, B, prior, vec![]);
    let key = g.object(g.stack[0].object_id).unwrap().stable_id;
    spell(&mut g, &c.def, vec![], Some(0));
    let mut dm = Pick::default();
    resolve(&mut g, &mut dm);
    assert!(dm.named);
    assert_eq!(g.stack.len(), 1);
    pop(&mut g);
    assert!(
        g.battlefield
            .contains(&g.find_object_by_stable_id(key).unwrap())
    );
    assert!(!can(&mut g, B, b));
    let copy = g.create_object_from_definition(&d, B, Zone::Hand);
    let fresh = g.move_object_by_effect(copy, Zone::Battlefield).unwrap();
    assert!(g.battlefield.contains(&fresh));
    main_phase(&mut g, A);
    assert!(can(&mut g, A, a));
}
fn next(c: &Case) {
    let mut g = game();
    let ids = spells(&mut g, B);
    for _ in 0..2 {
        if c.id == 4715 {
            let i = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let src = g.move_object_by_effect(i, Zone::Battlefield).unwrap();
            queue(&mut g, vec![]);
            pop(&mut g);
            g.move_object_by_effect(src, Zone::Exile).unwrap();
        } else {
            spell(&mut g, &c.def, vec![], None);
            pop(&mut g);
        }
    }
    assert!(can(&mut g, B, ids[0]));
    for restricted in [true, false] {
        cleanup(&mut g);
        g.next_turn();
        main_phase(&mut g, B);
        assert_eq!(available(&mut g, ids), [!restricted, !restricted, true]);
        cleanup(&mut g);
        g.next_turn();
        main_phase(&mut g, A);
    }
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn animate(g: &mut GameState, id: ObjectId) {
    change(g, id, Modification::AddCardTypes(vec![Creature]));
    change(
        g,
        id,
        Modification::SetPowerToughness {
            power: 3.into(),
            toughness: 4.into(),
            sublayer: PtSublayer::Setting,
        },
    );
    g.remove_summoning_sickness(id);
}
fn lock(c: &Case) {
    let mut g = game();
    let x = witness(&mut g, if c.id == 327 { Artifact } else { Creature });
    if matches!(c.id, 57570 | 57572) {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let card = g.create_object_from_definition(&real("Tranquil Thicket"), B, Zone::Hand);
        for p in [A, B] {
            g.player_mut(p).unwrap().mana_pool.add(ManaSymbol::Green, 1);
        }
        assert!(allowed(&mut g, B, card).0);
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        let mut q = TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        put_triggers_on_stack_with_dm(
            &mut g,
            &mut q,
            &mut Pick {
                targets: vec![Target::Player(B)],
                named: false,
            },
        )
        .unwrap();
        pop(&mut g);
        assert_eq!(allowed(&mut g, B, x), (false, false));
        assert!(!allowed(&mut g, B, card).0);
        assert!(!allowed(&mut g, A, card).0);
        main_phase(&mut g, A);
        assert!(
            actions(&mut g, A)
                .iter()
                .any(|a| matches!(a,LegalAction::PlayLand{land_id,..} if *land_id==card))
        );
        return;
    }
    match c.id {
        8111 | 33419 => {
            let aura = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(x)));
            g.refresh_continuous_state().unwrap();
        }
        323 | 327 => {
            spell(&mut g, &c.def, vec![Target::Object(x)], Some(1));
            pop(&mut g);
            if c.id == 327 {
                animate(&mut g, x);
            }
        }
        15774 => {
            let i = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let src = g.move_object_by_effect(i, Zone::Battlefield).unwrap();
            queue(&mut g, vec![]);
            pop(&mut g);
            g.untap(src);
            let option = actions(&mut g, A)
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
                .unwrap();
            act(
                &mut g,
                A,
                option,
                &mut Pick {
                    targets: vec![Target::Object(x)],
                    named: false,
                },
            )
            .unwrap();
            pop(&mut g);
            assert!(g.is_tapped(x));
            g.untap(x);
            assert!(g.can_attack(x) && g.can_block(x));
        }
        69768 => {
            act(
                &mut g,
                B,
                LegalAction::ActivateAbility {
                    source: x,
                    ability_index: 0,
                },
                &mut Pick::default(),
            )
            .unwrap();
            let t = g.stack[0].target_id();
            spell(&mut g, &c.def, vec![Target::Object(t)], None);
            pop(&mut g);
            assert!(g.stack.is_empty());
            assert_eq!(g.players[1].life, 20);
        }
        _ => unreachable!(),
    }
    assert_eq!(allowed(&mut g, B, x), (false, matches!(c.id, 8111 | 33419)));
    if matches!(c.id, 69768 | 15774) {
        if c.id == 69768 {
            retained(&mut g, x);
            g.untap(x);
        }
        cleanup(&mut g);
        main_phase(&mut g, B);
        assert_eq!(allowed(&mut g, B, x), (true, true));
    } else {
        assert!(!g.can_attack(x) && !g.can_block(x));
        retained(&mut g, x);
    }
}
fn equinox(c: &Case) {
    // The same granted ability must counter a guaranteed destruction and allow
    // other spells to resolve. Each case starts with a fresh untapped land.
    for control in [true, false] {
        let mut g = game();
        let d = CardDefinitionBuilder::new(CardId::new(), "Plain")
            .card_types(vec![Land])
            .build();
        let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let aura = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(src)));
        g.refresh_continuous_state().unwrap();
        if control && c.id == 21101 {
            let mut cost = g.clone();
            let paid = cost.create_object_from_definition(&d, B, Zone::Battlefield);
            let harrow = cost.create_object_from_definition(&real("Harrow"), B, Zone::Hand);
            cost.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Green, 3);
            cast(&mut cost, B, harrow, vec![]);
            assert!(!cost.battlefield.contains(&paid));
            let card = cost.stack[0].object_id;
            let option = actions(&mut cost, A)
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
                .unwrap();
            act(
                &mut cost,
                A,
                option,
                &mut Pick {
                    targets: vec![Target::Object(card)],
                    named: false,
                },
            )
            .unwrap();
            pop(&mut cost);
            assert_eq!(cost.stack[0].object_id, card);
        }
        let mut targets = vec![];
        let destroy = Effect::destroy(ChooseSpec::SpecificObject(x));
        let b = CardDefinitionBuilder::new(CardId::new(), "Incoming").card_types(vec![Sorcery]);
        let incoming = if control {
            targets.push(Target::Object(x));
            real("Stone Rain")
        } else {
            match c.id {
                21099 => {
                    animate(&mut g, x);
                    b.with_spell_effect(vec![Effect::deal_damage(8, ChooseSpec::SpecificObject(x))])
                        .build()
                }
                21100 => {
                    let a = creature(&mut g, "Other", 2, 3);
                    let y = creature(&mut g, "Third", 2, 3);
                    targets = vec![Target::Object(x), Target::Object(a), Target::Object(y)];
                    real("Wild Swing")
                }
                21101 => CardDefinitionBuilder::new(CardId::new(), "Land eater")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(3, 3))
                    .with_trigger(
                        Trigger::this_enters_battlefield(),
                        vec![Effect::sacrifice(ObjectFilter::land(), 1)],
                    )
                    .build(),
                21102 => CardDefinitionBuilder::new(CardId::new(), "Indirect")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .with_trigger(Trigger::this_enters_battlefield(), vec![destroy])
                    .build(),
                21103 => probe(Instant),
                21104 => b
                    .with_spell_effect(vec![Effect::may(vec![destroy])])
                    .build(),
                21105 => {
                    targets.push(Target::Object(x));
                    real("Stone Rain")
                }
                _ => unreachable!(),
            }
        };
        let card = g.create_object_from_definition(&incoming, B, Zone::Stack);
        let mut e = StackEntry::new(card, B);
        if !targets.is_empty() {
            let req = reqs(
                &g,
                incoming.spell_effect.as_ref().unwrap(),
                B,
                Some(card),
                None,
            );
            e.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
            e.targets = targets;
        }
        g.push_to_stack(e);
        let option = actions(&mut g, A)
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
            .unwrap();
        act(
            &mut g,
            A,
            option,
            &mut Pick {
                targets: vec![Target::Object(card)],
                named: false,
            },
        )
        .unwrap();
        assert!(g.is_tapped(src));
        assert_eq!(g.stack.len(), 2);
        if !control && c.id == 21105 {
            change(&mut g, x, Modification::ChangeController(B));
        }
        pop(&mut g);
        assert_eq!(g.stack.len(), usize::from(!control));
        assert!(g.battlefield.contains(&x));
        if !control {
            assert_eq!(g.stack[0].object_id, card);
        }
    }
}
fn legend(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    for pip in c.def.card.mana_cost.as_ref().unwrap().pips() {
        let (s, n) = match pip[0] {
            ManaSymbol::X => (ManaSymbol::Colorless, 2),
            ManaSymbol::Generic(n) => (ManaSymbol::Colorless, n as u32),
            s => (s, 1),
        };
        g.player_mut(A).unwrap().mana_pool.add(s, n);
    }
    let target = creature(&mut g, "Ordinary", 3, 3);
    let card = CardDefinitionBuilder::new(CardId::new(), "Relic")
        .card_types(vec![Artifact])
        .supertypes(vec![Supertype::Legendary])
        .build();
    g.create_object_from_definition(&card, A, Zone::Battlefield);
    assert!(!can(&mut g, A, id));
    let leader = CardDefinitionBuilder::new(CardId::new(), "Leader")
        .card_types(vec![Creature])
        .supertypes(vec![Supertype::Legendary])
        .power_toughness(PowerToughness::fixed(1, 1))
        .build();
    let commander = g.create_object_from_definition(&leader, A, Zone::Battlefield);
    let mut alternate = g.clone();
    alternate
        .move_object_by_effect(commander, Zone::Exile)
        .unwrap();
    let pw = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![Planeswalker])
        .supertypes(vec![Supertype::Legendary])
        .loyalty(4)
        .build();
    alternate.create_object_from_definition(&pw, A, Zone::Battlefield);
    assert!(can(&mut alternate, A, id));
    let recovery = g.create_object_from_definition(
        &leader,
        A,
        if c.id == 35838 {
            Zone::Library
        } else {
            Zone::Graveyard
        },
    );
    let key = g.object(recovery).unwrap().stable_id;
    if c.id == 35838 {
        g.create_object_from_definition(&probe(Instant), A, Zone::Library);
    }
    let targets = match c.id {
        35052 => vec![Target::Player(B)],
        36043 => vec![Target::Player(A), Target::Object(target)],
        76373 => vec![Target::Object(recovery), Target::Object(target)],
        _ => vec![],
    };
    cast(&mut g, A, id, targets);
    g.move_object_by_effect(commander, Zone::Exile).unwrap();
    assert_eq!(g.stack.len(), 1);
    pop(&mut g);
    if matches!(c.id, 35838 | 50151 | 76373) {
        assert!(
            g.battlefield
                .contains(&g.find_object_by_stable_id(key).unwrap())
        );
    }
    if matches!(c.id, 36043 | 71825 | 76373) {
        assert!(!g.battlefield.contains(&target));
    }
    if c.id == 35052 {
        assert_eq!(g.players[1].life, 18);
    }
}
fn incoming(creature_spell: bool, un: bool, targeted: bool) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Incoming")
        .card_types(vec![if creature_spell { Creature } else { Instant }])
        .mana_cost(ManaCost::from_generic(3));
    if un {
        b = b.with_ability(
            Ability::static_ability(StaticAbility::uncounterable()).in_zones(vec![Zone::Stack]),
        );
    }
    if creature_spell {
        b.power_toughness(PowerToughness::fixed(2, 4)).build()
    } else {
        b.with_spell_effect(vec![if targeted {
            Effect::tap(ChooseSpec::target_creature())
        } else {
            Effect::gain_life(3)
        }])
        .build()
    }
}
fn counter(c: &Case) {
    for un in [false, true] {
        let mut g = game();
        let witness = creature(&mut g, "Witness", 3, 4);
        let targeted = matches!(c.id, 31126 | 36336);
        let d = incoming(matches!(c.id, 16707 | 21388 | 21389), un, targeted);
        if c.id == 21389 {
            let test = g.create_object_from_definition(&c.def, A, Zone::Hand);
            super::myriad::fund(&mut g, "uu");
            assert!(!can(&mut g, A, test));
        }
        let mut extras = vec![];
        let mut original = None;
        match c.id {
            13537 | 51169 => {
                for zone in [Zone::Hand, Zone::Graveyard, Zone::Library] {
                    let id = g.create_object_from_definition(&d, B, zone);
                    extras.push(g.object(id).unwrap().stable_id);
                }
            }
            16870 | 50908 | 13549 | 52930 => {
                let card = g.create_object_from_definition(
                    &probe(Instant),
                    A,
                    if c.id == 52930 {
                        Zone::Hand
                    } else {
                        Zone::Graveyard
                    },
                );
                original = Some((card, g.object(card).unwrap().stable_id));
            }
            31126 | 36336 => {
                g.create_object_from_definition(&probe(Instant), A, Zone::Library);
            }
            50710 | 23061 => {
                for _ in 0..2 {
                    g.create_object_from_definition(&probe(Instant), B, Zone::Library);
                }
            }
            24612 => {
                g.create_object_from_definition(&probe(Creature), B, Zone::Hand);
            }
            29319 => {
                g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            }
            _ => (),
        }
        let id = g.create_object_from_definition(&d, B, Zone::Stack);
        let key = g.object(id).unwrap().stable_id;
        let mut e = StackEntry::new(id, B);
        if targeted {
            e = e.with_targets(vec![Target::Object(witness)]);
        }
        g.push_to_stack(e);
        let mut targets = vec![Target::Object(id)];
        if matches!(c.id, 16870 | 50908) {
            targets.push(Target::Object(original.unwrap().0));
        }
        if matches!(c.id, 21388 | 21389) {
            targets.push(Target::Object(witness));
        }
        if c.id == 23061 {
            let a = g.create_object_from_definition(&c.def, A, Zone::Hand);
            g.move_object_by_effect(a, Zone::Battlefield).unwrap();
            queue(&mut g, targets);
        } else if c.id == 29319 {
            spell(&mut g, &real("Counterspell"), targets, None);
        } else {
            spell(&mut g, &c.def, targets, None);
        }
        assert_eq!(g.stack.len(), 2);
        if c.id == 21389 && !un {
            let mut no_spell = g.clone();
            no_spell.push_to_stack(StackEntry::ability(
                witness,
                A,
                vec![Effect::counter(ChooseSpec::SpecificObject(id))],
            ));
            pop(&mut no_spell);
            pop(&mut no_spell);
            assert_eq!(
                no_spell.counter_count(witness, CounterType::PlusOnePlusOne),
                1
            );
            let mut no_creature = g.clone();
            no_creature
                .move_object_by_effect(witness, Zone::Exile)
                .unwrap();
            pop(&mut no_creature);
            assert!(no_creature.stack.is_empty());
        }
        pop(&mut g);
        let live = g.find_object_by_stable_id(key).unwrap();
        let z = g.object(live).unwrap().zone;
        if c.id == 25664 {
            assert_eq!(z, Zone::Exile);
            continue;
        }
        if c.id == 29319 && !un {
            assert_ne!(z, Zone::Graveyard);
            assert!(!g.stack.iter().any(|e| e.object_id == id));
            continue;
        }
        assert_eq!(
            z,
            if un {
                Zone::Stack
            } else {
                match c.id {
                    16707 => Zone::Battlefield,
                    13537 | 51169 | 16870 => Zone::Exile,
                    _ => Zone::Graveyard,
                }
            }
        );
        match c.id {
            13537 | 51169 => {
                for k in extras {
                    assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
                }
            }
            13549 | 52930 => {
                let new = g.find_object_by_stable_id(original.unwrap().1).unwrap();
                assert_eq!(g.stack.last().unwrap().object_id, new);
                pop(&mut g);
                assert_eq!(g.players[0].life, 21);
            }
            16707 => {
                if un {
                    pop(&mut g);
                }
                let x = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(g.current_controller(x), Some(if un { B } else { A }));
            }
            16870 | 50908 => assert!(
                g.players[0]
                    .library
                    .contains(&g.find_object_by_stable_id(original.unwrap().1).unwrap())
            ),
            21388 | 21389 => assert_eq!(g.counter_count(witness, CounterType::PlusOnePlusOne), 1),
            23061 => {
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&i| g.is_face_down(i) && g.current_controller(i) == Some(B))
                        .count(),
                    1
                );
                assert!(g.players[1].library.is_empty());
            }
            24612 => {
                assert_eq!(g.players[1].hand.len(), usize::from(un));
                assert_eq!(g.battlefield.len(), if un { 1 } else { 2 });
            }
            29319 => {
                pop(&mut g);
                assert_eq!(g.players[1].life, 23);
            }
            31126 | 36336 => {
                assert_eq!(g.players[0].hand.len(), 1);
                if un {
                    pop(&mut g);
                }
                assert_eq!(g.is_tapped(witness), un);
            }
            48503 | 53097 => {
                if un {
                    pop(&mut g);
                }
                main_phase(&mut g, B);
                let ids = spells(&mut g, B);
                assert_eq!(available(&mut g, ids), [false, false, c.id == 48503]);
                cleanup(&mut g);
                main_phase(&mut g, B);
                assert_eq!(available(&mut g, ids), [true; 3]);
            }
            50710 => {
                assert!(g.players[1].library.is_empty());
                assert_eq!(g.players[1].graveyard.len(), if un { 2 } else { 3 });
            }
            _ => unreachable!(),
        }
    }
}
fn special(c: &Case) {
    for variant in [false, true] {
        let mut g = game();
        match c.id {
            3238 => {
                let other = g.create_object_from_definition(&probe(Instant), A, Zone::Hand);
                assert!(can(&mut g, A, other));
                let archon = g.create_object_from_definition(&c.def, A, Zone::Hand);
                if variant {
                    super::myriad::fund(&mut g, "2w");
                    cast(&mut g, A, archon, vec![]);
                    pop(&mut g);
                } else {
                    let one = g.create_object_from_definition(&probe(Instant), A, Zone::Hand);
                    cast(&mut g, A, one, vec![]);
                    pop(&mut g);
                    g.move_object_by_effect(archon, Zone::Battlefield).unwrap();
                }
                assert!(!can(&mut g, A, other));
                let b = g.create_object_from_definition(&probe(Instant), B, Zone::Hand);
                assert!(can(&mut g, B, b));
            }
            14571 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Flash")
                    .card_types(vec![Creature])
                    .flash()
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .mana_cost(ManaCost::from_generic(2))
                    .build();
                let hand = g.create_object_from_definition(&d, B, Zone::Hand);
                g.player_mut(B)
                    .unwrap()
                    .mana_pool
                    .add(ManaSymbol::Colorless, 2);
                cast(&mut g, B, hand, vec![]);
                let src = g.stack[0].object_id;
                if variant {
                    g.create_object_from_definition(&c.def, B, Zone::Battlefield);
                }
                assert_eq!(g.players[1].mana_pool.total(), 0);
                spell(
                    &mut g,
                    &real("Counterspell"),
                    vec![Target::Object(src)],
                    None,
                );
                pop(&mut g);
                assert_eq!(g.stack.len(), usize::from(variant));
            }
            39941 => {
                let force = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                let d = incoming(false, variant, false);
                let hand = g.create_object_from_definition(&d, B, Zone::Hand);
                g.player_mut(B)
                    .unwrap()
                    .mana_pool
                    .add(ManaSymbol::Colorless, 3);
                cast(&mut g, B, hand, vec![]);
                assert_eq!(g.stack.len(), 2);
                if !variant {
                    let s = g.stack[0].object_id;
                    spell(&mut g, &real("Counterspell"), vec![Target::Object(s)], None);
                    pop(&mut g);
                }
                pop(&mut g);
                assert!(!g.battlefield.contains(&force));
                assert_eq!(g.stack.len(), usize::from(variant));
            }
            42881 => {
                let d = if variant {
                    c.def.clone()
                } else {
                    incoming(true, false, false)
                };
                let src = g.create_object_from_definition(&d, B, Zone::Stack);
                g.push_to_stack(StackEntry::new(src, B).with_x(2));
                for _ in 0..2 {
                    g.create_object_from_definition(&probe(Instant), B, Zone::Library);
                }
                spell(
                    &mut g,
                    &real("Psychic Strike"),
                    vec![Target::Object(src)],
                    None,
                );
                pop(&mut g);
                assert!(g.players[1].library.is_empty());
                assert_eq!(g.stack.len(), usize::from(variant));
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "abeyance" => abeyance(c),
        "name" => named(c),
        "lock" => lock(c),
        "next" => next(c),
        "equinox" => equinox(c),
        "legend" => legend(c),
        "counter" => counter(c),
        _ => special(c),
    }
}
