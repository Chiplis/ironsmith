//! Observe pre-entry and resolution-time graveyard sizes separately.
use super::*;
use ironsmith::{
    AbilityKind, ChooseSpec, ColorSet, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol,
    ObjectFilter, PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry, StaticAbility,
    Subtype, Supertype, Target, TotalCost, TriggerQueue, compute_legal_actions,
    costs::Cost,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, DecisionContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn named(route: &str, name: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn body(types: &[CardType]) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Test card")
        .card_types(types.to_vec())
        .mana_cost(ManaCost::from_generic(1));
    if types.contains(&CardType::Creature) {
        b = b.power_toughness(PowerToughness::fixed(2, 2));
    }
    b.build()
}
fn fill(g: &mut GameState, p: PlayerId, zone: Zone, t: CardType, n: usize) {
    let d = body(&[t]);
    for _ in 0..n {
        g.create_object_from_definition(&d, p, zone);
    }
}
fn queue(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn push(g: &mut GameState, d: &CardDefinition, target: Option<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    let mut entry = StackEntry::new(id, A).with_targets(target.into_iter().collect());
    if d.card.name == "Send to Sleep" {
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            d.spell_effect.as_ref().unwrap(),
            A,
            Some(id),
            None,
        );
        assert!(reqs[0].legal_targets.contains(&entry.targets[0]));
        entry.target_assignments =
            ironsmith::game_loop::build_target_assignments(&reqs, &entry.targets, 0).unwrap();
    }
    if d.card.name == "Animist's Awakening" {
        entry.x_value = Some(3);
    }
    g.push_to_stack(entry);
    id
}
fn cast(g: &mut GameState, d: &CardDefinition, target: Option<Target>) -> ObjectId {
    let id = push(g, d, target);
    let stable = g.object(id).unwrap().stable_id;
    resolve(g);
    g.find_object_by_stable_id(stable).unwrap()
}
struct Select(ObjectId);
impl DecisionMaker for Select {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let t = Target::Object(self.0);
        if c.requirements.iter().any(|r| r.legal_targets.contains(&t)) {
            vec![t]
        } else {
            c.requirements
                .iter()
                .flat_map(|r| r.legal_targets.iter().take(r.min_targets).copied())
                .collect()
        }
    }
}
fn under(c: &Case, key: &str) {
    let d = if c.scenario.starts_with("shared:") {
        if key == "permanent" {
            named("terror-tide", "Terror Tide")
        } else {
            named("kraul-foragers", "Kraul Foragers")
        }
    } else {
        c.def.clone()
    };
    let n = d.card.name.as_str();
    for count in [1, 3] {
        let mut g = game();
        let recipient = creature(&mut g, "Recipient", 9, 10);
        let artifact = body(&[CardType::Artifact, CardType::Creature]);
        let mut grave = vec![];
        for _ in 0..count {
            grave.push(g.create_object_from_definition(&artifact, A, Zone::Graveyard));
        }
        fill(&mut g, A, Zone::Graveyard, CardType::Instant, 1);
        fill(&mut g, B, Zone::Graveyard, CardType::Creature, 1);
        fill(&mut g, A, Zone::Graveyard, CardType::Land, 1);
        if key == "under" && c.comment.starts_with("Because tokens") {
            // A token visits the graveyard but is never a creature card.
            let token = g.create_token_object_from_definition(&artifact, A, Zone::Battlefield);
            let transient = g.move_object_by_effect(token, Zone::Graveyard).unwrap();
            assert_eq!(
                g.object(transient).unwrap().kind,
                ironsmith::ObjectKind::Token
            );
            assert!(g.player(A).unwrap().graveyard.contains(&transient));
        }
        let x = count + i32::from(key == "permanent");
        if key == "self" {
            let old = g.create_object_from_definition(&d, A, Zone::Graveyard);
            let stable = g.object(old).unwrap().stable_id;
            g.push_to_stack(StackEntry::ability(
                recipient,
                A,
                vec![Effect::move_to_zone(
                    ChooseSpec::SpecificObject(old),
                    Zone::Battlefield,
                    false,
                )],
            ));
            resolve(&mut g);
            let id = g.find_object_by_stable_id(stable).unwrap();
            assert!(g.battlefield.contains(&id));
            assert_eq!(
                g.counter_count(id, PLUS),
                count as u32 + 1 + u32::from(n == "Undergrowth Scavenger")
            );
        } else if n == "Molderhulk" {
            let spell = if c.id == 43185 {
                let from = g.create_object_from_definition(&d, A, Zone::Graveyard);
                let id = g.move_object_by_effect(from, Zone::Stack).unwrap();
                g.push_to_stack(StackEntry::new(id, A));
                id
            } else {
                push(&mut g, &d, None)
            };
            let obj = g.object(spell).unwrap();
            let cost = obj.mana_cost.as_ref().unwrap();
            let quote = ironsmith::decision::calculate_effective_mana_cost(&g, A, obj, cost);
            assert_eq!(quote.mana_value() + count as u32, cost.mana_value());
        } else if n == "Souls of the Lost" {
            let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
            assert_eq!(g.current_power(src), Some(x));
            g.move_object_by_effect(grave[0], Zone::Hand).unwrap();
            assert_eq!(g.current_power(src), Some(x - 1));
        } else if n == "Song of Stupefaction" {
            let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(recipient)));
            assert_eq!(g.current_power(recipient), Some(9 - x));
        } else if matches!(n, "Necrotic Wound" | "Terror Tide") {
            cast(
                &mut g,
                &d,
                (n == "Necrotic Wound").then_some(Target::Object(recipient)),
            );
            g.move_object_by_effect(grave[0], Zone::Exile).unwrap();
            assert_eq!(g.current_power(recipient), Some(9 - x));
            assert_eq!(g.current_toughness(recipient), Some(10 - x));
        } else {
            let target = if n == "Chupacabra Echo" {
                g.create_object_from_definition(&artifact, B, Zone::Battlefield)
            } else {
                recipient
            };
            let src = cast(&mut g, &d, None);
            let mut q = queue(&mut g);
            if matches!(n, "Golgari Raiders" | "Rhizome Lurcher") {
                assert_eq!(g.counter_count(src, PLUS), count as u32);
                continue;
            }
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Select(target)).unwrap();
            let base = g.current_power(src).unwrap();
            resolve(&mut g);
            g.move_object_by_effect(grave[0], Zone::Exile).unwrap();
            match n {
                "Kraul Foragers" => assert_eq!(g.player(A).unwrap().life, 20 + x),
                "Lotleth Giant" => assert_eq!(g.player(B).unwrap().life, 20 - x),
                "Kraul Harpooner" => assert_eq!(g.current_power(src), Some(base + x)),
                "Moodmark Painter" | "Vigorspore Wurm" => {
                    assert_eq!(g.current_power(target), Some(9 + x))
                }
                "Chupacabra Echo" => assert_eq!(g.current_power(target), Some(2 - x)),
                "Izoni, Thousand-Eyed" => assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&id| g.current_has_subtype(id, Subtype::Insect))
                        .count(),
                    x as usize
                ),
                _ => unreachable!("{n}"),
            }
        }
    }
}
fn threshold(c: &Case, key: &str) {
    for n in [6, 7] {
        let mut g = game();
        fill(&mut g, A, Zone::Graveyard, CardType::Land, n);
        fill(&mut g, B, Zone::Graveyard, CardType::Land, 7);
        let ok = n == 7;
        if key == "soil" {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let number = if c.name == "Decaying Soil" {
                for _ in 0..2 {
                    creature(&mut g, "Victim", 2, 2);
                }
                g.push_to_stack(StackEntry::ability(
                    id,
                    A,
                    vec![Effect::move_to_zone(
                        ChooseSpec::All(ObjectFilter::creature().in_zone(Zone::Battlefield)),
                        Zone::Graveyard,
                        false,
                    )],
                ));
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().graveyard.len(), n + 2);
                2
            } else {
                g.move_object_by_effect(id, Zone::Graveyard).unwrap();
                1
            };
            assert_eq!(queue(&mut g).entries.len(), if ok { number } else { 0 });
            continue;
        }
        match c.name.as_str() {
            "Grizzly Fate" => {
                cast(&mut g, &c.def, None);
                assert_eq!(g.battlefield.len(), if ok { 4 } else { 2 });
            }
            "Lightning Surge" => {
                cast(&mut g, &c.def, Some(Target::Player(B)));
                assert_eq!(g.player(B).unwrap().life, if ok { 14 } else { 16 });
            }
            "Repentant Vampire" => {
                let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                assert_eq!(
                    g.current_colors(id),
                    Some(if ok { ColorSet::WHITE } else { ColorSet::BLACK })
                );
            }
            "Centaur Chieftain" | "Cephalid Sage" => {
                fill(&mut g, A, Zone::Library, CardType::Land, 3);
                let id = cast(&mut g, &c.def, None);
                let mut q = queue(&mut g);
                assert_eq!(q.entries.len(), usize::from(ok));
                if ok {
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                    let old = g.player(A).unwrap().graveyard[0];
                    g.move_object_by_effect(old, Zone::Exile).unwrap();
                    resolve(&mut g);
                    if c.name == "Cephalid Sage" {
                        assert_eq!(g.player(A).unwrap().hand.len(), 1);
                    } else {
                        assert!(g.object_has_ability(id, &StaticAbility::trample()));
                    }
                }
            }
            _ => unreachable!(),
        }
    }
}
fn types(c: &Case, key: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let p = if c.name == "Nighthawk Scavenger" {
        B
    } else {
        A
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "Snow creature")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .supertypes(vec![Supertype::Snow, Supertype::Legendary])
        .subtypes(vec![Subtype::Human])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    g.create_object_from_definition(&d, p, Zone::Graveyard);
    if key == "bolt" {
        let spell = CardDefinitionBuilder::new(CardId::new(), "Three damage")
            .card_types(vec![CardType::Instant])
            .with_spell_effect(vec![Effect::deal_damage(3, ChooseSpec::SpecificObject(id))])
            .build();
        assert_eq!(g.current_toughness(id), Some(3));
        cast(&mut g, &spell, None);
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert!(g.battlefield.contains(&id));
        assert_eq!(g.current_toughness(id), Some(4));
        assert_eq!(g.damage_on(id), 3);
        return;
    }
    let check = |g: &GameState, n: i32| {
        if c.name == "Nighthawk Scavenger" {
            assert_eq!(g.current_power(id), Some(n + 1));
        } else {
            assert_eq!(
                (g.current_power(id), g.current_toughness(id)),
                (Some(n), Some(n + 1))
            );
        }
    };
    check(&g, 2);
    for t in [CardType::Artifact, CardType::Creature] {
        fill(&mut g, p, Zone::Graveyard, t, 10);
    }
    check(&g, 2);
    for (i, t) in [
        CardType::Battle,
        CardType::Enchantment,
        CardType::Instant,
        CardType::Kindred,
        CardType::Land,
        CardType::Planeswalker,
        CardType::Sorcery,
    ]
    .into_iter()
    .enumerate()
    {
        fill(&mut g, p, Zone::Graveyard, t, 1);
        check(&g, 3 + i as i32);
    }
}
fn eight(c: &Case) {
    let d = if c.scenario.starts_with("shared:") {
        named("nimana-skitter-sneak", "Nimana Skitter-Sneak")
    } else {
        c.def.clone()
    };
    let name = d.card.name.as_str();
    for second in [7, 11] {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        g.turn.active_player = A;
        g.turn.priority_player = Some(A);
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let subject = if name == "Mind Carver" {
            let body = creature(&mut g, "Bearer", 2, 2);
            assert!(g.attach_object_to_target(id, AttachmentTarget::Object(body)));
            body
        } else {
            id
        };
        g.remove_summoning_sickness(subject);
        let base = g.current_power(subject).unwrap();
        let check = |g: &GameState, ok: bool| match name {
            "Merfolk Windrobber" => assert_eq!(
                compute_legal_actions(g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id)),
                ok
            ),
            "Relic Golem" | "Expedition Lookout" => {
                assert_eq!(ironsmith::can_attack(g.object(id).unwrap(), g), ok)
            }
            _ => {
                let bonus = match name {
                    "Blackbloom Rogue" | "Tenured Oilcaster" => 3,
                    "Mind Carver" => 2,
                    _ => 1,
                };
                assert_eq!(
                    g.current_power(subject),
                    Some(base + if ok { bonus } else { 0 })
                );
            }
        };
        fill(&mut g, A, Zone::Graveyard, CardType::Land, 9);
        fill(&mut g, B, Zone::Graveyard, CardType::Land, 7);
        fill(&mut g, PlayerId(2), Zone::Graveyard, CardType::Land, 7);
        check(&g, false);
        fill(&mut g, B, Zone::Graveyard, CardType::Land, 1);
        check(&g, true);
        fill(&mut g, B, Zone::Graveyard, CardType::Land, 4);
        fill(
            &mut g,
            PlayerId(2),
            Zone::Graveyard,
            CardType::Land,
            second - 7,
        );
        check(&g, true);
        g.leave_game(B).unwrap();
        check(&g, second >= 8);
    }
}
fn mastery(c: &Case) {
    let d = if c.scenario.starts_with("shared:") {
        named("kytheon-s-tactics", "Kytheon's Tactics")
    } else {
        c.def.clone()
    };
    for ok in [false, true] {
        let mut g = game();
        let target = creature(&mut g, "Target", 2, 5);
        let peer = creature(&mut g, "Peer", 2, 5);
        fill(&mut g, A, Zone::Graveyard, CardType::Instant, 1);
        fill(&mut g, A, Zone::Graveyard, CardType::Creature, 1);
        fill(&mut g, B, Zone::Graveyard, CardType::Sorcery, 1);
        let n = d.card.name.as_str();
        if n == "Swift Reckoning" {
            g.tap(target);
            g.turn.phase = Phase::Combat;
            g.player_mut(A).unwrap().mana_pool.white = 2;
            if ok {
                fill(&mut g, A, Zone::Graveyard, CardType::Sorcery, 1);
            }
            let id = g.create_object_from_definition(&d, A, Zone::Hand);
            assert_eq!(offer(&g, id).is_some(), ok);
            continue;
        }
        let spell = push(
            &mut g,
            &d,
            match n {
                "Dark Dabbling" | "Send to Sleep" => Some(Target::Object(target)),
                "Exquisite Firecraft" => Some(Target::Player(B)),
                _ => None,
            },
        );
        if ok {
            fill(&mut g, A, Zone::Graveyard, CardType::Sorcery, 1);
        }
        match n {
            "Gideon's Phalanx" => {
                resolve(&mut g);
                assert_eq!(g.battlefield.len(), 6);
                for &x in g.battlefield.iter() {
                    assert_eq!(
                        g.object_has_ability(x, &StaticAbility::indestructible()),
                        ok
                    );
                }
            }
            "Kytheon's Tactics" => {
                resolve(&mut g);
                assert_eq!(g.current_power(peer), Some(4));
                assert_eq!(g.object_has_ability(peer, &StaticAbility::vigilance()), ok);
            }
            "Animist's Awakening" => {
                let old =
                    g.create_object_from_definition(&body(&[CardType::Land]), A, Zone::Battlefield);
                g.tap(old);
                fill(&mut g, A, Zone::Library, CardType::Land, 2);
                resolve(&mut g);
                assert!(g.is_tapped(old));
                assert_eq!(g.battlefield.len(), 5);
                for &id in g.battlefield.iter() {
                    if id != old && g.current_has_card_type(id, CardType::Land) {
                        assert_eq!(g.is_tapped(id), !ok);
                    }
                }
            }
            "Dark Dabbling" => {
                fill(&mut g, A, Zone::Library, CardType::Land, 1);
                resolve(&mut g);
                for id in [target, peer] {
                    g.push_to_stack(StackEntry::ability(
                        id,
                        A,
                        vec![Effect::destroy(ChooseSpec::SpecificObject(id))],
                    ));
                    resolve(&mut g);
                    assert_eq!(g.battlefield.contains(&id), id == target || ok);
                }
            }
            "Exquisite Firecraft" => {
                g.push_to_stack(StackEntry::ability(
                    peer,
                    B,
                    vec![
                        Effect::counter(ChooseSpec::SpecificObject(spell)),
                        Effect::gain_life(1),
                    ],
                ));
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().life, 21);
                assert_eq!(g.stack.len(), usize::from(ok));
                if ok {
                    resolve(&mut g);
                    assert_eq!(g.player(B).unwrap().life, 17);
                }
            }
            "Send to Sleep" => {
                resolve(&mut g);
                assert!(g.is_tapped(target));
                g.next_turn();
                g.next_turn();
                assert_eq!(g.turn.active_player, A);
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(ironsmith::Step::Untap);
                g.refresh_continuous_state().unwrap();
                ironsmith::turn::execute_untap_step(&mut g);
                assert_eq!(g.is_tapped(target), ok);
            }
            _ => unreachable!(),
        }
    }
}
fn mill(c: &Case, key: &str) {
    for n in [0, 1, 2, 3] {
        let mut g = game();
        if key == "bruvac" {
            // Use distinct names to model copies that survive the legend rule.
            for i in 0..n {
                let mut d = c.def.clone();
                d.card.id = CardId::new();
                d.card.name = format!("Bruvac {i}");
                g.create_object_from_definition(&d, A, Zone::Battlefield);
            }
            let src = creature(&mut g, "Mill source", 1, 1);
            for p in [A, B] {
                fill(&mut g, p, Zone::Library, CardType::Land, 10);
                g.push_to_stack(StackEntry::ability(
                    src,
                    A,
                    vec![Effect::mill_player(1, PlayerFilter::Specific(p))],
                ));
                resolve(&mut g);
                assert_eq!(
                    g.player(p).unwrap().graveyard.len(),
                    if p == A { 1 } else { 1 << n }
                );
            }
            continue;
        }
        if key == "arbor" {
            let card = body(&[CardType::Land, CardType::Creature]);
            g.create_object_from_definition(&card, A, Zone::Library);
        } else {
            fill(&mut g, A, Zone::Library, CardType::Land, 3 - n);
            fill(&mut g, A, Zone::Library, CardType::Creature, n);
        }
        if key == "mole" && c.id == 52240 {
            let rip = named("rest-in-peace", "Rest in Peace");
            g.create_object_from_definition(&rip, B, Zone::Battlefield);
        }
        if key == "millipede" {
            fill(&mut g, A, Zone::Graveyard, CardType::Creature, 2);
        }
        if matches!(key, "nonlands" | "rad") {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if key == "rad" {
                g.add_player_counters_with_source(A, CounterType::Rad, 3, None, None)
                    .unwrap();
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                resolve(&mut g);
                assert_eq!(
                    g.player(A).unwrap().counter_count(CounterType::Rad),
                    3 - n as u32
                );
                assert_eq!(g.player(A).unwrap().life, 20 + n as i32);
            } else {
                g.push_to_stack(StackEntry::ability(src, A, vec![Effect::mill(3)]));
                resolve(&mut g);
                assert_eq!(queue(&mut g).entries.len(), n);
            }
            assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
            continue;
        }
        let src = cast(&mut g, &c.def, None);
        let mut q = queue(&mut g);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g);
        match key {
            "once" => {
                assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
                assert_eq!(queue(&mut g).entries.len(), usize::from(n != 0));
            }
            "millipede" => assert_eq!(g.counter_count(src, PLUS), 2 + n as u32),
            "arbor" => {
                for ty in [Subtype::Treasure, Subtype::Insect] {
                    assert_eq!(
                        g.battlefield
                            .iter()
                            .filter(|&&id| g.current_has_subtype(id, ty))
                            .count(),
                        1
                    );
                }
                assert_eq!(g.battlefield.len(), 3);
            }
            "mole" => {
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(n > 0));
                assert_eq!(g.counter_count(src, PLUS), u32::from(n == 0));
                if c.id == 52240 {
                    assert_eq!(g.objects_in_zone(Zone::Exile).len(), 3 - usize::from(n > 0));
                }
            }
            _ => unreachable!(),
        }
    }
}
fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn pay(g: &mut GameState, id: ObjectId, helper: Option<ObjectId>) -> ObjectId {
    let stable = g.object(id).unwrap().stable_id;
    let action = offer(g, id).expect("graveyard cast should be payable");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut result = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut First,
    )
    .unwrap();
    for _ in 0..32 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = result else {
            panic!("cast interrupted")
        };
        result = match &ctx {
            DecisionContext::Distribute(dist) => {
                let mut amounts: Vec<_> = dist
                    .targets
                    .iter()
                    .map(|x| (x.target, dist.min_per_target))
                    .collect();
                let remaining = dist.total - amounts.len() as u32 * dist.min_per_target;
                amounts[0].1 += remaining;
                apply_priority_response_with_dm(
                    g,
                    &mut q,
                    &mut state,
                    &PriorityResponse::Distribution(amounts),
                    &mut First,
                )
            }
            _ => apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, &mut Pick(helper)),
        }
        .unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    let now = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(now).unwrap().zone, Zone::Stack);
    now
}
struct Pick(Option<ObjectId>);
impl DecisionMaker for Pick {
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(x) = self.0
            && c.candidates.iter().any(|a| a.id == x && a.legal)
        {
            return vec![x];
        }
        First.decide_objects(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(x) = self.0
            && let Some(o) = c.options.iter().find(|o| o.object_id == Some(x))
        {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
}
fn harmony(c: &Case, key: &str, cost: &str) {
    let d = if c.scenario.starts_with("shared:") {
        named("unending-whisper", "Unending Whisper")
    } else {
        c.def.clone()
    };
    let mut g = game();
    let helper = creature(&mut g, "Singer", 3, 4);
    let id = g.create_object_from_definition(&d, A, Zone::Library);
    let stable = g.object(id).unwrap().stable_id;
    g.push_to_stack(StackEntry::ability(helper, A, vec![Effect::mill(1)]));
    resolve(&mut g);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Graveyard);
    assert_eq!(g.turn.priority_player, Some(A));
    fill(&mut g, A, Zone::Library, CardType::Land, 6);
    let mut generic = 0u64;
    let mut colors = vec![];
    for pip in cost.split(['{', '}']).filter(|s| !s.is_empty()) {
        match pip {
            "X" => generic = 3,
            "R" => colors.push(ManaSymbol::Red),
            "G" => colors.push(ManaSymbol::Green),
            "U" => colors.push(ManaSymbol::Blue),
            _ => generic = pip.parse().unwrap(),
        }
    }
    let tap = matches!(key, "cost" | "colored");
    if key == "colored" {
        let mut poor = g.clone();
        let pool = &mut poor.player_mut(A).unwrap().mana_pool;
        for &color in &colors[1..] {
            pool.add(color, 1);
        }
        pool.colorless = generic + 1;
        assert!(
            offer(&poor, id).is_none(),
            "tapping cannot cover a missing colored pip"
        );
    }
    for color in colors {
        g.player_mut(A).unwrap().mana_pool.add(color, 1);
    }
    g.player_mut(A).unwrap().mana_pool.colorless = if tap {
        generic.saturating_sub(3)
    } else {
        generic
    };
    if !tap {
        g.tap(helper);
    }
    if key == "timing" {
        g.turn.phase = Phase::Combat;
        assert_eq!(offer(&g, id).is_some(), d.card.is_instant());
        g.turn.phase = Phase::FirstMain;
    }
    assert!(offer(&g, id).is_some());
    let spell = pay(&mut g, id, tap.then_some(helper));
    if tap {
        assert!(g.is_tapped(helper));
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    }
    if key == "exit" {
        for e in [
            Effect::counter(ChooseSpec::SpecificObject(spell)),
            Effect::move_to_zone(ChooseSpec::SpecificObject(spell), Zone::Hand, false),
        ] {
            let mut copy = g.clone();
            copy.push_to_stack(StackEntry::ability(helper, A, vec![e]));
            resolve(&mut copy);
            assert_eq!(
                copy.object(copy.find_object_by_stable_id(stable).unwrap())
                    .unwrap()
                    .zone,
                Zone::Exile
            );
        }
    }
    resolve(&mut g);
    assert_eq!(
        g.object(g.find_object_by_stable_id(stable).unwrap())
            .unwrap()
            .zone,
        Zone::Exile
    );
}
fn grant(c: &Case, key: &str) {
    let d = if c.scenario.starts_with("shared:") {
        named("past-in-flames", "Past in Flames")
    } else {
        c.def.clone()
    };
    for blue in [true, false] {
        let mut g = game();
        let mut b = CardDefinitionBuilder::new(CardId::new(), "Flashback test")
            .card_types(vec![CardType::Instant])
            .with_spell_effect(vec![Effect::gain_life(1)]);
        if key != "none" || blue {
            b = b.mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Blue]));
        }
        if key == "multiple" {
            b = b.flashback(ManaCost::from_symbols(vec![ManaSymbol::Red]));
        }
        if key == "additional" {
            b = b
                .overload(ManaCost::new())
                .kicker(TotalCost::from_cost(Cost::life(2)));
        }
        let mut test = b.build();
        if key == "additional" {
            test.additional_cost = TotalCost::from_cost(Cost::life(3));
        }
        let id = g.create_object_from_definition(&test, A, Zone::Graveyard);
        let stable = g.object(id).unwrap().stable_id;
        match d.card.name.as_str() {
            "Past in Flames" | "Flashback" => {
                cast(
                    &mut g,
                    &d,
                    (d.card.name == "Flashback").then_some(Target::Object(id)),
                );
            }
            "Return the Past" | "Lier, Disciple of the Drowned" => {
                g.create_object_from_definition(&d, A, Zone::Battlefield);
            }
            _ => {
                let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
                let effects = d
                    .abilities
                    .iter()
                    .find_map(|a| match &a.kind {
                        AbilityKind::Triggered(t) if d.card.name != "Dralnu, Lich Lord" => {
                            Some(t.effects.clone())
                        }
                        AbilityKind::Activated(t) if d.card.name == "Dralnu, Lich Lord" => {
                            Some(t.effects.clone())
                        }
                        _ => None,
                    })
                    .unwrap();
                let mut entry = StackEntry::ability(src, A, effects);
                if d.card.name != "Backdraft Hellkite" {
                    entry = entry.with_targets(vec![Target::Object(id)]);
                }
                g.push_to_stack(entry);
                resolve(&mut g);
            }
        }
        if key == "additional" {
            assert!(
                offer(&g, id).is_none(),
                "overload does not replace the flashback cost"
            );
        }
        g.player_mut(A).unwrap().mana_pool.add(
            if blue || key == "none" {
                ManaSymbol::Blue
            } else {
                ManaSymbol::Red
            },
            1,
        );
        let legal = blue || key == "multiple";
        assert_eq!(offer(&g, id).is_some(), legal);
        if legal {
            pay(&mut g, id, None);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            if key == "additional" {
                assert!(g.stack.last().unwrap().optional_costs_paid.was_kicked());
                assert_eq!(g.player(A).unwrap().life, 15);
            }
            resolve(&mut g);
            assert_eq!(
                g.object(g.find_object_by_stable_id(stable).unwrap())
                    .unwrap()
                    .zone,
                Zone::Exile
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    let mut parts = c.scenario.trim_start_matches("shared:").split(':');
    let key = parts.next().unwrap();
    match key {
        "grant" => grant(c, parts.next().unwrap()),
        "harmony" => harmony(c, parts.next().unwrap(), parts.next().unwrap()),
        "under" | "permanent" | "self" => under(c, key),
        "threshold" | "soil" => threshold(c, key),
        "eight" => eight(c),
        "types" | "bolt" => types(c, key),
        "mastery" => mastery(c),
        "delirium" => {
            for n in [3, 4] {
                let mut g = game();
                let id = creature(&mut g, "Target", 3, 4);
                for &ty in [
                    CardType::Creature,
                    CardType::Artifact,
                    CardType::Land,
                    CardType::Enchantment,
                ]
                .iter()
                .take(n)
                {
                    fill(&mut g, A, Zone::Graveyard, ty, 1);
                }
                cast(&mut g, &c.def, Some(Target::Object(id)));
                if c.name == "Unholy Heat" {
                    assert_eq!(g.damage_on(id), if n == 4 { 6 } else { 2 });
                } else {
                    assert_eq!(g.counter_count(id, PLUS), if n == 4 { 3 } else { 2 });
                }
            }
        }
        _ => mill(c, key),
    }
}
