//! Resolve the actual cipher card, then exercise its granted combat trigger.
use super::*;
use ironsmith::{
    Ability, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaSymbol, PriorityLoopState,
    PriorityResponse, StackEntry, StaticAbility, Step, Subtype, Supertype, Target, TriggerEvent,
    TriggerQueue, Until, check_triggers,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, build_target_assignments,
        check_and_apply_sbas, extract_target_requirements_from_program_with_modes,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
};
const C: PlayerId = PlayerId(2);
struct Encode {
    host: ObjectId,
    noncreature: ObjectId,
}
impl DecisionMaker for Encode {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept && c.description.to_lowercase().contains("encode")
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.description.to_lowercase().contains("encode") {
            assert!(
                !c.candidates
                    .iter()
                    .any(|x| x.legal && x.id == self.noncreature)
            );
            assert!(c.candidates.iter().any(|x| x.legal && x.id == self.host));
            vec![self.host]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
}
struct No;
impl DecisionMaker for No {}
fn resolve(g: &mut GameState, dm: &mut dyn DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete()
}
fn hit(g: &GameState, id: ObjectId, p: PlayerId, combat: bool) -> TriggerQueue {
    let e = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            id,
            DamageTarget::Player(p),
            1,
            combat,
            if combat {
                EventCause::combat_damage(id)
            } else {
                EventCause::effect()
            },
        ),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    for t in check_triggers(g, &e) {
        if t.source == id {
            q.add(t)
        }
    }
    q
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn cipher(c: &Case) {
    let key = c.scenario.as_str();
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    let body = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let host_def = CardDefinitionBuilder::new(CardId::new(), "Shrouded courier")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .with_ability(Ability::static_ability(StaticAbility::shroud()))
        .build();
    let host = g.create_object_from_definition(&host_def, A, Zone::Battlefield);
    let rock = CardDefinitionBuilder::new(CardId::new(), "Inert artifact")
        .card_types(vec![CardType::Artifact])
        .build();
    let noncreature = g.create_object_from_definition(&rock, A, Zone::Battlefield);
    let instant = CardDefinitionBuilder::new(CardId::new(), "Instant")
        .card_types(vec![CardType::Instant])
        .build();
    for p in [B, C, A] {
        for _ in 0..3 {
            g.create_object_from_definition(&body, p, Zone::Battlefield);
            g.create_object_from_definition(&body, p, Zone::Graveyard);
            g.create_object_from_definition(&instant, p, Zone::Graveyard);
            g.create_object_from_definition(&rock, p, Zone::Library);
        }
        g.create_object_from_definition(&rock, p, Zone::Hand);
    }
    let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let stable = g.object(spell).unwrap().stable_id;
    let req = extract_target_requirements_from_program_with_modes(
        &g,
        c.def.spell_effect.as_ref().unwrap(),
        A,
        Some(spell),
        None,
    );
    let mut targets = Vec::new();
    for r in &req {
        let mut choices = r.legal_targets.clone();
        choices.sort_by_key(|t| *t != Target::Player(B));
        for t in choices
            .into_iter()
            .filter(|t| !targets.contains(t))
            .take(r.min_targets)
            .collect::<Vec<_>>()
        {
            targets.push(t)
        }
    }
    assert!(!targets.contains(&Target::Object(host)));
    let mut entry = StackEntry::new(spell, A).with_targets(targets);
    entry.target_assignments = build_target_assignments(&req, &entry.targets, 0).unwrap();
    g.push_to_stack(entry);
    assert!(g.get_imprinted_cards(host).is_empty());
    if key == "counter" {
        g.push_to_stack(StackEntry::ability(
            host,
            A,
            vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
        ));
        resolve(&mut g, &mut First);
        assert!(g.stack.is_empty() && g.get_imprinted_cards(host).is_empty());
        assert_eq!(
            g.object(g.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            Zone::Graveyard
        );
        assert!(hit(&g, host, B, true).is_empty());
        return;
    }
    resolve(&mut g, &mut Encode { host, noncreature });
    assert!(g.stack.is_empty());
    let exiled = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(exiled).unwrap().zone, Zone::Exile);
    assert_eq!(g.get_imprinted_cards(host), &[exiled]);
    assert!(hit(&g, host, B, false).is_empty());
    assert_eq!(
        hit(&g, host, B, true).entries.len(),
        1,
        "encoded combat trigger"
    );
    match key {
        "encode" | "shroud" | "creature" => assert!(g.get_imprinted_cards(noncreature).is_empty()),
        "leave" => {
            let away = g.move_object_by_effect(host, Zone::Exile).unwrap();
            let back = g.move_object_by_effect(away, Zone::Battlefield).unwrap();
            assert!(g.get_imprinted_cards(back).is_empty());
            assert!(hit(&g, back, B, true).is_empty());
        }
        "remove" => {
            change(&mut g, host, Modification::RemoveAllAbilities);
            assert!(hit(&g, host, B, true).is_empty());
            assert_eq!(g.get_imprinted_cards(host), &[exiled]);
            ironsmith::turn::execute_cleanup_step(&mut g);
            assert_eq!(hit(&g, host, B, true).entries.len(), 1);
        }
        "steal" | "two" | "timing" | "exile" | "decline" => {
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::CombatDamage);
            let controller = if key == "steal" {
                change(&mut g, host, Modification::ChangeController(B));
                B
            } else {
                A
            };
            let mut q = hit(&g, host, C, true);
            if key == "two" {
                for e in hit(&g, host, B, true).entries {
                    q.add(e)
                }
            }
            let count = if key == "two" { 2 } else { 1 };
            assert_eq!(q.entries.len(), count);
            assert!(q.entries.iter().all(|e| e.controller == controller));
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), count);
            if key == "decline" {
                resolve(&mut g, &mut No);
                check_and_apply_sbas(&mut g, &mut q).unwrap();
                assert!(g.stack.is_empty());
                assert_eq!(g.turn_store.turn_history.spells_cast_by_player(A), 0);
                assert!(
                    !ironsmith::compute_legal_actions(&g, A).unwrap().iter().any(
                        |a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==exiled)
                    )
                );
            } else {
                for i in 0..count {
                    resolve(&mut g, &mut First);
                    let cast = g
                        .stack
                        .last()
                        .expect("cast the encoded copy as trigger resolves");
                    assert!(!cast.is_ability);
                    assert_eq!(cast.controller, controller);
                    assert_ne!(cast.object_id, exiled);
                    let obj = g.object(cast.object_id).unwrap();
                    assert_eq!(obj.name.as_str(), c.def.card.name.as_str());
                    assert_eq!(
                        g.turn_store.turn_history.latest_cast_zone(obj.stable_id),
                        Some(Zone::Exile)
                    );
                    if i + 1 < count {
                        // Remove the first copy before resolving the other trigger.
                        let copied = cast.object_id;
                        g.push_to_stack(StackEntry::ability(
                            host,
                            A,
                            vec![Effect::counter(ChooseSpec::SpecificObject(copied))],
                        ));
                        resolve(&mut g, &mut First);
                    }
                }
            }
        }
        _ => panic!("unexpected cipher scenario"),
    }
    assert!(g.exile.contains(&exiled));
}

fn typed(c: &Case, kinds: &str) {
    let kinds = kinds.split(':').collect::<Vec<_>>();
    for (index, kind) in kinds.iter().enumerate() {
        let mut g = game();
        let start = CardDefinitionBuilder::new(CardId::new(), "Matching result");
        let choice = match *kind {
            "artifact land" => start.card_types(vec![CardType::Artifact, CardType::Land]),
            "basic land" => start
                .card_types(vec![CardType::Land])
                .supertypes(vec![Supertype::Basic]),
            "wizard" => start
                .card_types(vec![CardType::Creature])
                .subtypes(vec![Subtype::Wizard])
                .power_toughness(PowerToughness::fixed(1, 1)),
            "artifact" => start.card_types(vec![CardType::Artifact]),
            other => start
                .card_types(vec![CardType::Land])
                .subtypes(vec![match other {
                    "mountain" => Subtype::Mountain,
                    "forest" => Subtype::Forest,
                    "plains" => Subtype::Plains,
                    "swamp" => Subtype::Swamp,
                    "island" => Subtype::Island,
                    _ => unreachable!(),
                }]),
        }
        .build();
        let found = g.create_object_from_definition(&choice, A, Zone::Library);
        let stable = g.object(found).unwrap().stable_id;
        let miss = CardDefinitionBuilder::new(CardId::new(), "Top sorcery")
            .card_types(vec![CardType::Sorcery])
            .build();
        g.create_object_from_definition(&miss, A, Zone::Library);
        let card = g.create_object_from_definition(&c.def, A, Zone::Hand);
        for pip in [
            ManaSymbol::Red,
            ManaSymbol::Blue,
            ManaSymbol::White,
            ManaSymbol::Green,
            ManaSymbol::Black,
        ] {
            g.player_mut(A).unwrap().mana_pool.add(pip, 1);
        }
        let mut actions = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .filter(|x| matches!(x,LegalAction::ActivateAbility{source,..} if *source==card))
            .collect::<Vec<_>>();
        actions.sort_by_key(|x| match x {
            LegalAction::ActivateAbility { ability_index, .. } => *ability_index,
            _ => unreachable!(),
        });
        // The search rulings concern the resulting land and card draw.
        // Only the separate announcement ruling requires distinct choices
        // before resolution. A merged search can satisfy the former tests.
        if c.comment
            .to_lowercase()
            .starts_with("you may only activate one landcycling ability")
        {
            assert_eq!(
                actions.len(),
                kinds.len(),
                "choose landcycling type on activation"
            );
        }
        let selected = if actions.len() == 1 { 0 } else { index };
        let mut st = PriorityLoopState::new(g.players_in_game());
        let mut q = TriggerQueue::new();
        let mut progress = apply_priority_response_with_dm(
            &mut g,
            &mut q,
            &mut st,
            &PriorityResponse::PriorityAction(actions[selected].clone()),
            &mut First,
        )
        .unwrap();
        for _ in 0..20 {
            if st.pending_activation.is_none() {
                break;
            }
            let GameProgress::NeedsDecisionCtx(ctx) = progress else {
                panic!("cycling halted")
            };
            progress =
                apply_decision_context_with_dm(&mut g, &mut q, &mut st, &ctx, &mut First).unwrap();
        }
        assert!(st.pending_activation.is_none());
        assert_eq!(g.stack.len(), 1);
        assert!(g.player(A).unwrap().hand.is_empty());
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        resolve(&mut g, &mut First);
        assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 0);
        let p = g.player(A).unwrap();
        assert_eq!(p.hand.len(), 1);
        assert_eq!(g.object(p.hand[0]).unwrap().stable_id, stable);
        assert_eq!(p.library.len(), 1);
    }
}
pub(super) fn run(c: &Case) {
    if let Some(kinds) = c.scenario.strip_prefix("type:") {
        typed(c, kinds)
    } else if matches!(c.scenario.as_str(), "no_target" | "observe") {
        super::madness::run(&Case {
            id: c.id,
            scenario: if c.scenario == "observe" {
                "observe"
            } else {
                "no_creature"
            }
            .into(),
            name: c.name.clone(),
            comment: c.comment.clone(),
            subject: Subject {
                def: c.def.clone(),
                faces: c.faces.clone(),
            },
            accessed: Default::default(),
        });
    } else {
        cipher(c)
    }
}
