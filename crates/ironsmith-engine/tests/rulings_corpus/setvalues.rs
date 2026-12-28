//! Base values and temporary changes across multiple resolutions.
use super::*;
use ironsmith::{
    AbilityKind, DecisionMaker, LegalAction, ManaSymbol, PriorityLoopState, PriorityResponse,
    StackEntry, StaticAbility, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::{BooleanContext, DecisionContext},
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, id: ObjectId, p: i32, t: i32) {
    change(
        g,
        id,
        Modification::SetPowerToughness {
            power: p.into(),
            toughness: t.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn pump(g: &mut GameState, id: ObjectId, power: i32, toughness: i32) {
    change(
        g,
        id,
        Modification::ModifyPowerToughness { power, toughness },
    );
}
fn pt(g: &GameState, id: ObjectId) -> (i32, i32) {
    (
        g.calculated_power(id).unwrap(),
        g.calculated_toughness(id).unwrap(),
    )
}
struct Yes;
impl DecisionMaker for Yes {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Yes)
        .unwrap()
        .expect_complete();
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
}
fn real(g: &mut GameState, n: &str, p: PlayerId, z: Zone) -> ObjectId {
    let d =
        subject(&json!({"route":n.to_lowercase().replace(",", "").replace(' ',"-"),"faces":[n]}))
            .remove(0);
    g.create_object_from_definition(&d, p, z)
}
fn ability(g: &GameState, s: ObjectId, trig: bool, index: usize) -> StackEntry {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if trig => Some((i, t.effects)),
            AbilityKind::Activated(a) if !trig => Some((i, a.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let o = g.object(s).unwrap();
    StackEntry::ability(s, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
}
fn use_it(g: &mut GameState, s: ObjectId, trig: bool, i: usize, t: Vec<Target>) {
    let e = ability(g, s, trig, i).with_targets(t);
    g.push_to_stack(e);
    resolve(g)
}
fn clear(g: &mut GameState) {
    g.effect_store.continuous_effects.cleanup_end_of_turn();
    g.refresh_continuous_state().unwrap()
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, Zone::Battlefield)
}
fn spell(g: &mut GameState, c: &Case, t: Vec<Target>) {
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(x, A).with_targets(t);
    if c.id == 6374 {
        g.object_mut(x).unwrap().x_value = Some(5);
        e = e.with_x(5);
    }
    g.push_to_stack(e);
    resolve(g)
}
fn skin(c: &Case) {
    for (mode, kind, size) in [
        (0, Subtype::Rhino, (4, 4)),
        (1, Subtype::Bird, (2, 2)),
        (2, Subtype::Plant, (0, 8)),
    ] {
        let mut g = game();
        if mode == 1 {
            g.turn.active_player = B;
        }
        let x = put(&mut g, c);
        change(
            &mut g,
            x,
            Modification::SetCardTypes(vec![CardType::Artifact, CardType::Creature]),
        );
        change(&mut g, x, Modification::AddAbility(StaticAbility::reach()));
        g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Green, 2);
        let action = |g: &GameState| {
            ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        };
        let a = action(&g).unwrap();
        let mut state = PriorityLoopState::new(g.players_in_game());
        let mut q = TriggerQueue::new();
        let dm = &mut SelectFirstDecisionMaker;
        let mut p = apply_priority_response_with_dm(
            &mut g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(a),
            dm,
        )
        .unwrap();
        for _ in 0..12 {
            if state.pending_activation.is_none() {
                break;
            }
            let GameProgress::NeedsDecisionCtx(ctx) = p else {
                panic!("activation interrupted")
            };
            p = if let DecisionContext::Modes(_) = ctx {
                apply_priority_response_with_dm(
                    &mut g,
                    &mut q,
                    &mut state,
                    &PriorityResponse::Modes(vec![mode]),
                    dm,
                )
                .unwrap()
            } else {
                apply_decision_context_with_dm(&mut g, &mut q, &mut state, &ctx, dm).unwrap()
            };
        }
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].chosen_modes.as_deref(), Some([mode].as_slice()));
        assert_eq!(pt(&g, x), (1, 1));
        resolve(&mut g);
        assert_eq!(pt(&g, x), size);
        assert!(g.current_has_subtype(x, kind));
        assert!(
            !g.current_has_subtype(x, Subtype::Human) && !g.current_has_subtype(x, Subtype::Shaman)
        );
        assert!(g.current_has_card_type(x, CardType::Artifact));
        assert!(g.object_has_ability(x, &StaticAbility::reach()));
        let copy = g.calculated_copiable_values(x).unwrap();
        assert_eq!((copy.power, copy.toughness), (Some(1), Some(1)));
        assert!(
            copy.subtypes.contains(&Subtype::Human) && copy.subtypes.contains(&Subtype::Shaman)
        );
        assert!(action(&g).is_none());
    }
}
fn feathers(c: &Case) {
    let mut g = game();
    let s = put(&mut g, c);
    let x = creature(&mut g, "First", 6, 6);
    let y = creature(&mut g, "Second", 5, 7);
    let k = CounterType::Feather;
    change(&mut g, x, Modification::AddAbility(StaticAbility::reach()));
    set(&mut g, x, 5, 3);
    use_it(&mut g, s, true, 0, vec![Target::Object(x)]);
    assert_eq!(g.counter_count(x, k.clone()), 1);
    assert_eq!(pt(&g, x), (3, 1));
    assert!(
        g.object_has_ability(x, &StaticAbility::reach())
            && g.object_has_ability(x, &StaticAbility::flying())
    );
    if matches!(c.id, 4554 | 4555) {
        set(&mut g, x, 4, 5);
        assert_eq!(pt(&g, x), (4, 5));
        use_it(&mut g, s, true, 0, vec![Target::Object(x)]);
        assert_eq!(g.counter_count(x, k.clone()), 2);
        assert_eq!(pt(&g, x), (3, 1));
        g.remove_counters(x, k.clone(), 1, None, Some(A)).unwrap();
    }
    g.move_object_by_effect(s, Zone::Exile).unwrap();
    clear(&mut g);
    assert_eq!(pt(&g, x), (3, 1));
    assert!(g.object_has_ability(x, &StaticAbility::flying()));
    g.remove_counters(x, k.clone(), 1, None, Some(A)).unwrap();
    g.add_counters(y, k, 1).unwrap();
    g.refresh_continuous_state().unwrap();
    assert_eq!(pt(&g, x), (6, 6));
    assert_eq!(pt(&g, y), (5, 7));
    for z in [x, y] {
        assert!(!g.object_has_ability(z, &StaticAbility::flying()));
    }
}
fn forms(c: &Case) {
    let mut g = game();
    let x = put(&mut g, c);
    let (first, second, need) = match c.id {
        21796..=21798 => ((2, 2), (3, 3), Subtype::Cleric),
        23654..=23657 => ((2, 2), (4, 4), Subtype::Spirit),
        23658..=23661 => ((2, 3), (4, 5), Subtype::Scout),
        36486..=36488 => (pt(&g, x), (3, 2), Subtype::Detective),
        66015..=66018 => ((4, 4), (5, 5), Subtype::Detective),
        _ => ((3, 3), (3, 3), Subtype::Warrior),
    };
    let y = creature(&mut g, "Witness", 2, 2);
    if matches!(c.id, 21798 | 23654 | 23656 | 23661 | 36488 | 66015 | 66018) {
        let before = pt(&g, x);
        use_it(&mut g, x, false, 1, vec![]);
        assert_eq!(pt(&g, x), before);
        let e = ability(&g, x, false, 1);
        g.push_to_stack(e);
        change(&mut g, x, Modification::SetSubtypes(vec![need]));
        resolve(&mut g);
        assert_eq!(pt(&g, x), second);
        return;
    }
    if c.id == 74251 {
        change(&mut g, x, Modification::SetSubtypes(vec![Subtype::Elf]));
        change(
            &mut g,
            x,
            Modification::SetCardTypes(vec![CardType::Artifact, CardType::Creature]),
        );
    }
    if !matches!(c.id, 36486 | 36487) {
        set(&mut g, x, 8, 9);
    }
    pump(&mut g, x, 1, 3);
    use_it(&mut g, x, false, 0, vec![]);
    assert_eq!(pt(&g, x), (first.0 + 1, first.1 + 3));
    assert!(g.current_has_subtype(x, need));
    if first != second {
        set(&mut g, x, 7, 8);
    }
    use_it(&mut g, x, false, 1, vec![]);
    assert_eq!(pt(&g, x), (second.0 + 1, second.1 + 3));
    if c.id == 23658 {
        assert!(!g.current_has_subtype(x, Subtype::Scout));
        assert!(g.current_has_subtype(x, Subtype::Soldier));
    }
    if c.id == 74251 {
        assert!(!g.current_has_subtype(x, Subtype::Elf));
        assert!(g.current_has_card_type(x, CardType::Artifact));
    }
    set(&mut g, x, 5, 9);
    assert_eq!(pt(&g, x), (6, 12));
    clear(&mut g);
    assert_eq!(pt(&g, x), second);
    if c.id == 66017 {
        use_it(&mut g, x, false, 0, vec![]);
        assert_eq!(pt(&g, x), (4, 4));
        assert!(g.current_has_supertype(x, Supertype::Legendary));
        assert_eq!(g.current_name(x).as_deref(), Some("Mileva, the Stalwart"));
        assert!(
            g.object_has_ability(x, &StaticAbility::vigilance())
                && g.object_has_ability(y, &StaticAbility::indestructible())
        );
    }
}
fn snapshot(c: &Case) {
    let mut g = game();
    let s = put(&mut g, c);
    if matches!(c.id, 19727 | 19728) {
        set(&mut g, s, 7, 7);
        let y = real(&mut g, "Ornithopter", A, Zone::Hand);
        let y = g.move_object_by_effect(y, Zone::Battlefield).unwrap();
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Yes).unwrap();
        assert_eq!(g.stack.len(), 1);
        pump(&mut g, y, 2, 3);
        if c.id == 19728 {
            g.move_object_by_effect(y, Zone::Exile).unwrap();
        }
        resolve(&mut g);
        assert_eq!(pt(&g, s), (2, 5));
        set(&mut g, s, 6, 6);
        assert_eq!(pt(&g, s), (6, 6));
        return;
    }
    let x = real(&mut g, "Savannah Lions", A, Zone::Battlefield);
    change(&mut g, x, Modification::SetSubtypes(vec![Subtype::Human]));
    set(&mut g, x, 6, 7);
    pump(&mut g, x, 2, 1);
    let tan = c.id >= 65294;
    let e = ability(&g, s, true, usize::from(tan)).with_targets(if tan {
        vec![]
    } else {
        vec![Target::Object(x)]
    });
    g.push_to_stack(e);
    pump(&mut g, s, 2, 4);
    let (p, t) = pt(&g, s);
    if c.id == 22230 {
        let mut h = g.clone();
        struct No;
        impl DecisionMaker for No {
            fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
                false
            }
        }
        resolve_stack_entry_with(&mut h, &mut No)
            .unwrap()
            .expect_complete();
        assert_eq!(pt(&h, x), (8, 8));
    }
    resolve(&mut g);
    assert_eq!(pt(&g, s), (p, t));
    assert_eq!(pt(&g, x), (p + 2, t + 1));
    pump(&mut g, s, 2, 2);
    assert_eq!(pt(&g, x), (p + 2, t + 1));
    set(&mut g, x, 9, 9);
    assert_eq!(pt(&g, x), (11, 10));
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "forms" => return forms(c),
        "skin" => return skin(c),
        "feathers" => return feathers(c),
        "snapshot" => return snapshot(c),
        _ => {}
    }
    let mut g = game();
    match c.id {
        183 | 19144 | 48668 | 69470 => {
            // A later unsymmetrical bonus still modifies the original stats.
            // A second switch cancels the first without reversing the bonus.
            let x = if c.id == 48668 {
                put(&mut g, c)
            } else {
                creature(&mut g, "Switch witness", 2, 5)
            };
            let (p, t) = pt(&g, x);
            pump(&mut g, x, 1, 0);
            match c.id {
                19144 => {
                    let s = put(&mut g, c);
                    use_it(&mut g, s, false, 0, vec![Target::Object(x)]);
                }
                48668 => use_it(&mut g, x, false, 1, vec![]),
                _ => spell(&mut g, c, vec![Target::Object(x)]),
            }
            assert_eq!(pt(&g, x), (t, p + 1));
            pump(&mut g, x, 0, 3);
            assert_eq!(pt(&g, x), (t + 3, p + 1));
            change(&mut g, x, Modification::SwitchPowerToughness);
            assert_eq!(pt(&g, x), (p + 1, t + 3));
        }
        2352 | 2353 => {
            let s = put(&mut g, c);
            use_it(&mut g, s, true, 0, vec![]);
            assert_eq!(pt(&g, s), (3, 3));
            set(&mut g, s, 0, 1);
            assert_eq!(pt(&g, s), (0, 1));
            pump(&mut g, s, 2, 3);
            use_it(&mut g, s, true, 0, vec![]);
            assert_eq!(pt(&g, s), (5, 6));
        }
        4634 | 4635 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Target")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(4, 5))
                .build();
            let x = g.create_object_from_definition(&d, B, Zone::Battlefield);
            if c.id == 4634 {
                g.mark_damage(x, 1);
            }
            let a = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let n = if c.id == 4634 { 3 } else { 0 };
            g.object_mut(a).unwrap().x_value = Some(n);
            g.push_to_stack(
                StackEntry::new(a, A)
                    .with_x(n)
                    .with_targets(vec![Target::Object(x)]),
            );
            resolve(&mut g);
            assert_eq!(pt(&g, x), (1, 1));
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
            assert_eq!(g.battlefield.contains(&x), c.id == 4635);
        }
        6374 | 24295 | 37682 => {
            let x = real(
                &mut g,
                "Savannah Lions",
                if c.id == 24295 { B } else { A },
                Zone::Battlefield,
            );
            set(&mut g, x, 9, 8);
            pump(&mut g, x, 1, 3);
            g.add_counters(x, PLUS, 1).unwrap();
            change(&mut g, x, Modification::SwitchPowerToughness);
            if c.id == 37682 {
                put(&mut g, c);
                g.refresh_continuous_state().unwrap();
            } else {
                spell(&mut g, c, vec![]);
            }
            let expected = match c.id {
                6374 => (9, 7),
                24295 => (5, 2),
                _ => (6, 4),
            };
            assert_eq!(pt(&g, x), expected);
            set(&mut g, x, 7, 7);
            assert_eq!(pt(&g, x), (11, 9));
        }
        31941 | 31942 | 32280 | 32281 => {
            let x = real(&mut g, "Mountain", A, Zone::Battlefield);
            g.add_counters(x, PLUS, 1).unwrap();
            let n = if c.id < 32280 {
                spell(&mut g, c, vec![Target::Object(x)]);
                3
            } else {
                let s = put(&mut g, c);
                use_it(&mut g, s, false, 0, vec![Target::Object(x)]);
                4
            };
            assert_eq!(pt(&g, x), (n + 1, n + 1));
            pump(&mut g, x, 1, 3);
            assert_eq!(pt(&g, x), (n + 2, n + 4));
            assert!(
                g.current_has_card_type(x, CardType::Land)
                    && g.current_has_subtype(x, Subtype::Mountain)
            );
            assert!(g.current_has_supertype(x, Supertype::Basic));
            assert_eq!(g.current_name(x).as_deref(), Some("Mountain"));
            let copy = g.calculated_copiable_values(x).unwrap();
            assert!(!copy.card_types.contains(&CardType::Creature));
            g.remove_summoning_sickness(x);
            assert!(
                ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x))
            );
        }
        34261 => {
            let x = creature(&mut g, "First", 4, 5);
            let y = creature(&mut g, "Second", 6, 2);
            spell(&mut g, c, vec![Target::Object(x), Target::Object(y)]);
            assert_eq!(pt(&g, x), (5, 4));
            assert_eq!(pt(&g, y), (2, 6));
        }
        37681 => {
            put(&mut g, c);
            let x = real(&mut g, "Forest", A, Zone::Battlefield);
            change(
                &mut g,
                x,
                Modification::SetCardTypes(vec![CardType::Creature, CardType::Land]),
            );
            assert_eq!(pt(&g, x), (2, 2));
            set(&mut g, x, 4, 5);
            assert_eq!(pt(&g, x), (4, 5));
        }
        41251..=41253 => {
            let x = put(&mut g, c);
            set(&mut g, x, 6, 6);
            if c.id == 41251 {
                g.mark_damage(x, 2);
            } else {
                pump(&mut g, x, 1, 3);
            }
            use_it(&mut g, x, true, 1, vec![]);
            if c.id == 41251 {
                assert_eq!(pt(&g, x), (4, 1));
                ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new())
                    .unwrap();
                assert!(!g.battlefield.contains(&x));
            } else {
                assert!([(5, 4), (2, 7)].contains(&pt(&g, x)));
                set(&mut g, x, 6, 8);
                assert_eq!(pt(&g, x), (7, 11));
            }
        }
        48387 => {
            let s = put(&mut g, c);
            let x = creature(&mut g, "Small", 1, 1);
            let y = creature(&mut g, "Large", 2, 2);
            g.add_counters(x, PLUS, 1).unwrap();
            pump(&mut g, y, -1, -1);
            use_it(&mut g, s, false, 0, vec![]);
            assert_eq!(pt(&g, x), (2, 2));
            assert_eq!(pt(&g, y), (2, 3));
        }
        48669 => {
            let x = put(&mut g, c);
            let (p, t) = pt(&g, x);
            use_it(&mut g, x, false, 1, vec![]);
            use_it(&mut g, x, false, 0, vec![]);
            assert_eq!(pt(&g, x), (t - 1, p + 1));
        }
        74085 => {
            let s = put(&mut g, c);
            set(&mut g, s, 6, 8);
            real(&mut g, "Savannah Lions", A, Zone::Graveyard);
            use_it(&mut g, s, true, 0, vec![]);
            assert_eq!(pt(&g, s), (6, 2));
            set(&mut g, s, 6, 4);
            assert_eq!(pt(&g, s), (6, 4));
        }
        _ => unreachable!(),
    }
}
