//! Test printed abilities through legal actions, resolution and spending permissions.
use super::*;
use ironsmith::{
    AbilityKind, ColorSet, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol as M,
    PriorityLoopState, PriorityResponse, StackEntry, Subtype, Supertype, Target, TriggerQueue,
    Until,
    ability::ActivatedAbilityRuntimeExt,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    costs::PaymentReason,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::BooleanContext,
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    special_actions::perform_activate_mana_ability,
};
fn card(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn mana(g: &mut GameState, id: ObjectId, which: usize) {
    let index = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(x) if x.is_runtime_mana_ability(g, id, A) => Some(i),
            _ => None,
        })
        .nth(which)
        .expect("must be a mana ability");
    let height = g.stack.len();
    let legal = ironsmith::compute_legal_actions(g, A).unwrap();
    assert!(
        legal.contains(&LegalAction::ActivateManaAbility {
            source: id,
            ability_index: index
        }),
        "missing mana action on {:?}, expected index {index}, legal actions {legal:?}",
        g.current_name(id)
    );
    perform_activate_mana_ability(g, A, id, index, &mut First).unwrap();
    assert_eq!(
        g.stack.len(),
        height,
        "mana ability must resolve immediately"
    );
}
fn ordinary_with_target(g: &mut GameState, id: ObjectId, target: Option<ObjectId>) {
    let act = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
        .expect("ordinary activation");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut p = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(act),
        &mut First,
    )
    .unwrap();
    for _ in 0..15 {
        if state.pending_activation.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = p else {
            panic!("activation stalled")
        };
        if let Some(t) = target
            && matches!(
                &ctx,
                ironsmith::decisions::context::DecisionContext::Targets(_)
            )
        {
            p = apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::Targets(vec![Target::Object(t)]),
                &mut First,
            )
            .unwrap();
        } else {
            p = apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, &mut First).unwrap();
        }
    }
    assert!(state.pending_activation.is_none());
    assert_eq!(g.stack.len(), 1);
    assert!(g.stack[0].is_ability);
}
fn pending(g: &mut GameState, src: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|t| t.source == src);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn castable(g: &GameState, id: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
fn probe(kind: CardType, symbol: M) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Test card")
        .card_types(vec![kind])
        .mana_cost(ManaCost::from_symbols(vec![symbol]));
    if kind == CardType::Creature {
        d = d
            .power_toughness(PowerToughness::fixed(5, 5))
            .subtypes(vec![Subtype::Elf]);
    }
    d.build()
}
struct Accept(ObjectId);
impl DecisionMaker for Accept {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        assert!(
            c.candidates
                .iter()
                .filter(|x| x.legal)
                .all(|x| g.object(x.id).unwrap().zone == Zone::Hand)
        );
        if c.candidates.iter().any(|x| x.id == self.0 && x.legal) {
            vec![self.0]
        } else {
            First.decide_objects(g, c)
        }
    }
}
fn cauldron(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let charge = CounterType::Charge;
    if c.id == 32068 {
        g.add_counters(src, charge, 1);
        mana(&mut g, src, 0);
        assert_eq!(g.counter_count(src, charge), 0);
        return;
    }
    let multiple = matches!(c.id, 32062 | 32063 | 32066);
    let mut exiled = vec![];
    let mut test = probe(
        CardType::Sorcery,
        M::Generic(if c.id == 32071 { 2 } else { 1 }),
    );
    if c.id == 32070 {
        test.additional_cost = ironsmith::TotalCost::mana(ManaCost::from_generic(1));
    }
    let outside = g.create_object_from_definition(&test, A, Zone::Graveyard);
    for i in 0..if multiple { 2 } else { 1 } {
        let hand = g.create_object_from_definition(&test, A, Zone::Hand);
        let stable = g.object(hand).unwrap().stable_id;
        let program = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(t) => Some(t.effects.clone()),
                _ => None,
            })
            .unwrap();
        let mut paid = ironsmith::player::ManaPool::default();
        paid.red = match c.id {
            32072 => 0,
            32069 | 32070 => 2,
            _ => 1,
        };
        if c.id == 32069 {
            paid.colorless = 2;
        }
        let mut entry =
            StackEntry::ability(src, A, program).with_mana_spent_on_activation(paid.clone());
        entry.x_value = Some(if c.id == 32069 { 6 } else { paid.total() });
        g.untap(src);
        g.tap(src);
        g.push_to_stack(entry);
        assert_eq!(g.object(hand).unwrap().zone, Zone::Hand);
        if c.id == 32065 {
            let mut countered = g.clone();
            countered.stack.pop().unwrap();
            assert_eq!(countered.object(hand).unwrap().zone, Zone::Hand);
            assert_eq!(countered.counter_count(src, charge), 0);
        }
        resolve_stack_entry_with(&mut g, &mut Accept(hand))
            .unwrap()
            .expect_complete();
        let id = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(id).unwrap().zone, Zone::Exile);
        assert_eq!(g.object(outside).unwrap().zone, Zone::Graveyard);
        assert_eq!(g.counter_count(src, charge), 1);
        exiled.push(id);
        if (multiple && i == 0) || matches!(c.id, 32063 | 32067 | 32069 | 32070 | 32071 | 32072) {
            g.untap(src);
            if c.id == 32067 {
                g.add_counters(src, charge, 1);
            }
            mana(&mut g, src, 0);
            assert_eq!(g.counter_count(src, charge), u32::from(c.id == 32067));
            assert_eq!(g.player(A).unwrap().mana_pool.red, paid.red);
            assert_eq!(g.player(A).unwrap().mana_pool.colorless, paid.colorless);
            if multiple && i == 0 {
                g.empty_mana_pools().unwrap();
            }
        }
    }
    let id = *exiled.last().unwrap();
    match c.id {
        32062 | 32066 => {
            g.player_mut(A).unwrap().mana_pool.blue = 1;
            for x in exiled {
                assert!(castable(&g, x));
            }
        }
        32063 => {
            assert!(castable(&g, id));
            assert!(!castable(&g, exiled[0]));
        }
        32064 | 32073 | 32074 => {
            if c.id == 32064 {
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
                assert!(!castable(&g, id));
            }
            g.player_mut(A).unwrap().mana_pool.blue = 1;
            assert!(castable(&g, id));
            if c.id == 32073 {
                g.turn.active_player = B;
                assert!(!castable(&g, id));
            }
        }
        32070 => {
            // Exercise both the legal proposal and the completed payment
            // with restricted mana and with ordinary mana.
            let pay_both = |mut h: GameState| {
                let act = ironsmith::compute_legal_actions(&h, A).unwrap()
                    .into_iter()
                    .find(|a| matches!(a, LegalAction::CastSpell { spell_id, .. } if *spell_id == id))
                    .expect("cast from exile");
                let mut state = PriorityLoopState::new(h.players_in_game());
                let mut q = TriggerQueue::new();
                let mut p = apply_priority_response_with_dm(
                    &mut h, &mut q, &mut state, &PriorityResponse::PriorityAction(act), &mut First,
                ).unwrap();
                for _ in 0..16 {
                    if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
                        break;
                    }
                    let GameProgress::NeedsDecisionCtx(ctx) = p else {
                        panic!("cast payment stalled")
                    };
                    p = apply_decision_context_with_dm(&mut h, &mut q, &mut state, &ctx, &mut First)
                        .unwrap();
                }
                assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
                assert_eq!(h.stack.len(), 1);
                assert!(!h.stack[0].is_ability);
                assert_eq!(h.player(A).unwrap().mana_pool.total(), 0);
            };
            let unrelated = g.create_object_from_definition(&test, A, Zone::Hand);
            assert!(!castable(&g, unrelated));
            assert!(castable(&g, id));
            pay_both(g.clone());
            g.empty_mana_pools().unwrap();
            g.player_mut(A).unwrap().mana_pool.blue = 1;
            assert!(!castable(&g, id));
            g.player_mut(A).unwrap().mana_pool.blue = 2;
            assert!(castable(&g, id));
            pay_both(g);
        }
        32071 => {
            assert!(!castable(&g, id));
            g.player_mut(A).unwrap().mana_pool.blue = 1;
            assert!(castable(&g, id));
        }
        _ => (),
    }
}
fn dawn(c: &Case) {
    let mut g = game();
    let land = CardDefinitionBuilder::new(CardId::new(), "Snow land")
        .card_types(vec![CardType::Land])
        .supertypes(vec![Supertype::Snow])
        .subtypes(vec![Subtype::Island])
        .build();
    let artifact = probe(CardType::Artifact, M::Blue);
    let thing = g.create_object_from_definition(&artifact, A, Zone::Battlefield);
    if c.id == 10423 {
        let x = g.new_object_id();
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                x,
                A,
                EffectTarget::Specific(thing),
                Modification::SetColors(ColorSet::RED),
            )
            .until(Until::EndOfTurn),
        );
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_colors(thing), Some(ColorSet::RED));
    }
    if c.id == 10427 {
        g.player_mut(A).unwrap().mana_pool.green = 1;
    }
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
    match c.id {
        10420 | 10424 | 10429 => {
            for z in [
                Zone::Hand,
                Zone::Graveyard,
                Zone::Exile,
                Zone::Library,
                Zone::Battlefield,
            ] {
                let id = g.create_object_from_definition(&land, A, z);
                let normal = g.create_object_from_definition(&card("Island", "island"), A, z);
                g.refresh_continuous_state().unwrap();
                assert_eq!(
                    g.current_subtypes(id).unwrap(),
                    vec![if z == Zone::Battlefield {
                        Subtype::Plains
                    } else {
                        Subtype::Island
                    }]
                );
                assert!(g.current_has_supertype(id, Supertype::Snow));
                assert!(!g.current_has_supertype(normal, Supertype::Snow));
            }
        }
        10421 | 10423 | 10426 => {
            let late = g.create_object_from_definition(&artifact, A, Zone::Battlefield);
            let hand = g.create_object_from_definition(&artifact, A, Zone::Hand);
            g.refresh_continuous_state().unwrap();
            for x in [thing, late, hand] {
                assert_eq!(g.current_colors(x), Some(ColorSet::WHITE));
                assert_eq!(
                    g.current_characteristics(x).unwrap().mana_cost.as_deref(),
                    Some(&ManaCost::from_symbols(vec![M::Blue]))
                );
            }
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_colors(late), Some(ColorSet::BLUE));
        }
        10427 | 10430 => {
            if c.id == 10430 {
                let elf = g.create_object_from_definition(
                    &card("Llanowar Elves", "llanowar-elves"),
                    A,
                    Zone::Battlefield,
                );
                g.remove_summoning_sickness(elf);
                mana(&mut g, elf, 0);
            }
            assert_eq!(g.player(A).unwrap().mana_pool.green, 1);
            for (symbol, can) in [
                (M::Green, false),
                (M::White, false),
                (M::Colorless, true),
                (M::Generic(1), true),
            ] {
                let id = g.create_object_from_definition(
                    &probe(CardType::Sorcery, symbol),
                    A,
                    Zone::Stack,
                );
                assert_eq!(
                    g.can_pay_mana_cost_with_reason(
                        A,
                        Some(id),
                        &ManaCost::from_symbols(vec![symbol]),
                        0,
                        PaymentReason::CastSpell
                    ),
                    can
                );
            }
        }
        10431 => {
            for p in [A, B] {
                let x = g.create_object_from_definition(
                    &card("Sejiri Refuge", "sejiri-refuge"),
                    p,
                    Zone::Hand,
                );
                let etb = g
                    .move_object_with_etb_processing(x, Zone::Battlefield)
                    .unwrap();
                assert!(!etb.pending && etb.programs.is_empty());
                let ironsmith::events::processing::EventOutcome::Proceed(entry) = etb.original
                else {
                    panic!("Sejiri Refuge did not enter")
                };
                assert_eq!(g.is_tapped(entry.new_id), p == B);
            }
        }
        _ => unreachable!(),
    }
}
fn activate(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(src);
    g.untap(src);
    let elf = probe(CardType::Creature, M::White);
    let (which, pay, output) = match c.id {
        1537 => {
            let x = g.create_object_from_definition(&elf, A, Zone::Hand);
            g.move_object_by_effect(x, Zone::Battlefield).unwrap();
            (0, 0, 5)
        }
        7548 => {
            g.create_object_from_definition(&elf, A, Zone::Hand);
            g.player_mut(A).unwrap().mana_pool.black = 1;
            (0, 0, 3)
        }
        12146 => (0, 4, 5),
        12476 => {
            let x = g.create_object_from_definition(&elf, A, Zone::Battlefield);
            g.set_as_commander(x, A);
            (1, 0, 1)
        }
        18000 => (0, 5, 4),
        45951 | 46023 => {
            for m in [M::White, M::Blue, M::Black, M::Red, M::Green] {
                g.create_object_from_definition(
                    &probe(CardType::Creature, m),
                    A,
                    Zone::Battlefield,
                );
            }
            if c.id == 45951 { (1, 2, 1) } else { (0, 0, 1) }
        }
        62372 | 65392 => {
            g.create_object_from_definition(&elf, A, Zone::Battlefield);
            (1, if c.id == 62372 { 5 } else { 1 }, 1)
        }
        41902 | 55453 => {
            let d = if c.id == 41902 {
                probe(CardType::Artifact, M::Generic(1))
            } else {
                elf
            };
            let id = g.create_object_from_definition(&d, A, Zone::Hand);
            let index=g.current_abilities(src).unwrap().iter().position(|a|matches!(&a.kind,AbilityKind::Activated(x) if x.is_runtime_mana_ability(&g,src,A))).unwrap();
            perform_activate_mana_ability(&mut g, A, src, index, &mut Accept(id)).unwrap();
            assert!(g.stack.is_empty() && g.is_tapped(src));
            assert_eq!(
                g.player(A).unwrap().mana_pool.total(),
                if c.id == 41902 { 2 } else { 1 }
            );
            return;
        }
        _ => unreachable!(),
    };
    g.player_mut(A).unwrap().mana_pool.colorless = pay;
    mana(&mut g, src, which);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), output);
}
fn tapped(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.id == 5228 {
        g.tap(src);
    }
    let d = if c.id == 4844 {
        card("Llanowar Elves", "llanowar-elves")
    } else {
        card("Forest", "forest")
    };
    let land = g.create_object_from_definition(&d, A, Zone::Battlefield);
    g.remove_summoning_sickness(land);
    mana(&mut g, land, 0);
    pending(&mut g, src);
    assert!(g.stack.is_empty());
    assert_eq!(g.player(A).unwrap().mana_pool.green, 2);
    if c.id == 47495 {
        assert_eq!(g.player(A).unwrap().life, 19);
    }
}
fn stacked(c: &Case) {
    let mut g = game();
    let landfall = c.scenario == "landfall";
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if landfall {
            Zone::Battlefield
        } else {
            Zone::Hand
        },
    );
    for n in 0..if c.id == 46714 { 2 } else { 1 } {
        let source = if landfall {
            let x = g.create_object_from_definition(&card("Island", "island"), A, Zone::Hand);
            g.move_object_by_effect(x, Zone::Battlefield).unwrap();
            src
        } else {
            g.move_object_by_effect(src, Zone::Battlefield).unwrap()
        };
        assert_eq!(pending(&mut g, source), 1);
        assert_eq!(g.stack.len(), 1);
        g.push_to_stack(StackEntry::ability(source, A, vec![Effect::gain_life(1)]));
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        resolve(&mut g);
        assert_eq!(
            g.player(A).unwrap().mana_pool.total(),
            if c.id == 46714 { 4 * n } else { 1 }
        );
    }
}
fn grant(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let land = g.create_object_from_definition(
        &CardDefinitionBuilder::new(CardId::new(), "Plain land")
            .card_types(vec![CardType::Land])
            .build(),
        A,
        Zone::Battlefield,
    );
    g.player_mut(A).unwrap().mana_pool.colorless = if c.id == 20605 { 3 } else { 2 };
    ordinary_with_target(&mut g, src, Some(land));
    resolve(&mut g);
    assert_eq!(g.exile.len(), 1);
    let id = g.exile[0];
    let (generic, colors) = match c.id {
        20605 => (8, vec![]),
        27084 => (3, vec![M::Black, M::Red]),
        41132 => (3, vec![M::Red, M::Green]),
        51735 => (2, vec![M::Green, M::White]),
        58301 => (4, vec![M::Blue, M::Black]),
        61173 => (2, vec![M::White, M::Blue]),
        _ => unreachable!(),
    };
    let pool = &mut g.player_mut(A).unwrap().mana_pool;
    pool.colorless = generic;
    for m in colors {
        pool.add(m, 1);
    }
    g.turn.priority_player = Some(A);
    g.tap(land);
    assert!(!castable(&g, id));
    g.untap(land);
    assert!(castable(&g, id));
}
pub(super) fn run(c: &Case) {
    let mut g = game();
    match c.scenario.as_str() {
        "cauldron" => cauldron(c),
        "dawn" => dawn(c),
        "grant" => grant(c),
        "activate" => activate(c),
        "trigger" => tapped(c),
        "landfall" | "enter" => stacked(c),
        "vizier" => {
            for ty in [CardType::Artifact, CardType::Creature] {
                let mut t = game();
                let spell = t.create_object_from_definition(&probe(ty, M::Green), A, Zone::Hand);
                t.player_mut(A).unwrap().mana_pool.colorless = 1;
                assert!(!castable(&t, spell));
                t.create_object_from_definition(&c.def, A, Zone::Battlefield);
                t.update_cant_effects();
                assert_eq!(castable(&t, spell), ty == CardType::Creature);
            }
        }
        "untap" | "sphere" => {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            g.remove_summoning_sickness(src);
            if c.id == 11361 {
                g.player_mut(A).unwrap().mana_pool.colorless = 1;
                let draw = g.create_object_from_definition(&c.def, A, Zone::Library);
                ordinary_with_target(&mut g, src, None);
                assert_eq!(g.object(draw).unwrap().zone, Zone::Library);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            } else {
                let x = g.create_object_from_definition(
                    &CardDefinitionBuilder::new(CardId::new(), "Snow Gate")
                        .card_types(vec![CardType::Land])
                        .subtypes(vec![Subtype::Gate, Subtype::Forest])
                        .supertypes(vec![Supertype::Snow])
                        .build(),
                    A,
                    Zone::Battlefield,
                );
                g.tap(x);
                ordinary_with_target(&mut g, src, Some(x));
                assert!(g.is_tapped(x));
                resolve(&mut g);
                assert!(!g.is_tapped(x));
            }
        }
        "rites" => {
            for which in 0..2 {
                let mut t = game();
                let x = creature(&mut t, "Bearer", 1, 1);
                t.remove_summoning_sickness(x);
                for _ in 0..2 {
                    t.create_object_from_definition(&c.def, A, Zone::Battlefield);
                }
                t.refresh_continuous_state().unwrap();
                mana(&mut t, x, which);
                assert_eq!(t.player(A).unwrap().mana_pool.total(), 1);
                assert!(
                    !ironsmith::compute_legal_actions(&t, A).unwrap().iter().any(
                        |a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==x)
                    )
                );
            }
        }
        "level" => {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let x = g.create_object_from_definition(
                &probe(CardType::Creature, M::White),
                A,
                Zone::Battlefield,
            );
            g.add_counters(src, CounterType::Level, 5);
            g.refresh_continuous_state().unwrap();
            for id in [x, src] {
                g.remove_summoning_sickness(id);
                // The printed level 1–4 ability is still present but inactive.
                // Exercise the legal grant, not the first printed mana slot.
                let mut indices = ironsmith::compute_legal_actions(&g, A).unwrap()
                    .into_iter().filter_map(|action| match action {
                        LegalAction::ActivateManaAbility { source, ability_index } if source == id =>
                            Some(ability_index),
                        _ => None,
                    });
                let index = indices.next().expect("level-five mana grant");
                assert!(indices.next().is_none(), "exactly one legal mana grant");
                perform_activate_mana_ability(&mut g, A, id, index, &mut First).unwrap();
                assert!(g.stack.is_empty());
                assert!(g.is_tapped(id));
                assert_eq!(g.player(A).unwrap().mana_pool.green, if id == src { 4 } else { 2 });
            }
        }
        _ => unreachable!(),
    }
}
