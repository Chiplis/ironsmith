//! Multiplayer decisions and rule changes when a player leaves the game.
//! Printed triggers are put on the stack after their trigger condition.
use super::*;
use ironsmith::{
    Ability, AbilityKind, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol,
    ObjectFilter, PlayerFilter, StackEntry, StaticAbility, Subtype, Target, TriggerEvent,
    TriggerQueue, Until, check_triggers, compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{SelectObjectsContext, SelectOptionsContext},
    effects::MoveToZoneEffect,
    events::SpellCastEvent,
    game_loop::{put_triggers_on_stack, resolve_stack_entry_with},
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
fn table() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn witness(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature, CardType::Artifact])
        .subtypes(vec![Subtype::Rogue])
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::White]))
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn stack(g: &mut GameState, d: &CardDefinition, targets: Vec<Target>) -> ObjectId {
    let spell = d.spell_effect.is_some();
    let id = g.create_object_from_definition(
        d,
        A,
        if spell {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    let entry = if spell {
        StackEntry::new(id, A)
    } else {
        let t = d
            .abilities
            .iter()
            .filter_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(t),
                _ => None,
            })
            .last()
            .unwrap();
        StackEntry::ability(id, A, t.effects.clone())
    };
    g.push_to_stack(entry.with_targets(targets));
    id
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
#[derive(Default)]
struct Choices {
    mode: usize,
    players: Vec<PlayerId>,
    before: Vec<(i32, usize, usize, usize)>,
    ballots: Vec<PlayerId>,
}
impl DecisionMaker for Choices {
    fn decide_boolean(
        &mut self,
        _: &GameState,
        ctx: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        // Accept Selvala's optional free placements after the ballot.
        !self.ballots.is_empty() && ctx.can_accept
    }
    fn decide_options(&mut self, g: &GameState, x: &SelectOptionsContext) -> Vec<usize> {
        if x.ballot.is_some() {
            self.ballots.push(x.player);
            return vec![usize::from(x.player == B)];
        }
        if x.description == "Choose a mode" {
            self.players.push(x.player);
            assert_eq!((x.min, x.max), (1, 1));
            assert_eq!(x.options.iter().filter(|a| a.legal).count(), 2);
            self.before.push((
                g.player(B).unwrap().life,
                g.player(B).unwrap().hand.len(),
                g.player(A).unwrap().hand.len(),
                g.battlefield.len(),
            ));
            return vec![self.mode];
        }
        First.decide_options(g, x)
    }
    fn decide_objects(&mut self, g: &GameState, x: &SelectObjectsContext) -> Vec<ObjectId> {
        if x.ballot.is_some() {
            self.ballots.push(x.player);
        }
        if x.min == 0 && x.player == A {
            return x
                .candidates
                .iter()
                .filter(|o| o.legal)
                .take(x.max.unwrap_or(1))
                .map(|o| o.id)
                .collect();
        }
        First.decide_objects(g, x)
    }
}
fn choice(c: &Case, key: &str) {
    let proxy;
    let d = if key.starts_with("shared:") {
        proxy = subject(&json!({"route":"the-dalek-emperor","faces":["The Dalek Emperor"]}));
        &proxy[0]
    } else {
        &c.def
    };
    for mode in 0..=1 {
        let mut g = table();
        for p in [A, B, C] {
            for _ in 0..6 {
                witness(&mut g, p, Zone::Library);
            }
            for _ in 0..3 {
                witness(&mut g, p, Zone::Hand);
            }
        }
        let name = d.card.name.as_str();
        let single = key == "single";
        let targets = match name {
            "This Is How It Ends" => vec![Target::Object(witness(&mut g, B, Zone::Battlefield))],
            "Great Intelligence's Plan" => vec![Target::Player(B)],
            "The Dalek Emperor" if !key.ends_with("impossible") => {
                for p in [B, C] {
                    witness(&mut g, p, Zone::Battlefield);
                }
                vec![]
            }
            "Missy" => {
                witness(&mut g, A, Zone::Battlefield);
                vec![]
            }
            _ => vec![],
        };
        stack(&mut g, d, targets);
        let start = g.battlefield.len();
        let mut dm = Choices {
            mode,
            ..Default::default()
        };
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        if single {
            assert_eq!(dm.players, [B]);
            if name == "This Is How It Ends" {
                assert_eq!(g.player(B).unwrap().life, if mode == 0 { 15 } else { 20 });
                assert!(g.battlefield.is_empty());
            } else {
                assert_eq!(
                    g.player(B).unwrap().hand.len(),
                    if mode == 0 { 0 } else { 3 }
                );
            }
        } else {
            assert_eq!(dm.players, [B, C]);
            let (life, hand, ours, field) = dm.before[1];
            match name {
                "The Dalek Emperor" => {
                    let delta = if mode == 1 {
                        1
                    } else if key.ends_with("impossible") {
                        0
                    } else {
                        -1
                    };
                    assert_eq!(field as i32, start as i32 + delta);
                    assert_eq!(g.battlefield.len() as i32, start as i32 + 2 * delta);
                }
                "Sycorax Commander" => {
                    assert_eq!((life, hand), if mode == 0 { (20, 2) } else { (17, 3) });
                    assert_eq!(
                        (g.player(C).unwrap().life, g.player(C).unwrap().hand.len()),
                        (life, hand)
                    );
                }
                "Ensnared by the Mara" => {
                    assert_eq!(life, if mode == 0 { 20 } else { 16 });
                    assert_eq!(g.player(C).unwrap().life, life);
                    // A nonland found in the first branch can already be on the stack.
                    for p in [B, C] {
                        assert_eq!(
                            g.player(p).unwrap().library.len(),
                            if mode == 0 { 5 } else { 2 }
                        );
                    }
                    if mode == 0 {
                        assert_eq!(g.exile.len() + g.stack.len(), 2);
                        for s in &g.stack {
                            assert_eq!(s.controller, A);
                        }
                    } else {
                        assert_eq!(g.exile.len(), 8);
                        assert!(g.stack.is_empty());
                    }
                }
                "Missy" => {
                    assert_eq!((life, ours), if mode == 0 { (19, 3) } else { (20, 4) });
                    assert_eq!(g.player(C).unwrap().life, life);
                }
                _ => unreachable!(),
            }
        }
    }
}

fn ballot(c: &Case, key: &str) {
    let mut g = table();
    for p in [A, B, C] {
        for _ in 0..4 {
            witness(&mut g, p, Zone::Library);
            witness(&mut g, p, Zone::Hand);
            witness(&mut g, p, Zone::Battlefield);
        }
    }
    let proxy;
    let d = if key == "shared:finish" {
        proxy = subject(
            &json!({"route":"elrond-of-the-white-council","faces":["Elrond of the White Council"]}),
        );
        &proxy[0]
    } else {
        &c.def
    };
    let watcher = subject(&json!({"route":"grudge-keeper","faces":["Grudge Keeper"]})).remove(0);
    let observer = g.create_object_from_definition(&watcher, A, Zone::Battlefield);
    let src = stack(&mut g, d, vec![]);
    let before = g.battlefield.len();
    let mut dm = Choices::default();
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(dm.ballots, [A, B, C]);
    if key == "tally" {
        match c.name.as_str() {
            "Capital Punishment" => {
                for p in [B, C] {
                    assert_eq!(g.player(p).unwrap().hand.len(), 3);
                }
                assert_eq!(g.battlefield.len(), before - 4);
            }
            "Expropriate" => {
                assert_eq!(g.turn_store.extra_turns.len(), 2);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&id| g.current_controller(id) == Some(B))
                        .count(),
                    3
                );
            }
            "Lieutenants of the Guard" => {
                assert_eq!(g.counter_count(src, CounterType::PlusOnePlusOne), 2);
                assert_eq!(g.battlefield.len(), before + 1);
            }
            "Messenger Jays" => {
                assert_eq!(g.counter_count(src, CounterType::PlusOnePlusOne), 2);
                assert_eq!(g.player(A).unwrap().library.len(), 3);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            }
            "Orchard Elemental" => {
                assert_eq!(g.counter_count(src, CounterType::PlusOnePlusOne), 4);
                assert_eq!(g.player(A).unwrap().life, 23);
            }
            "Selvala's Stampede" => {
                assert_eq!(g.player(A).unwrap().library.len(), 2);
                assert_eq!(g.player(A).unwrap().hand.len(), 3);
                assert_eq!(g.battlefield.len(), before + 3);
            }
            _ => unreachable!(),
        }
    } else {
        assert!(!g.stack.iter().any(|e| e.object_id == observer));
        let mut q = TriggerQueue::new();
        put_triggers_on_stack(&mut g, &mut q).unwrap();
        assert_eq!(
            g.stack.iter().filter(|e| e.object_id == observer).count(),
            1
        );
    }
}
fn archetype(c: &Case, key: &str) {
    let keyword = match c.name.as_str() {
        "Archetype of Aggression" => StaticAbility::trample(),
        "Archetype of Courage" => StaticAbility::first_strike(),
        "Archetype of Endurance" => StaticAbility::hexproof(),
        "Archetype of Finality" => StaticAbility::deathtouch(),
        "Archetype of Imagination" => StaticAbility::flying(),
        _ => unreachable!(),
    };
    let mut g = table();
    let d = CardDefinitionBuilder::new(CardId::new(), "Bearer")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .with_ability(Ability::static_ability(keyword.clone()))
        .build();
    let own = witness(&mut g, A, Zone::Battlefield);
    let early = g.create_object_from_definition(&d, B, Zone::Battlefield);
    assert!(g.object_has_ability(early, &keyword));
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let late = g.create_object_from_definition(&d, C, Zone::Battlefield);
    g.refresh_continuous_state().unwrap();
    assert!(g.object_has_ability(own, &keyword));
    assert!(!g.object_has_ability(early, &keyword) && !g.object_has_ability(late, &keyword));
    if key == "mirror" {
        let opposing = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
        g.refresh_continuous_state().unwrap();
        for id in [src, opposing, own, early, late] {
            assert!(!g.object_has_ability(id, &keyword));
        }
    } else {
        let plain = witness(&mut g, C, Zone::Battlefield);
        if key == "spell" {
            let grant = Effect::grant_abilities_all(
                ObjectFilter::creature(),
                vec![keyword.clone()],
                Until::EndOfTurn,
            );
            g.push_to_stack(StackEntry::ability(plain, C, vec![grant]));
            resolve(&mut g);
            assert!(!g.object_has_ability(plain, &keyword));
        }
        g.move_object_by_effect(src, Zone::Exile).unwrap();
        g.refresh_continuous_state().unwrap();
        assert!(g.object_has_ability(early, &keyword) && g.object_has_ability(late, &keyword));
        assert!(!g.object_has_ability(plain, &keyword));
    }
}
fn grave(c: &Case) {
    let mut g = table();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let rogue = witness(&mut g, A, Zone::Battlefield);
    if c.name == "Mind Carver" {
        assert!(g.attach_object_to_target(id, AttachmentTarget::Object(rogue)));
    }
    let probe = |g: &mut GameState| {
        g.refresh_continuous_state().unwrap();
        match c.name.as_str() {
            "Merfolk Windrobber" => i32::from(
                compute_legal_actions(g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id)),
            ),
            "Relic Golem" => i32::from(g.can_block(id)),
            "Mind Carver" | "Soaring Thought-Thief" => g.current_power(rogue).unwrap(),
            _ => g.current_power(id).unwrap(),
        }
    };
    let low = probe(&mut g);
    for _ in 0..7 {
        witness(&mut g, C, Zone::Graveyard);
    }
    assert_eq!(probe(&mut g), low);
    witness(&mut g, C, Zone::Graveyard);
    assert!(probe(&mut g) > low);
    assert!(g.leave_game(C).unwrap());
    assert_eq!(probe(&mut g), low);
}
fn count(c: &Case) {
    for left in [false, true] {
        let mut g = table();
        if c.name == "Blazing Sunsteel" {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let host = witness(&mut g, A, Zone::Battlefield);
            assert!(g.attach_object_to_target(id, AttachmentTarget::Object(host)));
            assert_eq!(g.current_power(host), Some(4));
            assert!(g.leave_game(C).unwrap());
            assert_eq!(g.current_power(host), Some(3));
            break;
        }
        for _ in 0..3 {
            witness(&mut g, A, Zone::Library);
        }
        stack(&mut g, &c.def, vec![]);
        if left {
            assert!(g.leave_game(C).unwrap());
        }
        resolve(&mut g);
        let n = 2 - usize::from(left);
        if c.name == "Voice of Many" {
            assert_eq!(g.player(A).unwrap().hand.len(), n);
        } else {
            assert_eq!(g.battlefield.len(), 1 + n);
        }
    }
}
fn entry(g: &mut GameState, def: &CardDefinition, p: PlayerId, tapped: bool) -> ObjectId {
    let id = g.create_object_from_definition(def, p, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    let mut move_it =
        MoveToZoneEffect::new(ChooseSpec::SpecificObject(id), Zone::Battlefield, false);
    move_it.enters_tapped = tapped;
    let s = witness(g, p, Zone::Battlefield);
    g.push_to_stack(StackEntry::ability(s, p, vec![Effect::new(move_it)]));
    resolve(g);
    let x = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn all(c: &Case) {
    let mut g = table();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    for p in [A, B, C] {
        let id = witness(&mut g, p, Zone::Stack);
        match c.name.as_str() {
            "Kismet" | "Frozen Aether" => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Artifact")
                    .card_types(vec![CardType::Artifact])
                    .build();
                let x = entry(&mut g, &d, p, false);
                assert_eq!(g.is_tapped(x), p != A);
            }
            "Havoc" => {
                g.push_to_stack(StackEntry::new(id, p));
                let event = TriggerEvent::new_with_provenance(
                    SpellCastEvent::from_completed_cast(id, p, Zone::Hand, &g),
                    Default::default(),
                );
                assert_eq!(
                    check_triggers(&g, &event)
                        .iter()
                        .filter(|t| t.source == src)
                        .count(),
                    usize::from(p != A)
                );
            }
            "Aura of Silence" => {
                let o = g.object(id).unwrap();
                let amount = ironsmith::decision::calculate_effective_mana_cost(
                    &g,
                    p,
                    o,
                    o.mana_cost.as_ref().unwrap(),
                );
                assert_eq!(amount.mana_value(), if p == A { 1 } else { 3 });
            }
            "Underworld Dreams" => {
                witness(&mut g, p, Zone::Library);
                g.push_to_stack(StackEntry::ability(
                    src,
                    A,
                    vec![Effect::target_draws(1, PlayerFilter::Specific(p))],
                ));
                resolve(&mut g);
                let mut q = TriggerQueue::new();
                put_triggers_on_stack(&mut g, &mut q).unwrap();
                assert_eq!(g.stack.len(), usize::from(p != A));
                if p != A {
                    resolve(&mut g);
                    assert_eq!(g.player(p).unwrap().life, 19);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn first(c: &Case) {
    let mut g = table();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    // Each opponent's first cast draws a card. Keep both draws legal.
    for _ in 0..3 {
        witness(&mut g, A, Zone::Library);
    }
    let d = CardDefinitionBuilder::new(CardId::new(), "Free instant")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(0))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build();
    for p in [B, C] {
        g.next_turn();
        assert_eq!(g.turn.active_player, p);
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        for i in 0..2 {
            g.turn.priority_player = Some(A);
            let id = g.create_object_from_definition(&d, A, Zone::Hand);
            let a = compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
                .unwrap();
            super::myriad::act(&mut g, A, a, &mut First).unwrap();
            assert_eq!(
                g.stack.iter().filter(|e| e.object_id == src).count(),
                usize::from(i == 0)
            );
            if i == 0 {
                resolve(&mut g);
            }
            resolve(&mut g);
            assert!(g.stack.is_empty());
        }
    }
}
pub(super) fn run(c: &Case) {
    let key = c.scenario.as_str();
    let mut g = table();
    match key {
        "shared:multiple" | "shared:impossible" | "impossible" | "multiple" | "single" => {
            choice(c, key)
        }
        "finish" | "shared:finish" | "tally" => ballot(c, key),
        "count" => count(c),
        "grave" => grave(c),
        "first" => first(c),
        "all" => all(c),
        "land" => {
            for tapped in [false, true] {
                let id = entry(&mut g, &c.def, A, tapped);
                assert_eq!(g.is_tapped(id), tapped);
            }
        }
        "detain" => {
            let x = witness(&mut g, B, Zone::Battlefield);
            assert!(g.can_block(x));
            super::detain::prepare(c, &mut g, x);
            assert!(!g.can_block(x));
            assert!(g.leave_game(A).unwrap());
            assert!(!g.can_block(x));
            for p in [B, C, B] {
                g.next_turn();
                assert_eq!(g.turn.active_player, p);
                if p == C {
                    assert!(!g.can_block(x));
                }
            }
            assert!(g.can_block(x));
        }
        "owner" => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let stable = g.object(id).unwrap().stable_id;
            g.stage_initial_controller_for_assembly(id, B);
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_controller(id), Some(B));
            let mut fork = g.clone();
            assert!(fork.leave_game(A).unwrap());
            assert!(fork.find_object_by_stable_id(stable).is_none());
            assert!(g.leave_game(B).unwrap());
            assert_eq!(
                g.object(g.find_object_by_stable_id(stable).unwrap())
                    .unwrap()
                    .zone,
                Zone::Exile
            );
        }
        "concede" => {
            if c.def.card.is_instant() {
                stack(&mut g, &c.def, vec![]);
                resolve(&mut g);
            } else {
                g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            }
            assert!(g.concede_game(A).unwrap());
            assert!(!g.player(A).unwrap().is_in_game());
        }
        "drain" => {
            g.player_mut(B).unwrap().life = 3;
            g.player_mut(C).unwrap().life = 10;
            let def = c
                .faces
                .iter()
                .find(|d| d.card.name == "Exsanguinate")
                .unwrap();
            let id = g.create_object_from_definition(def, A, Zone::Stack);
            g.object_mut(id).unwrap().x_value = Some(4);
            g.push_to_stack(StackEntry::new(id, A).with_x(4));
            resolve(&mut g);
            assert_eq!([A, B, C].map(|p| g.player(p).unwrap().life), [28, -1, 6]);
        }
        "nonvote" => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let mode = Effect::choose_one(vec![
                ironsmith_core::EffectMode::new("one", vec![Effect::gain_life(1)]),
                ironsmith_core::EffectMode::new("two", vec![Effect::gain_life(2)]),
            ]);
            g.push_to_stack(StackEntry::ability(id, A, vec![mode]));
            let mut dm = Choices::default();
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(dm.players, [A]);
            assert!(dm.ballots.is_empty());
            assert_eq!(g.player(A).unwrap().life, 21);
        }
        _ if key.starts_with("archetype:") => archetype(c, &key[10..]),
        _ => panic!("unexpected multiplayer case"),
    }
}
