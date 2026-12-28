//! Graveyard casting through normal priority actions, including real discard,
//! exile, life and sacrifice prices.
use super::*;
use ironsmith::decision::{GameProgress, SelectFirstDecisionMaker};
use ironsmith::game_loop::{
    apply_decision_context_with_dm as answer, apply_priority_response_with_dm as respond,
    resolve_stack_entry,
};
use ironsmith::grant_registry::{GrantSource, PlayFromConstraints};
use ironsmith::{
    AbilityKind, ChooseSpec, Effect, LegalAction, ManaCost, ManaSymbol, PriorityLoopState,
    PriorityResponse, SpecialAction, StackEntry, Subtype, Target, TriggerQueue,
    UnifiedObjectSnapshot, compute_legal_actions,
};

fn offers(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .collect()
}

fn cast(g: &mut GameState, id: ObjectId, action: LegalAction) -> ObjectId {
    let stable = g.object(id).unwrap().stable_id;
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut dm = SelectFirstDecisionMaker;
    let mut progress = respond(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut dm,
    )
    .unwrap();
    for _ in 0..40 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let spell = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            g.object(spell).unwrap().zone,
            Zone::Stack,
            "already on stack during announcement"
        );
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("cast did not complete")
        };
        assert_eq!(ctx.player(), A);
        assert_ne!(g.turn.priority_player, Some(B));
        progress = answer(g, &mut q, &mut state, &ctx, &mut dm).unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    let spell = g.find_object_by_stable_id(stable).unwrap();
    assert!(
        g.stack
            .iter()
            .any(|e| !e.is_ability && e.object_id == spell)
    );
    assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
    spell
}

fn pass_both(g: &mut GameState) {
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    g.turn.priority_player = Some(A);
    for player in [A, B] {
        assert_eq!(g.turn.priority_player, Some(player));
        respond(
            g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut SelectFirstDecisionMaker,
        )
        .unwrap();
    }
    assert!(g.stack.is_empty());
    assert_eq!(g.turn.priority_player, Some(A));
}

fn fund(g: &mut GameState, cost: &str) {
    use ManaSymbol::*;
    for pip in cost.bytes() {
        let mana = match pip {
            b'W' => White,
            b'U' => Blue,
            b'B' => Black,
            b'R' => Red,
            b'G' => Green,
            b'C' => Colorless,
            _ => panic!("unexpected mana"),
        };
        g.player_mut(A).unwrap().mana_pool.add(mana, 1);
    }
}

fn selected(g: &GameState, id: ObjectId) -> LegalAction {
    let actions = offers(g, id);
    assert_eq!(actions.len(), 1, "one cast route expected: {actions:?}");
    actions.into_iter().next().unwrap()
}

fn shared(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}

fn abilities(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    compute_legal_actions(g,A).unwrap().into_iter().filter(|a|matches!(a,LegalAction::ActivateAbility{source,..}|LegalAction::ActivateManaAbility{source,..} if *source==id)).collect()
}
fn activate(g: &GameState, id: ObjectId) -> LegalAction {
    abilities(g, id)
        .into_iter()
        .find(|a| matches!(a, LegalAction::ActivateAbility { .. }))
        .expect("ordinary activation")
}
fn action(g: &mut GameState, a: LegalAction) {
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut dm = SelectFirstDecisionMaker;
    let mut p = respond(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        &mut dm,
    )
    .unwrap();
    for _ in 0..36 {
        if state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = p else {
            panic!("action interrupted")
        };
        p = if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            respond(g, &mut q, &mut state, &PriorityResponse::XValue(1), &mut dm)
        } else {
            answer(g, &mut q, &mut state, &ctx, &mut dm)
        }
        .unwrap();
    }
    assert!(
        state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
    );
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>, x: u32) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.object_mut(id).unwrap().x_value = Some(x);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        c.def.spell_effect.as_ref().unwrap(),
        A,
        Some(id),
        None,
    );
    for t in &targets {
        assert!(
            req.iter().any(|r| r.legal_targets.contains(t)),
            "target unavailable: {t:?}"
        );
    }
    let mut entry = StackEntry::new(id, A).with_targets(targets).with_x(x);
    entry.target_assignments = build_target_assignments(&req, &entry.targets, 0).unwrap();
    g.push_to_stack(entry);
}
use ironsmith::{
    decisions::context::DecisionContext,
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        resolve_stack_entry_with,
    },
};
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn launch(g: &mut GameState, id: ObjectId) -> ObjectId {
    let a = selected(g, id);
    let spell = cast(g, id, a);
    assert_eq!(g.stack.last().unwrap().object_id, spell);
    spell
}
fn sample(g: &mut GameState, p: PlayerId, z: Zone, t: CardType) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Sample")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(1))
        .with_spell_effect(vec![Effect::gain_life(3)])
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn apply(g: &mut GameState, e: Effect) {
    let id = g.new_object_id();
    g.push_to_stack(StackEntry::ability(id, B, vec![e]));
    resolve_stack_entry(g).unwrap();
}
fn trigger(g: &mut GameState, d: &CardDefinition, src: ObjectId, t: Vec<Target>) {
    let program = d
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(x) => Some(x.effects.clone()),
            _ => None,
        })
        .last()
        .unwrap();
    g.push_to_stack(StackEntry::ability(src, A, program).with_targets(t));
}
fn permanent(c: &Case, cost: &str) {
    let mut g = game();
    let mut supports = vec![];
    let mut witness = None;
    if matches!(c.id, 71095..=71097 | 19337 | 19339) {
        let mut none = g.clone();
        let probe = none.create_object_from_definition(&c.def, A, Zone::Graveyard);
        fund(&mut none, cost);
        assert!(offers(&none, probe).is_empty());
        let victim = creature(&mut g, "Other", 2, 2);
        let s = g.object(victim).unwrap().stable_id;
        apply(&mut g, Effect::destroy(ChooseSpec::SpecificObject(victim)));
        let dead = g.find_object_by_stable_id(s).unwrap();
        assert_eq!(g.object(dead).unwrap().zone, Zone::Graveyard);
        g.move_object_by_effect(dead, Zone::Exile).unwrap();
    }
    let id = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
    let stable = g.object(id).unwrap().stable_id;
    if matches!(c.id, 54207 | 54208) {
        let body = creature(&mut g, "Extra", 1, 1);
        g.move_object_by_effect(body, Zone::Graveyard).unwrap();
        let mut cheap = g.clone();
        fund(&mut cheap, "CCBB");
        assert!(offers(&cheap, id).is_empty());
    }
    for _ in 0..2 {
        match c.id {
            54783..=54786 => {
                sample(&mut g, A, Zone::Hand, CardType::Instant);
            }
            56748..=56750 => {
                creature(&mut g, "Tribute", 1, 1);
            }
            62162..=62165 => {
                for _ in 0..2 {
                    sample(&mut g, A, Zone::Graveyard, CardType::Sorcery);
                }
            }
            _ => {}
        }
    }
    assert!(offers(&g, id).is_empty());
    fund(&mut g, cost);
    if matches!(c.id, 40755 | 40756) {
        assert!(offers(&g, id).is_empty());
        let elf = g.create_object_from_definition(
            &shared("Llanowar Elves", "llanowar-elves"),
            A,
            Zone::Battlefield,
        );
        g.tap(elf);
        supports.push(elf);
    }
    if matches!(c.id, 67030..=67035) {
        let other = creature(&mut g, "Not a pirate", 2, 2);
        g.tap(other);
        for (t, s) in [
            (CardType::Creature, Subtype::Pirate),
            (CardType::Creature, Subtype::Pirate),
            (CardType::Artifact, Subtype::Vehicle),
        ] {
            let d = CardDefinitionBuilder::new(CardId::new(), "Sail crew")
                .card_types(vec![t])
                .subtypes(vec![s])
                .power_toughness(PowerToughness::fixed(2, 2))
                .build();
            let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
            supports.push(x);
            assert!(offers(&g, id).is_empty());
            g.tap(x);
        }
    }
    if c.id == 54207 {
        witness = Some(creature(&mut g, "Late casualty", 2, 2));
    }
    g.turn.active_player = B;
    assert_eq!(!offers(&g, id).is_empty(), matches!(c.id, 19337 | 19339));
    g.turn.active_player = A;
    let spell = launch(&mut g, id);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    match c.id {
        54783..=54786 => assert!(g.player(A).unwrap().hand.is_empty()),
        56748..=56750 => assert!(g.battlefield.is_empty()),
        62162..=62165 => assert_eq!(g.exile.len(), 4),
        _ => {}
    }
    if let Some(x) = witness {
        apply(&mut g, Effect::destroy(ChooseSpec::SpecificObject(x)));
    }
    if matches!(c.id, 54783 | 62162 | 62958 | 67030 | 71095 | 31762 | 56750) {
        let mut h = g.clone();
        apply(&mut h, Effect::counter(ChooseSpec::SpecificObject(spell)));
        let again = h.find_object_by_stable_id(stable).unwrap();
        assert_eq!(h.object(again).unwrap().zone, Zone::Graveyard);
        if c.id != 56750 {
            restock(&mut h, c, cost);
            launch(&mut h, again);
        }
    }
    if matches!(c.id, 40755 | 67033) {
        for s in supports {
            g.move_object_by_effect(s, Zone::Exile).unwrap();
        }
    }
    resolve(&mut g);
    let body = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&body));
    if matches!(c.id, 54783 | 62162 | 67030 | 71095) {
        g.move_object_by_effect(body, Zone::Graveyard).unwrap();
        let again = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(again).unwrap().zone, Zone::Graveyard);
        restock(&mut g, c, cost);
        launch(&mut g, again);
    }
}
fn restock(g: &mut GameState, c: &Case, cost: &str) {
    fund(g, cost);
    if c.id == 54783 {
        for _ in 0..2 {
            sample(g, A, Zone::Hand, CardType::Instant);
        }
    }
    if c.id == 62162 {
        for _ in 0..4 {
            sample(g, A, Zone::Graveyard, CardType::Sorcery);
        }
    }
}
fn cycle(c: &Case) {
    for instant in [false, true] {
        let mut g = game();
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        for _ in 0..3 {
            sample(&mut g, A, Zone::Library, CardType::Instant);
        }
        let d = if instant {
            shared("Hieroglyphic Illumination", "hieroglyphic-illumination")
        } else {
            shared("Drannith Healer", "drannith-healer")
        };
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        let stable = g.object(id).unwrap().stable_id;
        fund(&mut g, if instant { "U" } else { "C" });
        let a = activate(&g, id);
        action(&mut g, a);
        assert_eq!(g.turn.priority_player, Some(A));
        let after = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(after).unwrap().zone, Zone::Graveyard);
        fund(&mut g, if instant { "CCCU" } else { "CW" });
        assert_eq!(g.stack.len(), 1);
        if instant {
            launch(&mut g, after);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
        } else {
            assert!(offers(&g, after).is_empty());
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            launch(&mut g, after);
        }
    }
}
fn will(c: &Case) {
    let mut g = game();
    if c.id == 76370 {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    } else {
        spell(&mut g, c, vec![], 0);
        let stable = g.object(g.stack[0].object_id).unwrap().stable_id;
        resolve(&mut g);
        if matches!(c.id, 76377 | 25601) {
            assert_eq!(
                g.object(g.find_object_by_stable_id(stable).unwrap())
                    .unwrap()
                    .zone,
                Zone::Exile
            );
        }
    }
    match c.id {
        76370 | 76374 | 76380 => {
            let suspend = c.id == 76380;
            let d = if suspend {
                shared("Ancestral Vision", "ancestral-vision")
            } else {
                shared("Hieroglyphic Illumination", "hieroglyphic-illumination")
            };
            fund(&mut g, "U");
            for z in [Zone::Graveyard, Zone::Hand] {
                let card = g.create_object_from_definition(&d, A, z);
                let legal = if suspend {
                    compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,LegalAction::SpecialAction(SpecialAction::Suspend{card_id}) if *card_id==card))
                } else {
                    !abilities(&g, card).is_empty()
                };
                assert_eq!(legal, z == Zone::Hand);
            }
        }
        76378 => {
            let x = creature(&mut g, "Sacrifice", 2, 2);
            let stable = g.object(x).unwrap().stable_id;
            let id = g.create_object_from_definition(
                &shared("Village Rites", "village-rites"),
                A,
                Zone::Hand,
            );
            fund(&mut g, "B");
            launch(&mut g, id);
            assert_eq!(
                g.object(g.find_object_by_stable_id(stable).unwrap())
                    .unwrap()
                    .zone,
                Zone::Exile
            );
            let y = creature(&mut g, "Destroy", 2, 2);
            let sy = g.object(y).unwrap().stable_id;
            apply(&mut g, Effect::destroy(ChooseSpec::SpecificObject(y)));
            assert_eq!(
                g.object(g.find_object_by_stable_id(sy).unwrap())
                    .unwrap()
                    .zone,
                Zone::Exile
            );
        }
        76379 | 25602 => {
            let land =
                g.create_object_from_definition(&shared("Forest", "forest"), A, Zone::Graveyard);
            let card = sample(&mut g, A, Zone::Graveyard, CardType::Sorcery);
            let play = LegalAction::PlayLand { land_id: land };
            assert!(offers(&g, card).is_empty());
            fund(&mut g, "C");
            g.turn.active_player = B;
            assert!(!compute_legal_actions(&g, A).unwrap().contains(&play));
            assert!(offers(&g, card).is_empty());
            g.turn.active_player = A;
            assert!(compute_legal_actions(&g, A).unwrap().contains(&play));
            action(&mut g, play);
            assert_eq!(g.battlefield.len(), 1);
            launch(&mut g, card);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        _ => {}
    }
}
fn grant(c: &Case) {
    for early in [false, true] {
        let mut g = game();
        let id = sample(&mut g, A, Zone::Graveyard, CardType::Instant);
        fund(&mut g, "C");
        assert!(offers(&g, id).is_empty());
        if c.id == 48124 {
            spell(&mut g, c, vec![], 0);
            resolve(&mut g);
        } else {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if matches!(c.id, 4814 | 4815) {
                trigger(&mut g, &c.def, src, vec![]);
                if early {
                    g.move_object_by_effect(src, Zone::Exile).unwrap();
                }
                resolve(&mut g);
                if !early {
                    g.move_object_by_effect(src, Zone::Exile).unwrap();
                }
            }
        }
        let later = sample(&mut g, A, Zone::Graveyard, CardType::Sorcery);
        assert_eq!(!offers(&g, later).is_empty(), c.id == 53624);
        if c.id == 3774 {
            assert!(offers(&g, id).is_empty());
            let tt = g.create_object_from_definition(
                &shared("Think Twice", "think-twice"),
                A,
                Zone::Graveyard,
            );
            fund(&mut g, "CU");
            // The cast succeeds and its trigger goes above the spell before priority.
            let a = selected(&g, tt);
            let spell = cast(&mut g, tt, a);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[0].object_id, spell);
            assert!(g.stack[1].is_ability);
            assert_eq!(g.object(g.stack[1].object_id).unwrap().name, "Ash Zealot");
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, 17);
        } else {
            let use_id = if c.id == 53624 { later } else { id };
            let stable = g.object(use_id).unwrap().stable_id;
            launch(&mut g, use_id);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, 23);
            assert_eq!(
                g.object(g.find_object_by_stable_id(stable).unwrap())
                    .unwrap()
                    .zone,
                Zone::Exile
            );
        }
    }
}
fn price(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
    let mut donors = vec![];
    match c.id {
        19764 => {
            fund(&mut g, "CCCR");
            assert!(offers(&g, id).is_empty());
            sample(&mut g, A, Zone::Hand, CardType::Instant);
        }
        18412 => {
            for _ in 0..3 {
                creature(&mut g, "Tribute", 2, 2);
            }
            assert!(offers(&g, id).is_empty());
            let x = creature(&mut g, "Target", 3, 3);
            let y = g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            launch(&mut g, id);
            assert!(g.battlefield.is_empty());
            assert_eq!(g.stack[0].targets, vec![Target::Object(y)]);
            return;
        }
        _ => {
            if c.id == 26084 {
                fund(&mut g, "CCCCCW");
            }
            let d = shared("Savannah Lions", "savannah-lions");
            for _ in 0..3 {
                assert!(offers(&g, id).is_empty());
                donors.push(g.create_object_from_definition(&d, A, Zone::Battlefield));
            }
        }
    }
    launch(&mut g, id);
    assert!(g.player(A).unwrap().hand.is_empty());
    for d in donors {
        assert!(g.is_tapped(d));
    }
}
fn giant(c: &Case) {
    let mut g = game();
    for _ in 0..6 {
        sample(&mut g, A, Zone::Library, CardType::Instant);
    }
    if c.id == 27258 {
        let x = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
        let src = creature(&mut g, "Grant", 2, 2);
        g.effect_store.grant_registry.grant_play_from_to_card(
            x,
            Zone::Graveyard,
            A,
            PlayFromConstraints::default(),
            GrantSource::Effect {
                source_id: src,
                expires_end_of_turn: 2,
            },
        );
        fund(&mut g, "U");
        assert!(offers(&g, x).is_empty());
        fund(&mut g, "C");
        launch(&mut g, x);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        return;
    }
    let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let s = g.object(x).unwrap().stable_id;
    let d = shared("Hill Giant", "hill-giant");
    g.create_object_from_definition(&d, A, Zone::Battlefield);
    fund(&mut g, "CU");
    launch(&mut g, x);
    fund(&mut g, "U");
    pass_both(&mut g);
    let y = g.find_object_by_stable_id(s).unwrap();
    assert_eq!(g.object(y).unwrap().zone, Zone::Graveyard);
    let mut clone = g.clone();
    clone.turn.active_player = B;
    assert!(offers(&clone, y).is_empty());
    let z = launch(&mut g, y);
    assert_eq!(
        UnifiedObjectSnapshot::from_object_id(&g, z)
            .unwrap()
            .mana_value(),
        2
    );
    resolve(&mut g);
    assert_eq!(
        g.object(g.find_object_by_stable_id(s).unwrap())
            .unwrap()
            .zone,
        Zone::Exile
    );
}
fn counter(c: &Case) {
    for flash in [false, true] {
        if !flash && c.id == 38001 {
            continue;
        }
        let mut g = game();
        let x = g.create_object_from_definition(
            &shared("Think Twice", "think-twice"),
            A,
            if flash { Zone::Graveyard } else { Zone::Hand },
        );
        let stable = g.object(x).unwrap().stable_id;
        sample(&mut g, A, Zone::Library, CardType::Instant);
        fund(&mut g, if flash { "CCU" } else { "CU" });
        let s = launch(&mut g, x);
        if matches!(c.id, 72646 | 72649) {
            let v = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            trigger(&mut g, &c.def, v, vec![Target::Object(s)]);
        } else {
            spell(&mut g, c, vec![Target::Object(s)], 0);
        }
        resolve(&mut g);
        assert!(g.stack.is_empty());
        let y = g.find_object_by_stable_id(stable).unwrap();
        let expected = if flash || matches!(c.id, 16330 | 61386) {
            Zone::Exile
        } else if c.id == 41595 {
            Zone::Library
        } else {
            Zone::Hand
        };
        assert_eq!(g.object(y).unwrap().zone, expected);
        if c.id == 16330 {
            assert_eq!(g.counter_count(y, CounterType::Time), 3);
        }
        if c.id == 38001 {
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
    }
}
fn free(c: &Case) {
    for valid in [true, false] {
        let mut g = game();
        let owner = if c.name == "Goblin Dark-Dwellers" {
            A
        } else {
            B
        };
        let x = if !valid && matches!(c.id, 17048 | 27610) {
            g.create_object_from_definition(&shared("Festival", "festival"), owner, Zone::Graveyard)
        } else if valid {
            sample(&mut g, owner, Zone::Graveyard, CardType::Sorcery)
        } else {
            g.create_object_from_definition(&shared("Shatter", "shatter"), owner, Zone::Graveyard)
        };
        let stable = g.object(x).unwrap().stable_id;
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(ironsmith::Step::Upkeep);
        // The optional per-opponent targets of Diluvian Primordial require
        // real trigger announcements and player-specific target assignments.
        struct Select(ObjectId);
        impl ironsmith::DecisionMaker for Select {
            fn decide_targets(
                &mut self,
                _: &GameState,
                ctx: &ironsmith::decisions::context::TargetsContext,
            ) -> Vec<Target> {
                let t = Target::Object(self.0);
                assert!(
                    ctx.requirements
                        .iter()
                        .any(|r| r.legal_targets.contains(&t)),
                    "graveyard target not offered"
                );
                vec![t]
            }
            fn decide_boolean(
                &mut self,
                _: &GameState,
                ctx: &ironsmith::decisions::context::BooleanContext,
            ) -> bool {
                ctx.can_accept
            }
        }
        let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let etb = g
            .move_object_with_etb_processing(src, Zone::Battlefield)
            .unwrap();
        assert!(!etb.pending && etb.programs.is_empty());
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(q.entries.len(), 1);
        let mut dm = Select(x);
        ironsmith::game_loop::put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert_eq!(
            g.stack[0].targets,
            vec![Target::Object(x)],
            "announced graveyard target"
        );
        resolve(&mut g);
        if !valid {
            assert!(g.stack.is_empty());
            assert_eq!(g.object(x).unwrap().zone, Zone::Graveyard);
            continue;
        }
        assert_eq!(g.stack.len(), 1);
        let s = g.stack[0].object_id;
        assert_eq!(g.object(s).unwrap().stable_id, stable);
        assert_eq!(g.stack[0].controller, A);
        match c.id {
            17043 | 27605 => {
                let venser = shared("Venser, Shaper Savant", "venser-shaper-savant");
                let v = g.create_object_from_definition(&venser, A, Zone::Battlefield);
                trigger(&mut g, &venser, v, vec![Target::Object(s)]);
                resolve(&mut g);
                let hand = g.find_object_by_stable_id(stable).unwrap();
                assert!(g.player(owner).unwrap().hand.contains(&hand));
                let grave = g.move_object_by_effect(hand, Zone::Graveyard).unwrap();
                assert_eq!(g.object(grave).unwrap().zone, Zone::Graveyard);
            }
            17044 | 27606 => {
                apply(&mut g, Effect::counter(ChooseSpec::SpecificObject(s)));
                assert_eq!(g.player(A).unwrap().life, 20);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(stable).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Exile
                );
            }
            _ => {
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().life, 23);
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    let (k, cost) = c.scenario.split_once(':').unwrap_or((&c.scenario, ""));
    match k {
        "permanent" => permanent(c, cost),
        "cycle" => cycle(c),
        "grant" => grant(c),
        "will" => will(c),
        "giant" => giant(c),
        "price" => price(c),
        "counter" => counter(c),
        "free" => free(c),
        _ => unreachable!(),
    }
}
