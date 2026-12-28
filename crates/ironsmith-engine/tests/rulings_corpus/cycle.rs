//! Separate hand activations from their discard and cycling triggers.
use super::*;
use ironsmith::{
    AbilityKind,
    CardType::*,
    DecisionMaker, LegalAction, ManaSymbol, PriorityLoopState, PriorityResponse, StackEntry, Step,
    Subtype, Target, TriggerQueue, TurnAction, TurnRunner, TurnRunnerState, compute_legal_actions,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{DecisionContext, SelectObjectsContext, ViewCardsContext},
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, build_target_assignments,
        extract_target_requirements_from_program_with_modes, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    turn::{apply_cleanup_discard, get_cleanup_discard_spec},
};
const C: PlayerId = PlayerId(2);
fn fixture(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn insert(g: &mut GameState, n: &str, r: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&fixture(n, r), p, z)
}
fn blank(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    let def = CardDefinitionBuilder::new(CardId::new(), "Blank")
        .card_types(vec![Land])
        .build();
    g.create_object_from_definition(&def, p, z)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn mana(g: &mut GameState) {
    let m = &mut g.player_mut(A).unwrap().mana_pool;
    for x in [
        ManaSymbol::Blue,
        ManaSymbol::Red,
        ManaSymbol::Green,
        ManaSymbol::Black,
        ManaSymbol::White,
    ] {
        m.add(x, 2);
    }
}
fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
}
fn activate(g: &mut GameState, id: ObjectId, x: u32) {
    let a = offer(g, id).expect("hand activation must be offered");
    let mut st = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut st,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    )
    .unwrap();
    for _ in 0..32 {
        if st.pending_activation.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("activation halted")
        };
        progress = if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut st,
                &PriorityResponse::XValue(x),
                &mut First,
            )
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut st, &ctx, &mut First)
        }
        .unwrap();
    }
    assert!(st.pending_activation.is_none());
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert!(g.stack.first().is_some_and(|x| x.is_ability));
}
fn masks(g: &mut GameState) {
    for player in [A, B] {
        insert(g, "Ivory Mask", "ivory-mask", player, Zone::Battlefield);
    }
    g.refresh_continuous_state().unwrap()
}
fn absent(c: &Case) {
    let mut g = game();
    mana(&mut g);
    blank(&mut g, A, Zone::Library);
    let key = c.scenario.as_str();
    if key == "channel" || key == "channel-control" {
        let target = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let sniper = if key == "channel" {
            target
        } else {
            insert(&mut g, "Twinshot Sniper", "twinshot-sniper", A, Zone::Hand)
        };
        assert!(offer(&g, sniper).is_some());
        masks(&mut g);
        assert!(
            offer(&g, sniper).is_none(),
            "cannot channel without a legal target"
        );
        assert!(g.player(A).unwrap().hand.contains(&sniper));
        if key == "channel-control" {
            // Untargeted, up-to-two, and X=0 channels remain legal.
            assert!(offer(&g, target).is_some());
            activate(&mut g, target, 0);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert!(g.stack[0].targets.is_empty());
        } else {
            creature(&mut g, "Valid", 1, 1);
            assert!(offer(&g, sniper).is_some());
        }
        return;
    }
    let id = if key == "observer" {
        let watch = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        // Disallow targeting either player. The cycler's trigger is dropped;
        // the printed observer still sees the discard/cycle.
        masks(&mut g);
        let cycle = insert(
            &mut g,
            "Gempalm Polluter",
            "gempalm-polluter",
            A,
            Zone::Hand,
        );
        activate(&mut g, cycle, 1);
        assert!(g.stack.iter().skip(1).all(|s| s.object_id == watch));
        assert_eq!(
            g.stack.len(),
            if c.name == "Snare Tactician" { 1 } else { 2 }
        );
        cycle
    } else {
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        if key == "absent" {
            masks(&mut g);
        }
        if key == "sojourn" {
            creature(&mut g, "Recipient", 2, 2);
        }
        if c.name == "Astral Drift" {
            creature(&mut g, "Blink", 1, 1);
        }
        activate(&mut g, id, 1);
        assert_eq!(g.stack.len(), if key == "absent" { 1 } else { 2 });
        if key == "optional" {
            assert!(g.stack[1].targets.is_empty());
        }
        if key == "sojourn" {
            assert_eq!(g.stack[1].controller, A);
            if c.name == "Grixis Sojourners" {
                assert_eq!(
                    g.stack[1].targets,
                    [Target::Object(g.player(A).unwrap().graveyard[0])]
                );
            }
            let mut other = game();
            creature(&mut other, "Recipient", 2, 2);
            let src = other.create_object_from_definition(&c.def, B, Zone::Battlefield);
            other.push_to_stack(StackEntry::ability(
                src,
                B,
                vec![ironsmith::Effect::new(
                    ironsmith::effects::MoveToZoneEffect::new(
                        ironsmith::ChooseSpec::SpecificObject(src),
                        Zone::Graveyard,
                        false,
                    ),
                )],
            ));
            resolve(&mut other);
            drain(&mut other);
            assert_eq!(other.stack.len(), 1);
            assert_eq!(other.stack[0].controller, B);
        }
        id
    };
    assert!(!g.player(A).unwrap().hand.contains(&id));
    assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 0);
    while g.stack.len() > 1 {
        resolve(&mut g);
        assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 0);
    }
    if key == "early" {
        assert_eq!(g.battlefield.len(), usize::from(c.name != "Astral Drift"));
    }
    resolve(&mut g);
    assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 1);
}
fn typed(c: &Case) {
    let mut g = game();
    let (ty, sub) = match c.name.as_str() {
        "Elvish Aberration" | "Wirewood Guardian" => (Land, Subtype::Forest),
        "Chartooth Cougar" => (Land, Subtype::Mountain),
        "Twisted Abomination" => (Land, Subtype::Swamp),
        "Eternal Dragon" => (Land, Subtype::Plains),
        "Homing Sliver" => (Creature, Subtype::Sliver),
        "Vedalken Aethermage" => (Creature, Subtype::Wizard),
        _ => unreachable!(),
    };
    let choice = CardDefinitionBuilder::new(CardId::new(), "Search result")
        .card_types(vec![ty])
        .subtypes(vec![sub])
        .build();
    let pick = g.create_object_from_definition(&choice, A, Zone::Library);
    let stable = g.object(pick).unwrap().stable_id;
    blank(&mut g, A, Zone::Library);
    let watcher = insert(
        &mut g,
        "Drannith Healer",
        "drannith-healer",
        A,
        Zone::Battlefield,
    );
    let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
    mana(&mut g);
    activate(&mut g, src, 1);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[1].object_id, watcher);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().life, 21);
    assert!(g.player(A).unwrap().hand.is_empty());
    let tid = g.stack[0].target_id();
    let filter = ironsmith::ChooseSpec::target(ironsmith::ChooseSpec::Object(
        ironsmith::ObjectFilter::activated_ability(),
    ));
    assert!(
        ironsmith::game_loop::compute_legal_targets(&g, &filter, B, None)
            .contains(&Target::Object(tid))
    );
    resolve(&mut g);
    assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 0);
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    assert_eq!(
        g.object(g.player(A).unwrap().hand[0]).unwrap().stable_id,
        stable
    );
}
fn permissions(c: &Case) {
    let mut g = game();
    let key = c.scenario.as_str();
    let opponent = c.name == "Grand Abolisher";
    if opponent {
        g.turn.active_player = B;
    }
    let src = g.create_object_from_definition(
        &c.def,
        if opponent { B } else { A },
        if key == "recover" {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    let typed =
        |g: &mut GameState, z| insert(g, "Vedalken Aethermage", "vedalken-aethermage", A, z);
    let plain = |g: &mut GameState, z| insert(g, "Greater Sandwurm", "greater-sandwurm", A, z);
    match key {
        "permit" | "land" => {
            let id = if key == "land" {
                insert(
                    &mut g,
                    "Desert of the Glorified",
                    "desert-of-the-glorified",
                    A,
                    Zone::Graveyard,
                )
            } else {
                typed(&mut g, Zone::Graveyard)
            };
            mana(&mut g);
            assert!(offer(&g, id).is_none());
            assert!(
                compute_legal_actions(&g, A)
                    .unwrap()
                    .iter()
                    .any(|x| match x {
                        LegalAction::PlayLand { land_id } => *land_id == id,
                        LegalAction::CastSpell { spell_id, .. } => *spell_id == id,
                        _ => false,
                    }),
                "play permission"
            );
            let hand = g.move_object_by_effect(id, Zone::Hand).unwrap();
            assert!(offer(&g, hand).is_some());
        }
        "price" | "zone" => {
            let id = match c.name.as_str() {
                "Blossoming Tortoise" => insert(
                    &mut g,
                    "Blasted Landscape",
                    "blasted-landscape",
                    A,
                    Zone::Hand,
                ),
                "Forensic Gadgeteer" | "Stony Silence" | "Collector Ouphe" | "Grand Abolisher" => {
                    insert(&mut g, "Hollow One", "hollow-one", A, Zone::Hand)
                }
                _ => plain(&mut g, Zone::Hand),
            };
            g.player_mut(A).unwrap().mana_pool.colorless = 1;
            assert!(offer(&g, id).is_none(), "hand ability receives no discount");
            g.player_mut(A).unwrap().mana_pool.colorless = 2;
            blank(&mut g, A, Zone::Library);
            activate(&mut g, id, 1);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        "block" => {
            mana(&mut g);
            let ids = [
                plain(&mut g, Zone::Hand),
                insert(&mut g, "Eternal Dragon", "eternal-dragon", A, Zone::Hand),
            ];
            for id in ids {
                assert!(offer(&g, id).is_none());
            }
            g.move_object_by_effect(src, Zone::Exile).unwrap();
            for id in ids {
                assert!(offer(&g, id).is_some());
            }
        }
        "recover" => {
            let id = typed(&mut g, Zone::Graveyard);
            let other = insert(
                &mut g,
                "Eternal Dragon",
                "eternal-dragon",
                A,
                Zone::Graveyard,
            );
            let miss = blank(&mut g, A, Zone::Graveyard);
            let req = extract_target_requirements_from_program_with_modes(
                &g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(src),
                None,
            );
            assert!(
                req[0].legal_targets.contains(&Target::Object(id))
                    && req[0].legal_targets.contains(&Target::Object(other))
            );
            assert!(!req[0].legal_targets.contains(&Target::Object(miss)));
            let mut e = StackEntry::new(src, A)
                .with_targets(vec![Target::Object(id), Target::Object(other)]);
            e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
            g.push_to_stack(e);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        }
        "power" => {
            let first = typed(&mut g, Zone::Graveyard);
            plain(&mut g, Zone::Graveyard);
            blank(&mut g, A, Zone::Graveyard);
            insert(
                &mut g,
                "Eternal Dragon",
                "eternal-dragon",
                B,
                Zone::Graveyard,
            );
            assert_eq!(g.calculated_power(src), Some(2));
            g.move_object_by_effect(first, Zone::Hand).unwrap();
            assert_eq!(g.calculated_power(src), Some(1));
            for z in [
                Zone::Hand,
                Zone::Library,
                Zone::Graveyard,
                Zone::Exile,
                Zone::Stack,
            ] {
                let mut trial = g.clone();
                let off = trial.move_object_by_effect(src, z).unwrap();
                assert_eq!(trial.calculated_power(off), Some(0), "{z:?}");
            }
        }
        "free" => {
            for special in [false, true] {
                let mut trial = g.clone();
                let id = if special {
                    typed(&mut trial, Zone::Hand)
                } else {
                    plain(&mut trial, Zone::Hand)
                };
                for _ in 0..5 {
                    blank(&mut trial, A, Zone::Hand);
                }
                assert!(offer(&trial, id).is_none());
                blank(&mut trial, A, Zone::Hand);
                activate(&mut trial, id, 1);
                assert_eq!(trial.player(A).unwrap().hand.len(), 6);
                assert_eq!(trial.player(A).unwrap().graveyard.len(), 1);
            }
        }
        "miser" => {
            let id = insert(
                &mut g,
                "Blasted Landscape",
                "blasted-landscape",
                A,
                Zone::Hand,
            );
            assert!(
                offer(&g, id).is_none(),
                "mana from a discard trigger cannot pay for its own activation"
            );
            assert!(offer(&g, src).is_none());
            blank(&mut g, A, Zone::Library);
            g.player_mut(A).unwrap().mana_pool.colorless = 2;
            activate(&mut g, id, 1);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, src);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().mana_pool.black, 2);
            assert!(g.player(A).unwrap().hand.is_empty());
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        _ => unreachable!(),
    }
}

#[derive(Default)]
struct Discard {
    order: Vec<PlayerId>,
    counts: Vec<(PlayerId, usize)>,
}
impl DecisionMaker for Discard {
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.candidates
            .iter()
            .any(|x| g.player(c.player).unwrap().hand.contains(&x.id))
        {
            for &(p, n) in &self.counts {
                assert_eq!(
                    g.player(p).unwrap().hand.len(),
                    n,
                    "no selections may leave a hand before all choices"
                );
            }
            self.order.push(c.player);
            assert!(
                c.candidates
                    .iter()
                    .all(|x| g.player(c.player).unwrap().hand.contains(&x.id))
            );
        }
        First.decide_objects(g, c)
    }
    fn view_cards(&mut self, _: &GameState, _: PlayerId, _: &[ObjectId], c: &ViewCardsContext) {
        if c.zone == Zone::Hand && c.public {
            assert_eq!(self.order.len(), self.counts.len(), "early disclosure");
        }
    }
}
fn multiplayer(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.phase = Phase::FirstMain;
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    let key = c.scenario.as_str();
    let all = matches!(key, "all" | "skip" | "double");
    let n = match c.name.as_str() {
        "Delirium Skeins" => 3,
        "Bad Deal" => 2,
        _ => 1,
    };
    let mut expected = Vec::new();
    let mut dm = Discard::default();
    let mut after = vec![];
    let gear = CardDefinitionBuilder::new(CardId::new(), "Construct")
        .card_types(vec![Creature, Artifact])
        .power_toughness(PowerToughness::fixed(1, 1))
        .build();
    for p in [A, B, C] {
        for _ in 0..7 {
            blank(&mut g, p, Zone::Library);
        }
        let count = if key == "skip" && p == A {
            0
        } else if key == "short" && p == B {
            1
        } else {
            n + 2
        };
        for _ in 0..count {
            g.create_object_from_definition(&gear, p, Zone::Hand);
        }
        let draws = match (c.name.as_str(), p) {
            ("Geier Reach Sanitarium", _)
            | ("Kaya, Ghost Assassin", A)
            | ("Invasion of Amonkhet // Lazotep Convert", A) => 1,
            ("Bad Deal", A) => 2,
            _ => 0,
        };
        let discards = if all || p != A { n.min(count) } else { 0 };
        if discards != 0 {
            if count > discards {
                expected.push(p);
            }
            dm.counts.push((p, count + draws));
        }
        after.push((p, count + draws - discards));
    }
    let back = c.name.starts_with("Liliana, Heretical");
    let d = if back { &c.faces[1] } else { &c.def };
    if matches!(
        c.name.as_str(),
        "Vicious Rumors" | "Bad Deal" | "Delirium Skeins"
    ) {
        let x = g.create_object_from_definition(d, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(x, A));
    } else {
        let src = g.create_object_from_definition(d, A, Zone::Battlefield);
        if c.name == "Scythe Specter" {
            // The discard trigger carries the combat damage event.
            let mut combat = ironsmith::CombatState::default();
            combat.attackers.push(ironsmith::AttackerInfo {
                creature: src,
                target: ironsmith::AttackTarget::Player(B),
            });
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::CombatDamage);
            g.combat = Some(combat.clone());
            let events = ironsmith::execute_combat_damage_step(&mut g, &combat, false);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::queue_combat_damage_triggers(&mut g, &events, &mut q);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, src);
        } else {
            let activated = c.name.starts_with("Liliana")
                || matches!(
                    c.name.as_str(),
                    "Kaya, Ghost Assassin" | "Geier Reach Sanitarium"
                );
            let idx = match c.name.as_str() {
                "Kaya, Ghost Assassin" => 2,
                "Kroxa, Titan of Death's Hunger"
                | "The Eldest Reborn"
                | "Kardur's Vicious Return" => 1,
                _ => 0,
            };
            let effects = d
                .abilities
                .iter()
                .filter_map(|a| match &a.kind {
                    AbilityKind::Activated(x) if activated && !x.is_mana_ability() => {
                        Some(x.effects.clone())
                    }
                    AbilityKind::Triggered(x) if !activated => Some(x.effects.clone()),
                    _ => None,
                })
                .nth(idx)
                .unwrap();
            g.push_to_stack(StackEntry::ability(src, A, effects));
        }
    }
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    let prompted: Vec<_> = dm
        .order
        .iter()
        .filter(|p| expected.contains(p))
        .copied()
        .collect();
    assert_eq!(prompted, expected, "APNAP choice order");
    for (p, left) in after {
        assert_eq!(g.player(p).unwrap().hand.len(), left, "{p:?} hand");
        if c.name == "Bad Deal" {
            assert_eq!(g.player(p).unwrap().life, 18);
        }
        if c.name == "Creeping Dread" && p != A {
            assert_eq!(
                g.player(p).unwrap().life,
                if key == "skip" { 20 } else { 17 }
            );
        }
    }
}
fn install(g: &mut GameState, c: &Case) {
    match c.name.as_str() {
        "Inspired Idea" | "Harness Infinity" | "Praetor's Counsel" => {
            for _ in 0..10 {
                blank(
                    g,
                    A,
                    if c.name == "Inspired Idea" {
                        Zone::Library
                    } else {
                        Zone::Graveyard
                    },
                );
            }
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(id, A));
            resolve(g);
        }
        "Tamiyo, Collector of Tales" => {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            insert(g, "Locust Miser", "locust-miser", B, Zone::Battlefield);
        }
        "Cursed Rack" => {
            let id = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
            g.set_chosen_player(id, A);
        }
        _ => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if c.name == "Midnight Oil" {
                let _ = g.add_counters(id, CounterType::Hour, 3);
            }
        }
    }
    g.refresh_continuous_state().unwrap();
}
fn limit(c: &Case, n: usize) {
    let mut g = game();
    install(&mut g, c);
    let cap = |g: &GameState| g.player(A).unwrap().max_hand_size.max(0) as usize;
    if n == 0 {
        for life in [2, 26] {
            g.player_mut(A).unwrap().life = life;
            g.refresh_continuous_state().unwrap();
            assert!(cap(&g) > 100);
        }
        insert(&mut g, "Locust Miser", "locust-miser", B, Zone::Battlefield);
        g.refresh_continuous_state().unwrap();
        assert!(cap(&g) > 100);
    } else {
        assert_eq!(cap(&g), n);
    }
    let total = if n == 0 { 12 } else { n.max(10) + 1 };
    while g.player(A).unwrap().hand.len() < total {
        blank(&mut g, A, Zone::Hand);
    }
    g.turn.active_player = B;
    assert!(get_cleanup_discard_spec(&g).is_none());
    assert_eq!(g.player(A).unwrap().hand.len(), total);
    g.turn.active_player = A;
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::Cleanup);
    if n == 0 {
        assert!(get_cleanup_discard_spec(&g).is_none());
    } else {
        let (p, s) = get_cleanup_discard_spec(&g).unwrap();
        assert_eq!(p, A);
        assert_eq!(s.count, total - n);
        apply_cleanup_discard(&mut g, &s.hand[..s.count], &mut First).unwrap();
        assert_eq!(g.player(A).unwrap().hand.len(), n);
    }
    if c.comment.starts_with("If multiple effects") {
        for first in [true, false] {
            let mut trial = game();
            for before in [true, false] {
                if first == before {
                    install(&mut trial, c);
                } else {
                    insert(
                        &mut trial,
                        "Null Profusion",
                        "null-profusion",
                        A,
                        Zone::Battlefield,
                    );
                }
            }
            trial.refresh_continuous_state().unwrap();
            if first {
                assert_eq!(cap(&trial), 2);
            } else if c.name == "Inspired Idea" {
                assert_eq!(cap(&trial), 0);
            } else if n == 0 {
                assert!(cap(&trial) > 100);
            } else {
                assert_eq!(cap(&trial), n);
            }
        }
    }
    if c.comment.starts_with("If you currently have no maximum") {
        let mut trial = game();
        let src = insert(&mut trial, "Spellbook", "spellbook", A, Zone::Battlefield);
        install(&mut trial, c);
        assert!(cap(&trial) > 100);
        trial.move_object_by_effect(src, Zone::Graveyard).unwrap();
        trial.refresh_continuous_state().unwrap();
        assert_eq!(cap(&trial), 4);
    }
}
fn cleanup(c: &Case) {
    let mut g = game();
    let p = if matches!(c.name.as_str(), "Abyssal Nocturnus" | "Liliana's Caress") {
        B
    } else {
        A
    };
    let d = if c.name.starts_with("Invasion") {
        &c.faces[1]
    } else {
        &c.def
    };
    let id = g.create_object_from_definition(d, A, Zone::Battlefield);
    let count = if B == p { 2 } else { 1 };
    let initial = g.calculated_power(id);
    for _ in 0..7 + count {
        blank(&mut g, p, Zone::Hand);
    }
    for _ in 0..6 {
        blank(&mut g, A, Zone::Library);
        blank(&mut g, B, Zone::Library);
    }
    g.turn.active_player = p;
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut r = TurnRunner::from_state_for_sync(TurnRunnerState::CleanupDiscard);
    let mut q = TriggerQueue::new();
    let TurnAction::Decision(DecisionContext::SelectObjects(x)) =
        r.advance(&mut g, &mut q).unwrap()
    else {
        panic!("no hand limit decision")
    };
    assert_eq!(x.min, count);
    r.respond_discard(x.candidates.iter().take(count).map(|x| x.id).collect());
    for _ in 0..8 {
        match r.advance(&mut g, &mut q).unwrap() {
            TurnAction::RunPriority => break,
            TurnAction::Decision(DecisionContext::Order(order)) => {
                // Multiple simultaneous discards require a graveyard order.
                r.respond_order(order.items.iter().map(|(id, _)| *id).collect());
            }
            TurnAction::Continue => (),
            _ => panic!("unexpected cleanup action"),
        }
    }
    assert!(matches!(
        r.state(),
        TurnRunnerState::CleanupRecursivePriority
    ));
    assert_eq!(q.entries.iter().filter(|e| e.source == id).count(), count);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), count);
    while !g.stack.is_empty() {
        resolve(&mut g);
    }
    if c.name == "Abyssal Nocturnus" {
        assert_eq!(g.calculated_power(id), initial.map(|n| n + 4));
    }
    if c.name == "Liliana's Caress" {
        assert_eq!(g.player(B).unwrap().life, 16);
    }
    assert!(matches!(
        r.advance(&mut g, &mut q).unwrap(),
        TurnAction::Continue
    ));
    assert!(matches!(
        r.state(),
        TurnRunnerState::CleanupRecursiveDiscard
    ));
    if c.name == "Abyssal Nocturnus" {
        assert!(matches!(
            r.advance(&mut g, &mut q).unwrap(),
            TurnAction::Continue
        ));
        assert!(matches!(
            r.advance(&mut g, &mut q).unwrap(),
            TurnAction::Continue
        ));
        assert_eq!(g.calculated_power(id), initial);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "typed" => typed(c),
        "absent" | "observer" | "channel" | "channel-control" | "sojourn" | "optional"
        | "untargeted" | "early" => absent(c),
        "all" | "them" | "skip" | "short" | "double" => multiplayer(c),
        "cleanup" => cleanup(c),
        k if k.starts_with("limit:") => limit(c, k[6..].parse().unwrap()),
        _ => permissions(c),
    }
}
