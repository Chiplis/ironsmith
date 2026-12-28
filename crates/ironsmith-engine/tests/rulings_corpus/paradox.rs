//! Cast history is populated by the priority handler. Zone-only trigger probes
//! start at a completed cast, keeping unusual casting permissions independent.
use super::*;
use ironsmith::{
    AttackTarget, AttackerInfo, ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction,
    ManaCost, ManaSymbol, PriorityLoopState, PriorityResponse, StackEntry, StaticAbility, Step,
    Subtype, Target, TriggerEvent, TriggerQueue, check_triggers, compute_legal_actions,
    decision::{SelectFirstDecisionMaker as First, calculate_effective_mana_cost},
    decisions::context::{BooleanContext, PartitionContext, SelectOptionsContext, TargetsContext},
    events::SpellCastEvent,
    game_loop::{
        apply_priority_response_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    grant_registry::{GrantSource, PlayFromConstraints},
};
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Body")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 8))
        .mana_cost(ManaCost::new())
        .build()
}
fn instant() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Instant")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::new())
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
fn stock(g: &mut GameState, p: PlayerId) {
    let d = body();
    for _ in 0..9 {
        g.create_object_from_definition(&d, p, Zone::Library);
    }
}
fn grant(g: &mut GameState, id: ObjectId, p: PlayerId, zone: Zone) {
    let src = creature(g, "Permission", 1, 2);
    g.effect_store.grant_registry.grant_play_from_to_card(
        id,
        zone,
        p,
        PlayFromConstraints::default(),
        GrantSource::Effect {
            source_id: src,
            expires_end_of_turn: 2,
        },
    );
}
fn fund(g: &mut GameState, p: PlayerId, d: &CardDefinition) {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (mana, n) = match pip[0] {
            ManaSymbol::Generic(x) => (ManaSymbol::Colorless, u32::from(x)),
            other => (other, 1),
        };
        g.player_mut(p).unwrap().mana_pool.add(mana, n);
    }
}
fn legal(g: &GameState, p: PlayerId, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn fire(g: &mut GameState, p: PlayerId, id: ObjectId, dm: &mut impl DecisionMaker) -> ObjectId {
    g.turn.priority_player = Some(p);
    let stable = g.object(id).unwrap().stable_id;
    let a = legal(g, p, id).expect("payable spell");
    super::myriad::act(g, p, a, dm).unwrap();
    let spell = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
    spell
}
fn cast(g: &mut GameState, p: PlayerId, d: &CardDefinition, zone: Zone) -> ObjectId {
    let id = g.create_object_from_definition(d, p, zone);
    if zone != Zone::Hand {
        grant(g, id, p, zone);
    }
    fund(g, p, d);
    fire(g, p, id, &mut First)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn counter(g: &mut GameState, id: ObjectId) {
    let helper = creature(g, "Counter", 1, 1);
    g.push_to_stack(StackEntry::ability(
        helper,
        A,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g);
    assert!(!g.stack.iter().any(|e| e.object_id == id && !e.is_ability));
}
fn stack_count(g: &GameState, id: ObjectId) -> usize {
    g.stack
        .iter()
        .filter(|e| e.is_ability && e.object_id == id)
        .count()
}
fn origins(c: &Case, inactive: bool) {
    let proxy;
    let d = if c.scenario.starts_with("shared:") {
        proxy = subject(&json!({"route":"graham-o-brien","faces":["Graham O'Brien"]}));
        &proxy[0]
    } else {
        &c.def
    };
    for zone in [
        Zone::Hand,
        Zone::Exile,
        Zone::Graveyard,
        Zone::Command,
        Zone::Library,
        Zone::OutsideGame,
    ] {
        let mut g = game();
        let observer = g.create_object_from_definition(d, A, Zone::Battlefield);
        let source = g.create_object_from_definition(d, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(source, A));
        let event = TriggerEvent::new_with_provenance(
            SpellCastEvent::from_completed_cast(source, A, zone, &g),
            Default::default(),
        );
        let entries = check_triggers(&g, &event);
        assert_eq!(
            entries.iter().filter(|t| t.source == observer).count(),
            usize::from(zone != Zone::Hand),
            "{zone:?}"
        );
        if inactive {
            // Osgood's independent self-copy ability triggers from the stack.
            assert_eq!(
                entries.iter().filter(|t| t.source == source).count(),
                usize::from(c.name == "Osgood, Operation Double"),
                "{zone:?}"
            );
        }
    }
}
struct Accept;
impl DecisionMaker for Accept {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
fn copies(g: &mut GameState, observer: ObjectId, was_cast: bool) -> usize {
    let id = g.create_object_from_definition(
        &instant(),
        A,
        if was_cast { Zone::Exile } else { Zone::Stack },
    );
    let action = if was_cast {
        Effect::cast_encoded_card_copy(id)
    } else {
        g.push_to_stack(StackEntry::new(id, A));
        Effect::copy_spell_n(ChooseSpec::SpecificObject(id), 1)
    };
    g.push_to_stack(StackEntry::ability(observer, A, vec![action]));
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    for _ in 0..g.players_in_game() {
        apply_priority_response_with_dm(
            g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut Accept,
        )
        .unwrap();
    }
    assert!(g.stack.iter().any(|e| !e.is_ability && e.object_id != id));
    assert_eq!(
        g.turn_store.turn_history.spells_cast_by_player(A),
        u32::from(was_cast)
    );
    q.entries.iter().filter(|t| t.source == observer).count() + stack_count(g, observer)
}
fn total(c: &Case, copy: bool) {
    let proxy;
    let d = if c.scenario.starts_with("shared:") {
        proxy = subject(&json!({"route":"surge-of-brilliance","faces":["Surge of Brilliance"]}));
        &proxy[0]
    } else {
        &c.def
    };
    for prior in [false, true] {
        for own in [Zone::Hand, Zone::Exile, Zone::Graveyard] {
            let mut g = game();
            stock(&mut g, A);
            if copy {
                let helper = creature(&mut g, "Copy", 1, 1);
                copies(&mut g, helper, prior);
                while !g.stack.is_empty() {
                    resolve(&mut g);
                }
            } else {
                let first = cast(
                    &mut g,
                    A,
                    &instant(),
                    if prior { Zone::Exile } else { Zone::Hand },
                );
                counter(&mut g, first);
            }
            cast(&mut g, A, d, own);
            resolve(&mut g);
            let count = usize::from(prior) + usize::from(own != Zone::Hand);
            if d.card.name == "Impending Flux" {
                assert_eq!(g.player(B).unwrap().life, 19 - count as i32);
            } else {
                assert_eq!(g.player(A).unwrap().hand.len(), count);
            }
        }
    }
}
#[derive(Default)]
struct Select {
    target: Option<Target>,
    scry: Vec<usize>,
    second_mode: bool,
}
impl DecisionMaker for Select {
    fn decide_targets(&mut self, g: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target {
            assert!(
                ctx.requirements
                    .iter()
                    .any(|r| r.legal_targets.contains(&t))
            );
            return vec![t];
        }
        First.decide_targets(g, ctx)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.second_mode
            && c.options.len() == 2
            && c.options.iter().any(|o| o.description.contains("+1/+1"))
        {
            return vec![1];
        }
        First.decide_options(g, c)
    }
    fn decide_partition(&mut self, g: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        assert_eq!(g.player(A).unwrap().hand.len(), 0);
        self.scry.push(c.cards.len());
        vec![]
    }
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        First.decide_objects(g, c)
    }
}
fn addendum(c: &Case) {
    for timing in [Phase::FirstMain, Phase::NextMain, Phase::Combat] {
        for stopped in [true, false] {
            let mut g = game();
            stock(&mut g, A);
            stock(&mut g, B);
            g.turn.phase = timing;
            if timing == Phase::Combat {
                g.turn.step = Some(Step::DeclareAttackers);
            }
            let id = creature(&mut g, "Target", 5, 9);
            let name = c.name.as_str();
            if name == "Summary Judgment" {
                g.tap(id);
            }
            let mut dm = Select::default();
            if matches!(
                name,
                "Arrester's Zeal"
                    | "Summary Judgment"
                    | "Arrester's Admonition"
                    | "Code of Constraint"
            ) {
                dm.target = Some(Target::Object(id));
            }
            let card = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, A, &c.def);
            let spell = fire(&mut g, A, card, &mut dm);
            let bonus = !stopped && timing != Phase::Combat;
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.player(A).unwrap().life, 20);
            assert_eq!(g.player(A).unwrap().hand.len(), 0);
            assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 0);
            assert_eq!(g.damage_on(id), 0);
            assert!(!g.object_has_ability(id, &StaticAbility::flying()));
            if stopped {
                counter(&mut g, spell);
            } else {
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
            }
            let hand = g.player(A).unwrap().hand.len();
            match name {
                "Arrester's Admonition" => {
                    assert_eq!(hand, usize::from(!stopped) + usize::from(bonus));
                    assert_eq!(g.battlefield.contains(&id), stopped);
                }
                "Arrester's Zeal" => {
                    assert_eq!(g.object_has_ability(id, &StaticAbility::flying()), bonus);
                    assert_eq!(g.current_power(id), Some(if stopped { 5 } else { 7 }));
                }
                "Code of Constraint" => {
                    assert_eq!(g.is_tapped(id), bonus);
                    assert_eq!(hand, usize::from(!stopped));
                }
                "Summary Judgment" => assert_eq!(
                    g.damage_on(id),
                    if stopped {
                        0
                    } else if bonus {
                        5
                    } else {
                        3
                    }
                ),
                "Sphinx's Insight" => {
                    assert_eq!(hand, if stopped { 0 } else { 2 });
                    assert_eq!(g.player(A).unwrap().life, if bonus { 22 } else { 20 });
                }
                "Precognitive Perception" => {
                    assert_eq!(dm.scry, if bonus { vec![3usize] } else { vec![] });
                    assert_eq!(hand, if stopped { 0 } else { 3 });
                }
                "Emergency Powers" => {
                    assert_eq!(
                        hand,
                        if stopped {
                            0
                        } else if bonus {
                            6
                        } else {
                            7
                        }
                    );
                    assert_eq!(g.player(B).unwrap().hand.len(), if stopped { 0 } else { 7 });
                }
                "Unbreakable Formation" => {
                    assert_eq!(
                        g.object_has_ability(id, &StaticAbility::indestructible()),
                        !stopped
                    );
                    assert_eq!(g.object_has_ability(id, &StaticAbility::vigilance()), bonus);
                    assert_eq!(
                        g.counter_count(id, CounterType::PlusOnePlusOne),
                        u32::from(bonus)
                    );
                }
                _ => unreachable!(),
            }
        }
    }
}

fn price(c: &Case, key: &str) {
    let origin = key == "origin_price";
    let reduction = if matches!(
        c.name.as_str(),
        "Alisaie Leveilleur" | "Uthros Psionicist" | "Sage of the Beyond"
    ) || key == "cumulative"
    {
        2
    } else {
        1
    };
    let probe = CardDefinitionBuilder::new(CardId::new(), "Price check")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_symbols(vec![
            ManaSymbol::Generic(3),
            ManaSymbol::Blue,
        ]))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build();
    for branch in 0..3 {
        let mut g = game();
        let zone = if origin {
            [Zone::Hand, Zone::Exile, Zone::Graveyard][branch]
        } else {
            Zone::Hand
        };
        if origin || key == "cumulative" {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if !origin {
                g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                cast(&mut g, A, &instant(), Zone::Hand);
                resolve(&mut g);
            }
        } else {
            if branch == 1 {
                let prior = cast(&mut g, A, &instant(), Zone::Hand);
                counter(&mut g, prior);
            }
            cast(&mut g, A, &c.def, Zone::Hand);
            assert_eq!(
                g.player(A).unwrap().mana_pool.total(),
                0,
                "cannot discount itself"
            );
            resolve(&mut g);
            if branch == 2 {
                cast(&mut g, A, &instant(), Zone::Hand);
                resolve(&mut g);
            }
        }
        let expected = if origin {
            zone != Zone::Hand
        } else {
            branch == 0 || key == "cumulative"
        };
        let id = g.create_object_from_definition(&probe, A, zone);
        if origin && zone != Zone::Hand {
            grant(&mut g, id, A, zone);
        }
        g.turn.priority_player = Some(A);
        g.player_mut(A)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Colorless, 4);
        assert!(legal(&g, A, id).is_none(), "cannot remove blue");
        g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Blue, 1);
        let spell = fire(&mut g, A, id, &mut First);
        assert_eq!(
            g.object(spell)
                .unwrap()
                .mana_cost
                .as_ref()
                .unwrap()
                .mana_value(),
            4
        );
        assert_eq!(g.player(A).unwrap().mana_pool.blue, 0);
        assert_eq!(
            g.player(A).unwrap().mana_pool.total(),
            1 + if expected { reduction } else { 0 },
            "branch {branch}"
        );
    }
}
fn permanent(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let spell = cast(g, A, d, Zone::Hand);
    let stable = g.object(spell).unwrap().stable_id;
    resolve(g);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&id));
    id
}
fn order(c: &Case, key: &str) {
    if key == "first" {
        // A second-spell trigger must already be on the battlefield when that
        // cast finishes. Entering as spell two cannot create it retroactively.
        let mut g = game();
        stock(&mut g, A);
        cast(&mut g, A, &instant(), Zone::Hand);
        resolve(&mut g);
        let x = permanent(&mut g, &c.def);
        assert!(g.stack.is_empty());
        cast(&mut g, A, &instant(), Zone::Hand);
        assert_eq!(stack_count(&g, x), 0);
        assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 0);
    }
    for stopped in [false, true] {
        let mut g = game();
        stock(&mut g, A);
        let src = if matches!(key, "first" | "later") {
            if key == "later" {
                cast(&mut g, A, &instant(), Zone::Hand);
                resolve(&mut g);
            }
            permanent(&mut g, &c.def)
        } else {
            let first = cast(&mut g, A, &instant(), Zone::Hand);
            counter(&mut g, first);
            g.create_object_from_definition(&c.def, A, Zone::Battlefield)
        };
        let id = g.create_object_from_definition(&body(), A, Zone::Hand);
        let second = fire(
            &mut g,
            A,
            id,
            &mut Select {
                second_mode: true,
                ..Default::default()
            },
        );
        let stable = g.object(second).unwrap().stable_id;
        assert_eq!(stack_count(&g, src), usize::from(key != "later"));
        if key == "later" {
            assert_eq!(g.stack.len(), 1);
            continue;
        }
        assert_eq!(g.stack.last().unwrap().object_id, src);
        if stopped {
            counter(&mut g, second);
        }
        resolve(&mut g);
        match c.name.as_str() {
            "Station Monitor" => assert!(
                g.battlefield
                    .iter()
                    .any(|&x| g.current_has_subtype(x, Subtype::Drone))
            ),
            _ => assert_eq!(g.counter_count(src, CounterType::PlusOnePlusOne), 1),
        }
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            usize::from(c.name == "Sunstar Lightsmith")
        );
        if !stopped {
            resolve(&mut g);
            let id = g.find_object_by_stable_id(stable).unwrap();
            assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 0);
        }
        cast(&mut g, A, &instant(), Zone::Hand);
        assert_eq!(stack_count(&g, src), 0);
    }
}
fn threshold(c: &Case) {
    for before in 0..3 {
        let mut g = game();
        stock(&mut g, A);
        if before > 0 {
            let prior = cast(&mut g, A, &instant(), Zone::Hand);
            if before == 1 {
                resolve(&mut g);
            } else {
                counter(&mut g, prior);
            }
        }
        let x = permanent(&mut g, &c.def);
        let met = before > 0;
        g.refresh_continuous_state().unwrap();
        match c.name.as_str() {
            "Loan Shark" => {
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
                assert_eq!(stack_count(&g, x), usize::from(met));
                if met {
                    resolve(&mut g);
                }
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(met));
            }
            "Effortless Master" => assert_eq!(
                g.counter_count(x, CounterType::PlusOnePlusOne),
                if met { 2 } else { 0 }
            ),
            "Brightspear Zealot" => assert_eq!(g.current_power(x), Some(if met { 4 } else { 2 })),
            "Illvoi Infiltrator" => assert_eq!(g.can_be_blocked(x), !met),
            _ => unreachable!(),
        }
    }
}
fn vine(c: &Case) {
    for mode in 0..3 {
        let mut g = game();
        let first = cast(&mut g, A, &body(), Zone::Hand);
        counter(&mut g, first);
        cast(&mut g, A, &instant(), Zone::Hand);
        resolve(&mut g);
        let vine = g.create_object_from_definition(
            &c.def,
            A,
            if mode == 2 {
                Zone::Hand
            } else {
                Zone::Graveyard
            },
        );
        let stable = g.object(vine).unwrap().stable_id;
        cast(&mut g, A, &body(), Zone::Hand);
        assert_eq!(stack_count(&g, vine), usize::from(mode != 2));
        if mode == 1 {
            g.move_object_by_effect(vine, Zone::Exile).unwrap();
        }
        if mode == 2 {
            g.move_object_by_effect(vine, Zone::Graveyard).unwrap();
        }
        if mode != 2 {
            resolve(&mut g);
        }
        resolve(&mut g);
        let current = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            g.object(current).unwrap().zone,
            [Zone::Battlefield, Zone::Exile, Zone::Graveyard][mode]
        );
        for _ in 0..2 {
            cast(&mut g, A, &body(), Zone::Hand);
            assert_eq!(stack_count(&g, current), 0);
            resolve(&mut g);
        }
    }
}
fn guess(c: &Case) {
    for pending_first in [false, true] {
        let mut g = game();
        let card = g.create_object_from_definition(&c.def, A, Zone::Hand);
        fund(&mut g, A, &c.def);
        let first = cast(&mut g, A, &instant(), Zone::Hand);
        g.turn.priority_player = Some(A);
        assert!(legal(&g, A, card).is_none());
        if !pending_first {
            resolve(&mut g);
        }
        let target = cast(&mut g, B, &instant(), Zone::Hand);
        let third = cast(&mut g, A, &instant(), Zone::Hand);
        let mut dm = Select {
            target: Some(Target::Object(target)),
            ..Default::default()
        };
        fire(&mut g, A, card, &mut dm);
        assert_eq!(
            g.stack.last().unwrap().targets,
            vec![Target::Object(target)]
        );
        resolve(&mut g);
        assert!(!g.stack.iter().any(|e| e.object_id == target));
        assert!(g.stack.iter().any(|e| e.object_id == third));
        assert_eq!(g.stack.iter().any(|e| e.object_id == first), pending_first);
    }
}
fn pairs(c: &Case) {
    for early in [true, false] {
        let mut g = game();
        stock(&mut g, A);
        stock(&mut g, B);
        let first = cast(&mut g, B, &instant(), Zone::Hand);
        if early {
            counter(&mut g, first);
        } else {
            resolve(&mut g);
        }
        let source = creature(&mut g, "Draw", 1, 1);
        g.push_to_stack(StackEntry::ability(source, B, vec![Effect::draw(1)]));
        resolve(&mut g);
        let observer = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        cast(&mut g, B, &instant(), Zone::Hand);
        assert_eq!(stack_count(&g, observer), 1);
        resolve(&mut g);
        resolve(&mut g);
        g.push_to_stack(StackEntry::ability(source, B, vec![Effect::draw(1)]));
        resolve(&mut g);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
        assert_eq!(stack_count(&g, observer), 1);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 2);
        cast(&mut g, B, &instant(), Zone::Hand);
        assert_eq!(stack_count(&g, observer), 0);
    }
}
fn third(c: &Case) {
    let other = PlayerId(2);
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = B;
    g.turn.phase = Phase::FirstMain;
    g.turn.turn_number = 2;
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    cast(&mut g, B, &instant(), Zone::Hand);
    resolve(&mut g);
    assert_eq!(g.player(B).unwrap().life, 21);
    let spell = g.create_object_from_definition(&instant(), B, Zone::Hand);
    let mut choose = Select {
        target: Some(Target::Player(other)),
        ..Default::default()
    };
    fire(&mut g, B, spell, &mut choose);
    assert_eq!(stack_count(&g, id), 1);
    assert_eq!(g.stack.last().unwrap().targets, vec![Target::Player(other)]);
    resolve(&mut g);
    assert_eq!(g.player(other).unwrap().life, 18);
    assert_eq!(g.player(B).unwrap().life, 21);
}
fn blocked(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let defender = g.create_object_from_definition(&body(), B, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    cast(&mut g, A, &instant(), Zone::Hand);
    resolve(&mut g);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
    combat.blockers.insert(id, vec![defender]);
    combat.block_declaration_complete = true;
    combat.remember_blocked_attackers();
    g.combat = Some(combat);
    cast(&mut g, A, &instant(), Zone::Hand);
    assert_eq!(stack_count(&g, id), 1);
    resolve(&mut g);
    assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 1);
    assert!(!g.can_be_blocked(id));
    let state = g.combat.as_ref().unwrap();
    assert!(ironsmith::combat_state::is_blocked(state, id));
    assert_eq!(state.blockers[&id], vec![defender]);
}
fn shadow(c: &Case) {
    for prior in [false, true] {
        let mut g = game();
        if prior {
            cast(&mut g, A, &body(), Zone::Hand);
            resolve(&mut g);
            cast(&mut g, B, &instant(), Zone::Hand);
            resolve(&mut g);
        }
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let mut d = body();
        d.card.mana_cost = Some(ManaCost::from_generic(3));
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        g.refresh_continuous_state().unwrap();
        let x = g.object(id).unwrap();
        let cost = calculate_effective_mana_cost(&g, A, x, x.mana_cost.as_ref().unwrap());
        assert_eq!(cost.mana_value(), if prior { 3 } else { 1 });
        cast(&mut g, B, &instant(), Zone::Hand);
        assert_eq!(stack_count(&g, src), usize::from(!prior));
    }
}
fn enter(c: &Case, k: &str) {
    for mode in 0..3 {
        let mut g = game();
        let d = if k == "enter" { c.def.clone() } else { body() };
        let observer = if k == "chainer" {
            Some(g.create_object_from_definition(&c.def, A, Zone::Battlefield))
        } else {
            None
        };
        let permanent = if mode == 2 {
            let hand = g.create_object_from_definition(&d, A, Zone::Hand);
            // Use a resolving effect so as-enters replacements are considered.
            let stable = g.object(hand).unwrap().stable_id;
            let src = creature(&mut g, "Deployment", 1, 2);
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::move_to_zone(
                    ChooseSpec::SpecificObject(hand),
                    Zone::Battlefield,
                    false,
                )],
            ));
            resolve(&mut g);
            g.find_object_by_stable_id(stable).unwrap()
        } else {
            let spell = cast(
                &mut g,
                A,
                &d,
                if mode == 0 { Zone::Hand } else { Zone::Exile },
            );
            let stable = g.object(spell).unwrap().stable_id;
            resolve(&mut g);
            g.find_object_by_stable_id(stable).unwrap()
        };
        if let Some(src) = observer {
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(
                q.entries.iter().filter(|t| t.source == src).count(),
                usize::from(mode != 0)
            );
            if mode != 0 {
                ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
                resolve(&mut g);
            }
            assert_eq!(
                g.object_has_ability(permanent, &StaticAbility::haste()),
                mode != 0
            );
        } else {
            assert_eq!(
                g.counter_count(permanent, CounterType::PlusOnePlusOne),
                if mode == 0 { 0 } else { 3 },
                "entry mode {mode} (0 hand, 1 exile, 2 uncast)"
            );
        }
    }
}
fn magistrate(c: &Case) {
    for z in [Zone::Hand, Zone::Graveyard, Zone::Exile, Zone::Library] {
        let mut g = game();
        g.turn.active_player = B;
        g.turn.priority_player = Some(B);
        let id = g.create_object_from_definition(&instant(), B, z);
        if z != Zone::Hand {
            grant(&mut g, id, B, z);
        }
        assert!(legal(&g, B, id).is_some());
        let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.refresh_continuous_state().unwrap();
        assert_eq!(legal(&g, B, id).is_some(), z == Zone::Hand);
        g.move_object_by_effect(source, Zone::Graveyard).unwrap();
        assert!(legal(&g, B, id).is_some());
    }
}
fn truth(c: &Case, copy: bool) {
    for zone in [Zone::Hand, Zone::Exile, Zone::Graveyard] {
        let mut g = game();
        stock(&mut g, A);
        let id = g.create_object_from_definition(&c.def, A, zone);
        fund(&mut g, A, &c.def);
        assert_eq!(legal(&g, A, id).is_some(), zone == Zone::Hand);
        if zone != Zone::Hand {
            grant(&mut g, id, A, zone);
        }
        let spell = fire(&mut g, A, id, &mut First);
        if copy {
            let source = creature(&mut g, "Copier", 1, 1);
            g.push_to_stack(StackEntry::ability(
                source,
                A,
                vec![Effect::copy_spell_n(ChooseSpec::SpecificObject(spell), 1)],
            ));
            resolve(&mut g);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        resolve(&mut g);
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            usize::from(copy) + if zone == Zone::Hand { 1 } else { 3 }
        );
    }
}
pub(super) fn run(c: &Case) {
    let k = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    match k {
        "origins" | "inactive" => origins(c, k == "inactive"),
        "copy" => {
            for accept in [true, false] {
                let mut g = game();
                let observer = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                // Direct battlefield construction skips enters-with counters.
                // Sisterhood is a 0/0 and must survive the priority passes.
                if c.name == "Sisterhood of Karn" {
                    g.add_counters(observer, CounterType::PlusOnePlusOne, 1)
                        .unwrap();
                }
                let count = copies(&mut g, observer, accept);
                assert!(g.battlefield.contains(&observer));
                assert_eq!(count, usize::from(accept));
            }
        }
        "total" | "copy_total" => total(c, k == "copy_total"),
        "addendum" => addendum(c),
        "price" | "cumulative" | "origin_price" => price(c, k),
        "trigger" | "first" | "later" => order(c, k),
        "threshold" => threshold(c),
        "vine" => vine(c),
        "guess" => guess(c),
        "guess_copy" | "gargoyle" | "put" | "third" => additional(c, k),
        "pairs" => pairs(c),
        "enter" | "chainer" => enter(c, k),
        "blocked" => blocked(c),
        "third_player" => third(c),
        "magistrate" => magistrate(c),
        "shadow" => shadow(c),
        "truth" | "truth_copy" => truth(c, k == "truth_copy"),
        _ => unreachable!(),
    }
}

fn additional(c: &Case, k: &str) {
    match k {
        "guess_copy" => {
            for was_cast in [false, true] {
                let mut g = game();
                let helper = creature(&mut g, "Helper", 1, 1);
                copies(&mut g, helper, was_cast);
                let second = cast(&mut g, A, &instant(), Zone::Hand);
                let card = g.create_object_from_definition(&c.def, A, Zone::Hand);
                fund(&mut g, A, &c.def);
                g.turn.priority_player = Some(A);
                assert_eq!(legal(&g, A, card).is_some(), was_cast);
                if was_cast {
                    // The cast copy counts as spell one, so only the following
                    // spell can be targeted by Second Guess.
                    struct Inspect(ObjectId);
                    impl DecisionMaker for Inspect {
                        fn decide_targets(
                            &mut self,
                            _: &GameState,
                            ctx: &TargetsContext,
                        ) -> Vec<Target> {
                            assert_eq!(ctx.requirements.len(), 1);
                            assert_eq!(
                                ctx.requirements[0].legal_targets,
                                vec![Target::Object(self.0)],
                                "only spell two may be targeted"
                            );
                            vec![Target::Object(self.0)]
                        }
                    }
                    fire(&mut g, A, card, &mut Inspect(second));
                    assert_eq!(
                        g.stack.last().unwrap().targets,
                        vec![Target::Object(second)]
                    );
                    resolve(&mut g);
                    assert!(!g.stack.iter().any(|e| e.object_id == second));
                    assert_eq!(g.stack.len(), 1);
                }
            }
        }
        "put" => {
            for z in [Zone::Hand, Zone::Graveyard, Zone::Exile] {
                let mut g = game();
                let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                let id = g.create_object_from_definition(&body(), B, z);
                let stable = g.object(id).unwrap().stable_id;
                g.push_to_stack(StackEntry::ability(
                    source,
                    B,
                    vec![Effect::move_to_zone(
                        ChooseSpec::SpecificObject(id),
                        Zone::Battlefield,
                        false,
                    )],
                ));
                resolve(&mut g);
                let now = g.find_object_by_stable_id(stable).unwrap();
                assert!(g.battlefield.contains(&now));
                assert_eq!(g.current_controller(now), Some(B));
                assert_eq!(g.turn_store.turn_history.spells_cast_by_player(B), 0);
            }
        }
        "gargoyle" => {
            let mut g = game();
            let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let first = cast(&mut g, A, &instant(), Zone::Hand);
            assert_eq!(stack_count(&g, x), 1);
            cast(&mut g, A, &instant(), Zone::Hand);
            assert_eq!(stack_count(&g, x), 1);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, 21);
            resolve(&mut g);
            assert!(!g.stack.iter().any(|e| e.object_id == first));
            assert!(g.stack.is_empty());
        }
        "third" => {
            for previous in [1, 2] {
                let mut g = game();
                for f in &c.faces {
                    g.register_linked_face_definition(f);
                }
                for _ in 0..previous {
                    let id = cast(&mut g, A, &instant(), Zone::Hand);
                    counter(&mut g, id);
                }
                let id = permanent(&mut g, &c.def);
                assert_eq!(stack_count(&g, id), 0);
                cast(&mut g, A, &instant(), Zone::Hand);
                assert_eq!(stack_count(&g, id), usize::from(previous == 1));
                if previous == 1 {
                    resolve(&mut g);
                    if c.name.starts_with("Emeritus") {
                        assert!(g.is_prepared(id));
                    } else {
                        assert_eq!(g.current_name(id).as_deref(), Some("Spitfire Bastion"));
                    }
                }
            }
        }
        _ => unreachable!(),
    }
}
