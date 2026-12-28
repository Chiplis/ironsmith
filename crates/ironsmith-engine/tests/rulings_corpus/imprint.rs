//! Cards supplying abilities are separate game objects from recipients.
use ironsmith::ability::ActivatedAbilityRuntimeExt;
use super::*;
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, EffectContext, LegalAction, ManaCost, ManaSymbol,
    ObjectKind, StackEntry, StaticAbility, Step, Subtype, Target, TotalCost, TriggerQueue,
    UnifiedObjectSnapshot, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::BooleanContext,
    execute_effect,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    triggers::{TriggerEvent, check_delayed_triggers},
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Accept(bool);
impl DecisionMaker for Accept {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.0
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn printed(g: &GameState, id: ObjectId, etb: bool) -> StackEntry {
    let o = g.object(id).unwrap();
    let (i, e) = o
        .abilities
        .iter()
        .enumerate()
        .find_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(t) if etb => Some((i, t.effects.clone())),
            AbilityKind::Activated(t) if !etb => Some((i, t.effects.clone())),
            _ => None,
        })
        .expect("printed ability");
    let entry = StackEntry::ability(id, A, e)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string());
    if etb {
        entry.with_triggering_event(TriggerEvent::new(
            ironsmith::events::EnterBattlefieldEvent::new(id, Zone::Hand),
            Default::default(),
        ))
    } else {
        entry
    }
}
fn fire(g: &mut GameState, id: ObjectId, etb: bool, target: Option<ObjectId>) {
    g.push_to_stack(
        printed(g, id, etb).with_targets(target.into_iter().map(Target::Object).collect()),
    );
    resolve(g);
    g.refresh_continuous_state().unwrap();
}
fn steal(g: &mut GameState, id: ObjectId) {
    let src = g.new_object_id();
    execute_effect(
        g,
        &Effect::gain_control_with_duration(ChooseSpec::SpecificObject(id), Until::EndOfTurn),
        &mut EffectContext::new_default(src, B),
    )
    .unwrap();
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.current_controller(id), Some(B));
}
fn counts(g: &GameState, id: ObjectId) -> (usize, usize) {
    let a = g.current_abilities(id).unwrap();
    let n = a
        .iter()
        .filter(|a| matches!(&a.kind, AbilityKind::Activated(_)))
        .count();
    (n, a.len() - n)
}
fn gain(c: &Case) {
    let name = c.name.as_str();
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let base = counts(&g, src);
    let (who, zone, ty) = match name {
        "Conspicuous Snoop" => (A, Zone::Library, Creature),
        "Mirran Safehouse" => (B, Zone::Graveyard, Land),
        "Necrotic Ooze" => (B, Zone::Graveyard, Creature),
        "Trazyn the Infinite" => (A, Zone::Graveyard, Artifact),
        "Thranduil, the Elvenking" | "Patchwork Crawler" => (A, Zone::Graveyard, Creature),
        "Steward of the Harvest" => (A, Zone::Graveyard, Land),
        "Myr Welder" => (B, Zone::Graveyard, Artifact),
        "Sharkey, Tyrant of the Shire" => (B, Zone::Battlefield, Land),
        "Mairsil, the Pretender" => (A, Zone::Hand, Creature),
        "Rex, Cyber-Hound" => (B, Zone::Exile, Creature),
        "Marvin, Murderous Mimic" => (A, Zone::Battlefield, Creature),
        "Grell Philosopher" => (B, Zone::Battlefield, Artifact),
        "Territory Forge" => (B, Zone::Exile, Artifact),
        "Quicksilver Elemental" | "Drana and Linvala" | "Dark Impostor" => {
            (B, Zone::Battlefield, Creature)
        }
        _ => unreachable!(),
    };
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Contributor")
        .card_types(vec![ty])
        .with_activated(
            TotalCost::free(),
            vec![Effect::put_counters(PLUS, 2, ChooseSpec::Source)],
        )
        .with_etb(vec![Effect::gain_life(1)])
        .with_ability(Ability::static_ability(StaticAbility::haste()));
    if ty == Creature {
        d = d
            .power_toughness(PowerToughness::fixed(3, 4))
            .subtypes(vec![if name == "Conspicuous Snoop" {
                Subtype::Goblin
            } else {
                Subtype::Elf
            }]);
    }
    if ty == Land {
        d = d.with_ability(Ability::mana(TotalCost::free(), vec![ManaSymbol::Red]));
    }
    let def = d.build();
    let x = g.create_object_from_definition(&def, who, zone);
    let key = g.object(x).unwrap().stable_id;
    match name {
        "Mairsil, the Pretender" => {
            fire(&mut g, src, true, None);
            let id = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(id).unwrap().zone, Zone::Exile);
            assert_eq!(g.counter_count(id, CounterType::Named("cage".into())), 1);
        }
        "Rex, Cyber-Hound" => {
            assert_eq!(counts(&g, src), base);
            g.add_counters(x, CounterType::Brain, 1).unwrap();
        }
        "Territory Forge" => g.add_exiled_with_source_link(src, x),
        "Dark Impostor" | "Patchwork Crawler" | "Myr Welder" | "Quicksilver Elemental" => {
            fire(&mut g, src, false, Some(x))
        }
        "Grell Philosopher" | "Steward of the Harvest" => fire(&mut g, src, true, Some(x)),
        _ => (),
    }
    g.refresh_continuous_state().unwrap();
    let added = if ty == Land && !name.starts_with("Sharkey") {
        2
    } else {
        1
    };
    assert_eq!(
        counts(&g, src),
        (base.0 + added, base.1),
        "copy activated abilities only"
    );
    if c.scenario == "distinct" {
        let other = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        assert_eq!(counts(&g, other), base);
        assert_eq!(counts(&g, src).0, base.0 + 1);
    }
    if c.scenario == "several" {
        let y = g.create_object_from_definition(&def, A, Zone::Battlefield);
        for (i, v) in [y, x].into_iter().enumerate() {
            fire(&mut g, src, false, Some(v));
            assert_eq!(counts(&g, src), (base.0 + 2 + i, base.1));
        }
    }
    let before = g.counter_count(src, PLUS);
    let abilities = g.current_abilities(src).unwrap();
    let (i, program) = abilities
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if !t.is_runtime_mana_ability(&g, src, A) => {
                Some((i, t.effects.clone()))
            }
            _ => None,
        })
        .expect("copied self reference");
    g.push_to_stack(StackEntry::ability(src, A, program).with_ability_index(i));
    if c.scenario == "removed" {
        g.move_object_by_effect(x, Zone::Exile).unwrap();
        assert_eq!(counts(&g, src), base);
    }
    resolve(&mut g);
    assert_eq!(g.counter_count(src, PLUS), before + 2);
    let card = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.counter_count(card, PLUS), 0);
    if c.scenario == "control" {
        steal(&mut g, src);
        assert_eq!(counts(&g, src), base);
        let other = g.create_object_from_definition(&def, B, Zone::Exile);
        g.add_counters(other, CounterType::Named("cage".into()), 1)
            .unwrap();
        assert_eq!(counts(&g, src), (base.0 + 1, base.1));
    }
    if c.scenario == "reenter" {
        let left = g.move_object_by_effect(src, Zone::Hand).unwrap();
        let back = g.move_object_by_effect(left, Zone::Battlefield).unwrap();
        assert_eq!(g.object(card).unwrap().zone, Zone::Exile);
        if name.starts_with("Mairsil") {
            assert_eq!(g.counter_count(card, CounterType::Named("cage".into())), 1);
            assert_eq!(counts(&g, back), (base.0 + 1, base.1));
        } else {
            assert_eq!(counts(&g, back), base);
        }
    }
}

fn activated(g: &GameState, src: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
}
fn activate(g: &mut GameState, src: ObjectId, price: u32) {
    use ironsmith::{
        PriorityLoopState, PriorityResponse,
        decision::GameProgress,
        game_loop::{apply_decision_context_with_dm, apply_priority_response_with_dm},
    };
    g.turn.priority_player = Some(A);
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, price - 1);
    assert!(activated(g, src).is_none(), "below activation cost");
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 1);
    let act = activated(g, src).expect("payable at the exact price");
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(act),
        &mut First,
    )
    .unwrap();
    for _ in 0..16 {
        if state.pending_activation.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("pending activation")
        };
        progress = apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, &mut First).unwrap();
    }
    assert!(state.pending_activation.is_none() && g.is_tapped(src));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert_eq!(g.stack.len(), 1);
}
fn sample(name: &str, x: bool, entry: bool) -> CardDefinition {
    let mut cost = vec![ManaSymbol::Generic(3)];
    if x {
        cost.push(ManaSymbol::X)
    }
    let mut d = CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![Artifact, Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .mana_cost(ManaCost::from_symbols(cost));
    if entry {
        d = d
            .with_ability(Ability::static_ability(
                StaticAbility::enters_with_counters(PLUS, 2),
            ))
            .with_etb(vec![Effect::gain_life(3)]);
    }
    d.build()
}
fn pending(g: &mut GameState, src: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == src);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn token(g: &mut GameState, ex: ObjectId, entry: bool) -> ObjectId {
    let ids = tokens(g);
    assert_eq!(ids.len(), 1);
    let id = ids[0];
    let o = g.object(id).unwrap();
    let card = g.object(ex).unwrap();
    assert_eq!(card.zone, Zone::Exile);
    assert_eq!(o.name, card.name);
    assert_eq!(o.mana_cost, card.mana_cost);
    assert_eq!(o.card_types, card.card_types);
    assert_eq!(UnifiedObjectSnapshot::from_object(o, g).mana_value(), 3);
    assert_eq!(g.counter_count(id, PLUS), if entry { 2 } else { 0 });
    assert_eq!(pending(g, id), usize::from(entry));
    if entry {
        resolve(g);
        assert_eq!(g.player(A).unwrap().life, 23);
    }
    id
}
fn imprint(g: &mut GameState, src: ObjectId, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Hand);
    let key = g.object(x).unwrap().stable_id;
    fire(g, src, true, None);
    let ex = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(ex).unwrap().zone, Zone::Exile);
    assert!(g.get_exiled_with_source_links(src).contains(&ex));
    ex
}
fn portal(c: &Case) {
    for remove_source in [false, true]
        .into_iter()
        .take(if c.scenario == "remove" { 2 } else { 1 })
    {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.scenario == "unlinked" {
            g.player_mut(A)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, 3);
            assert!(activated(&g, src).is_none());
            g.player_mut(A).unwrap().mana_pool.colorless = 0;
        }
        let entry = matches!(c.scenario.as_str(), "etb" | "enter");
        let ex = imprint(&mut g, src, &sample("Copy me", c.scenario == "x", entry));
        activate(&mut g, src, 3);
        if c.scenario == "remove" {
            g.move_object_by_effect(if remove_source { src } else { ex }, Zone::Hand)
                .unwrap();
        }
        resolve(&mut g);
        if c.scenario == "remove" && !remove_source {
            assert!(tokens(&g).is_empty());
        } else {
            assert!(g.stack.is_empty());
            let id = token(&mut g, ex, entry);
            assert_eq!(g.current_power(id), Some(if entry { 5 } else { 3 }));
            assert_eq!(g.current_toughness(id), Some(if entry { 6 } else { 4 }));
        }
    }
}
fn die(
    g: &mut GameState,
    src: ObjectId,
    d: &CardDefinition,
    who: PlayerId,
    animate: bool,
) -> ObjectId {
    let id = g.create_object_from_definition(d, who, Zone::Battlefield);
    if animate {
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                src,
                A,
                EffectTarget::Specific(id),
                Modification::AddCardTypes(vec![Creature]),
            )
            .until(Until::EndOfTurn),
        );
        g.refresh_continuous_state().unwrap();
        assert!(g.current_is_creature(id));
    }
    let grave = g.move_object_by_effect(id, Zone::Graveyard).unwrap();
    assert_eq!(pending(g, src), 1);
    grave
}
fn take(
    g: &mut GameState,
    src: ObjectId,
    d: &CardDefinition,
    who: PlayerId,
    animate: bool,
) -> ObjectId {
    let grave = die(g, src, d, who, animate);
    let key = g.object(grave).unwrap().stable_id;
    resolve(g);
    let ex = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(ex).unwrap().zone, Zone::Exile);
    assert!(g.get_exiled_with_source_links(src).contains(&ex));
    ex
}
fn end(g: &mut GameState) -> usize {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let ev = ironsmith::generate_step_trigger_events(g).unwrap();
    let mut q = TriggerQueue::new();
    q.entries.extend(check_delayed_triggers(g, &ev));
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn vat(c: &Case) {
    let k = c.scenario.as_str();
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let sample1 = sample("Initial", k == "x", k == "etb");
    if k == "empty" {
        activate(&mut g, src, 3);
        resolve(&mut g);
        assert!(tokens(&g).is_empty());
    } else if k == "instant" {
        let d = CardDefinitionBuilder::new(CardId::new(), "No permanent")
            .card_types(vec![Instant])
            .build();
        let ex = g.create_object_from_definition(&d, A, Zone::Exile);
        g.add_exiled_with_source_link(src, ex);
        g.imprint_card(src, ex);
        activate(&mut g, src, 3);
        resolve(&mut g);
        assert!(tokens(&g).is_empty());
        assert!(g.battlefield.contains(&src));
    } else {
        let artifact = CardDefinitionBuilder::new(CardId::new(), "Animated")
            .card_types(vec![Artifact])
            .mana_cost(ManaCost::from_generic(3))
            .build();
        let animate = matches!(k, "animate" | "noncreature");
        let mut ex = take(
            &mut g,
            src,
            if animate { &artifact } else { &sample1 },
            B,
            animate,
        );
        if k == "dies" {
            let t = g.create_token_object_from_definition(&sample1, A, Zone::Battlefield);
            g.move_object_by_effect(t, Zone::Graveyard).unwrap();
            assert_eq!(pending(&mut g, src), 0);
            let old = g.object(ex).unwrap().stable_id;
            take(&mut g, src, &sample1, A, false);
            assert!(
                g.player(B)
                    .unwrap()
                    .graveyard
                    .contains(&g.find_object_by_stable_id(old).unwrap())
            );
        } else if k == "decline" {
            for gone in [false, true] {
                let grave = die(&mut g, src, &sample1, A, false);
                if gone {
                    g.move_object_by_effect(grave, Zone::Hand).unwrap();
                }
                resolve_stack_entry_with(&mut g, &mut Accept(gone))
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.object(ex).unwrap().zone, Zone::Exile);
                assert_eq!(g.get_exiled_with_source_links(src), &[ex]);
                if !gone {
                    assert!(g.player(A).unwrap().graveyard.contains(&grave));
                }
            }
        } else {
            if k == "end" {
                assert_eq!(end(&mut g), 0);
            }
            activate(&mut g, src, 3);
            if k == "replace" {
                let old = g.object(ex).unwrap().stable_id;
                ex = take(&mut g, src, &artifact, A, true);
                assert!(
                    g.player(B)
                        .unwrap()
                        .graveyard
                        .contains(&g.find_object_by_stable_id(old).unwrap())
                );
            }
            resolve(&mut g);
            let t = token(&mut g, ex, k == "etb");
            assert!(g.object_has_ability(t, &StaticAbility::haste()));
            assert_eq!(g.current_is_creature(t), !animate && k != "replace");
            if k == "independent" {
                steal(&mut g, t);
                g.move_object_by_effect(ex, Zone::Hand).unwrap();
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            }
            if k == "end" {
                g.turn.turn_number += 1;
                g.turn.active_player = B;
                g.turn.priority_player = Some(B);
            }
            assert_eq!(end(&mut g), 1);
            if k == "stifle" {
                g.stack.pop().unwrap();
                g.turn.turn_number += 1;
                g.turn.active_player = B;
                assert_eq!(end(&mut g), 0);
                assert!(g.battlefield.contains(&t));
                assert!(g.object_has_ability(t, &StaticAbility::haste()));
            } else {
                resolve(&mut g);
                assert!(!g.battlefield.contains(&t));
            }
        }
    }
}
fn mox(c: &Case) {
    for pip in [None, Some(ManaSymbol::Colorless), Some(ManaSymbol::Red)] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if let Some(sym) = pip {
            let d = CardDefinitionBuilder::new(CardId::new(), "Imprint")
                .card_types(vec![Instant])
                .mana_cost(ManaCost::from_symbols(vec![sym]))
                .build();
            imprint(&mut g, src, &d);
        }
        let i = c
            .def
            .abilities
            .iter()
            .position(|a| matches!(&a.kind, AbilityKind::Activated(_)))
            .unwrap();
        ironsmith::special_actions::perform_activate_mana_ability(&mut g, A, src, i, &mut First)
            .unwrap();
        let p = &g.player(A).unwrap().mana_pool;
        assert_eq!(p.total(), u32::from(pip == Some(ManaSymbol::Red)));
        assert_eq!(u64::from(p.total()), p.red);
    }
}
fn duplicant(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let target =
        g.create_object_from_definition(&sample("Pattern", false, false), B, Zone::Battlefield);
    g.add_counters(src, PLUS, 2).unwrap();
    g.add_counters(target, PLUS, 4).unwrap();
    fire(&mut g, src, true, Some(target));
    assert_eq!(g.get_exiled_with_source_links(src).len(), 1);
    assert_eq!(
        (g.current_power(src), g.current_toughness(src)),
        (Some(5), Some(6))
    );
}
pub(super) fn run(c: &Case) {
    match c.name.as_str() {
        "Mimic Vat" => vat(c),
        "Soul Foundry" | "Prototype Portal" => portal(c),
        "Chrome Mox" => mox(c),
        "Duplicant" => duplicant(c),
        _ => gain(c),
    }
}
