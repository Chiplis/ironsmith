//! Craft, evidence, investigation and artifact sacrifice.
use super::*;
use ironsmith::{
    Ability, AbilityKind, DecisionMaker, Effect, EffectContext, EffectExecutor, LegalAction,
    ManaCost, ManaSymbol, ObjectKind, PriorityLoopState, PriorityResponse, StackEntry, Step,
    Subtype, Target, TriggerQueue,
    cards::tokens::{clue_token_definition, food_token_definition, treasure_token_definition},
    cost::TotalCost,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::{
        BooleanContext, NumberContext, PriorityContext, SelectObjectsContext, TargetsContext,
    },
    effects::{CollectEvidenceEffect, CreateTokenEffect},
    game_loop::{
        CastStage, apply_decision_context_with_dm, apply_priority_response_with_dm,
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        resolve_stack_entry_with, run_priority_loop_with, try_drain_pending_trigger_events,
    },
};
fn fixture(route: &str, name: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn body(mv: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature, CardType::Artifact])
        .subtypes(vec![
            Subtype::Dinosaur,
            Subtype::Vampire,
            Subtype::Pirate,
            Subtype::Merfolk,
        ])
        .power_toughness(PowerToughness::fixed(6, 7))
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Red]).add_generic(mv - 1))
        .with_ability(Ability::activated(
            TotalCost::free(),
            vec![Effect::gain_life(1)],
        ))
        .build()
}
fn subtype(g: &GameState, ty: Subtype) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.current_has_subtype(x, ty))
        .collect()
}
fn db(g: &mut GameState, id: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.iter().filter(|e| e.source == id).count()
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn mana(g: &mut GameState, s: &str) {
    for ch in s.chars() {
        let (x, n) = match ch {
            'B' => (ManaSymbol::Black, 1),
            'U' => (ManaSymbol::Blue, 1),
            'R' => (ManaSymbol::Red, 1),
            _ => (ManaSymbol::Colorless, ch.to_digit(10).unwrap()),
        };
        g.player_mut(A).unwrap().mana_pool.add(x, n);
    }
}

#[derive(Default)]
struct Picks {
    action: Option<LegalAction>,
    ids: Vec<ObjectId>,
    gnome: bool,
    saw_stack: bool,
}
impl DecisionMaker for Picks {
    fn on_auto_pass(&mut self, g: &GameState, _: PlayerId) {
        if self.gnome
            && g.player(A).unwrap().life == 21
            && g.player(A).unwrap().hand.len() == 1
            && g.stack.len() == 1
        {
            self.saw_stack = true;
        }
    }
    fn decide_priority(&mut self, g: &GameState, c: &PriorityContext) -> LegalAction {
        self.on_auto_pass(g, c.player);
        if c.player == A
            && let Some(a) = self.action.take()
        {
            assert!(c.actions.contains(&a));
            return a;
        }
        LegalAction::PassPriority
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal && (self.ids.is_empty() || self.ids.contains(&x.id)))
            .map(|x| x.id)
            .take(c.max.unwrap_or(usize::MAX))
            .collect()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        c.min
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().copied().take(r.min_targets))
            .collect()
    }
}
fn craft(c: &Case, key: &str) {
    let gnome = key == "gnome";
    let faces = if c.scenario.starts_with("shared:") || gnome {
        subject(&json!({"route":"visage-of-dread","faces":["Visage of Dread","Dread Osseosaur"]}))
    } else {
        c.faces.clone()
    };
    let mut g = game();
    for f in &faces {
        g.register_linked_face_definition(f);
    }
    let src = g.create_object_from_definition(&faces[0], A, Zone::Battlefield);
    let identity = g.object(src).unwrap().stable_id;
    let i=g.current_abilities(src).unwrap().iter().position(|a|matches!(&a.kind,AbilityKind::Activated(t) if t.keyword==Some(ironsmith_core::ActivatedAbilityKeyword::Craft))).unwrap();
    let action = LegalAction::ActivateAbility {
        source: src,
        ability_index: i,
    };
    let (n, cost) = match faces[0].card.name.as_str() {
        "Altar of the Wretched" => (2, "2BB"),
        "Eye of Ojer Taq" => (2, "6"),
        "Saheeli's Lattice" => (2, "4R"),
        "Throne of the Grim Captain" => (4, "4"),
        "Visage of Dread" => (2, "5B"),
        "Tetzin, Gnome Champion" => (6, "4"),
        "The Enigma Jewel" => (4, "8U"),
        _ => (2, "5"),
    };
    mana(&mut g, cost);
    let mut dm = Picks {
        action: Some(action.clone()),
        gnome,
        ..Default::default()
    };
    let mut stables = vec![];
    if gnome {
        g.create_object_from_definition(&body(2), A, Zone::Library);
    }
    for slot in 0..n {
        let d = if gnome && slot == 0 {
            c.def.clone()
        } else {
            body(2)
        };
        let id = g.create_object_from_definition(
            &d,
            A,
            if slot % 2 == 0 {
                Zone::Battlefield
            } else {
                Zone::Graveyard
            },
        );
        stables.push(g.object(id).unwrap().stable_id);
        dm.ids.push(id);
        if key == "distinct" && slot == 0 {
            assert!(
                !ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .contains(&action),
                "one creature with all four subtypes"
            );
        }
    }
    run_priority_loop_with(&mut g, &mut TriggerQueue::new(), &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.action.is_none());
    if gnome {
        assert_eq!(g.player(A).unwrap().life, 21, "Gnome life gain");
        assert_eq!(g.player(A).unwrap().hand.len(), 1, "Gnome draw");
        assert!(dm.saw_stack, "Gnome must resolve above craft");
    }
    let back = g.find_object_by_stable_id(identity).unwrap();
    assert_eq!(g.current_name(back).unwrap(), faces[1].card.name);
    assert_eq!(g.object(back).unwrap().zone, Zone::Battlefield);
    assert_eq!(g.exile.len(), n);
    for s in stables {
        let item = g.find_object_by_stable_id(s).unwrap();
        assert!(g.exile.contains(&item));
        assert!(g.get_exiled_with_source_links(back).contains(&item));
        let hand = g.move_object_by_effect(item, Zone::Hand).unwrap();
        let fresh = g.move_object_by_effect(hand, Zone::Exile).unwrap();
        assert!(!g.get_exiled_with_source_links(back).contains(&fresh));
    }
}

fn trigger(g: &mut GameState, id: ObjectId) -> StackEntry {
    let p = g
        .current_abilities(id)
        .unwrap()
        .into_iter()
        .find_map(|a| match a.kind {
            AbilityKind::Triggered(x) => Some(x.effects),
            AbilityKind::Activated(x) => Some(x.effects),
            _ => None,
        })
        .unwrap();
    let o = g.object(id).unwrap();
    StackEntry::ability(id, A, p).with_source_info(o.stable_id, o.name.to_string())
}
fn clue(c: &Case) {
    let mut g = game();
    let d = if c.scenario.starts_with("shared:") {
        fixture("floodhound", "Floodhound")
    } else {
        c.def.clone()
    };
    if c.name == "Funnel-Web Recluse" {
        let ch = creature(&mut g, "Other", 1, 1);
        g.move_object_by_effect(ch, Zone::Graveyard).unwrap();
    }
    let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let entry = trigger(&mut g, src);
    g.push_to_stack(entry);
    resolve(&mut g);
    let clues = subtype(&g, Subtype::Clue);
    assert_eq!(clues.len(), if c.name == "Wavesifter" { 2 } else { 1 });
    for id in clues {
        let o = g.object(id).unwrap();
        assert_eq!(o.kind, ObjectKind::Token);
        assert_eq!(g.current_name(id).unwrap(), "Clue Token");
        assert!(g.current_has_card_type(id, CardType::Artifact));
        assert!(!g.current_is_creature(id));
        assert!(!Subtype::Clue.is_creature_type());
    }
}
fn targets(c: &Case, key: &str) {
    for mode in 0..if key == "optional" { 3 } else { 2 } {
        let mut g = game();
        let lazav = c.name == "Lazav, Wearer of Faces";
        let confirm = c.name == "Confirm Suspicions";
        let victim = if confirm {
            let d = CardDefinitionBuilder::new(CardId::new(), "Instant")
                .card_types(vec![CardType::Instant])
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let v = g.create_object_from_definition(&d, B, Zone::Stack);
            g.push_to_stack(StackEntry::new(v, B));
            v
        } else {
            g.create_object_from_definition(
                &body(2),
                B,
                if lazav {
                    Zone::Graveyard
                } else {
                    Zone::Battlefield
                },
            )
        };
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if lazav {
                Zone::Battlefield
            } else {
                Zone::Stack
            },
        );
        let mut entry = if lazav {
            trigger(&mut g, src)
        } else {
            StackEntry::new(src, A)
        };
        let program = if lazav {
            c.def
                .abilities
                .iter()
                .find_map(|a| {
                    if let AbilityKind::Triggered(t) = &a.kind {
                        Some(&t.effects)
                    } else {
                        None
                    }
                })
                .unwrap()
        } else {
            c.def.spell_effect.as_ref().unwrap()
        };
        let req =
            extract_target_requirements_from_program_with_modes(&g, program, A, Some(src), None);
        assert!(req[0].legal_targets.contains(&Target::Object(victim)));
        assert_eq!(req[0].min_targets == 0, key == "optional");
        if mode != 2 {
            entry.targets = vec![Target::Object(victim)];
        }
        entry.target_assignments = build_target_assignments(&req, &entry.targets, 0).unwrap();
        if mode == 1 {
            if confirm {
                g.stack.pop();
            }
            g.move_object_by_effect(victim, Zone::Hand).unwrap();
        }
        g.push_to_stack(entry);
        resolve(&mut g);
        assert_eq!(
            subtype(&g, Subtype::Clue).len(),
            if mode == 1 {
                0
            } else if confirm {
                3
            } else {
                1
            }
        );
    }
}

fn announce(g: &mut GameState, action: LegalAction, pay: bool, dm: &mut Picks) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..32 {
        if state.pending_activation.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_cast.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("interrupted announcement");
        };
        assert!(
            !matches!(
                &ctx,
                ironsmith::decisions::context::DecisionContext::Priority(_)
            ),
            "priority before payment completed"
        );
        progress = if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            let option = if pay { vec![(0, 1)] } else { vec![] };
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::OptionalCosts(option),
                dm,
            )
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm)
        }
        .unwrap();
    }
    assert!(state.pending_activation.is_none() && state.pending_cast.is_none());
    assert!(!g.stack.is_empty());
    q
}
fn cast(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn funded(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (s, n) = match pip[0] {
            ManaSymbol::Generic(n) => (ManaSymbol::Colorless, n as u32),
            x => (x, 1),
        };
        g.player_mut(A).unwrap().mana_pool.add(s, n);
    }
    id
}
fn casting(c: &Case, k: &str) {
    let d = if c.scenario.starts_with("shared:") {
        fixture("analyze-the-pollen", "Analyze the Pollen")
    } else {
        c.def.clone()
    };
    let amount = if d.card.name == "Analyze the Pollen" {
        8
    } else {
        6
    };
    for pay in [false, true] {
        let mut g = game();
        let id = funded(&mut g, &d);
        let stable = g.object(id).unwrap().stable_id;
        let one = g.create_object_from_definition(&body(amount - 1), A, Zone::Graveyard);
        let two = g.create_object_from_definition(&body(1), A, Zone::Graveyard);
        let other = g.create_object_from_definition(&body(8), B, Zone::Graveyard);
        let land = CardDefinitionBuilder::new(CardId::new(), "Nonbasic")
            .card_types(vec![CardType::Land])
            .build();
        g.create_object_from_definition(&land, A, Zone::Library);
        creature(&mut g, "Friendly", 4, 5);
        g.create_object_from_definition(&body(2), B, Zone::Battlefield);
        let action = cast(&g, id).expect("cast before collecting evidence");
        let mut dm = Picks {
            ids: vec![one, two],
            ..Default::default()
        };
        announce(&mut g, action, pay, &mut dm);
        let src = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(src).unwrap().zone, Zone::Stack);
        assert_eq!(
            g.object(src).unwrap().optional_costs_paid.times_paid(0),
            u32::from(pay)
        );
        assert_eq!(g.exile.len(), if pay { 2 } else { 0 });
        assert!(g.player(B).unwrap().graveyard.contains(&other));
        if k == "nonbasic" {
            resolve_stack_entry_with(&mut g, &mut Picks::default())
                .unwrap()
                .expect_complete();
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(pay));
        }
    }
}

fn cost(c: &Case, k: &str) {
    let mut g = game();
    if k == "spent_myr" {
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let d = fixture("sage-of-lat-nam", "Sage of Lat-Nam");
        let other = g.create_object_from_definition(&d, A, Zone::Battlefield);
        g.remove_summoning_sickness(other);
        mana(&mut g, "2");
        let act = |s| LegalAction::ActivateAbility {
            source: s,
            ability_index: 0,
        };
        let legal = ironsmith::compute_legal_actions(&g, A).unwrap();
        assert!(legal.contains(&act(id)) && legal.contains(&act(other)));
        announce(&mut g, act(id), false, &mut Picks::default());
        assert!(!g.battlefield.contains(&id));
        assert!(
            !ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .contains(&act(other))
        );
        return;
    }
    let id = funded(&mut g, &c.def);
    if c.name == "Trash for Treasure" {
        g.create_object_from_definition(&body(2), A, Zone::Graveyard);
    }
    assert!(cast(&g, id).is_none());
    let first =
        g.create_token_object_from_definition(&treasure_token_definition(), A, Zone::Battlefield);
    let action = cast(&g, id).unwrap();
    if k == "spent" {
        let before = g.player(A).unwrap().mana_pool.total();
        ironsmith::special_actions::perform_activate_mana_ability(
            &mut g,
            A,
            first,
            0,
            &mut SelectFirstDecisionMaker,
        )
        .unwrap();
        assert_eq!(g.player(A).unwrap().mana_pool.total(), before + 1);
        assert!(!g.battlefield.contains(&first));
        assert!(cast(&g, id).is_none());
    } else {
        let other = g.create_object_from_definition(&body(3), A, Zone::Battlefield);
        announce(
            &mut g,
            action,
            false,
            &mut Picks {
                ids: vec![first],
                ..Default::default()
            },
        );
        assert!(!g.battlefield.contains(&first));
        assert!(g.battlefield.contains(&other));
        assert_eq!(g.stack.len(), 1);
    }
}
fn sacrifice(c: &Case, k: &str) {
    let d = if c.scenario.starts_with("shared:") {
        fixture(
            "piper-wright-publick-reporter",
            "Piper Wright, Publick Reporter",
        )
    } else {
        c.def.clone()
    };
    for kind in 0..3 {
        let mut g = game();
        let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let id = match kind {
            0 => g.create_token_object_from_definition(
                &clue_token_definition(),
                A,
                Zone::Battlefield,
            ),
            1 => g.create_object_from_definition(
                &fixture("candy-trail", "Candy Trail"),
                A,
                Zone::Battlefield,
            ),
            _ => g.create_token_object_from_definition(
                &food_token_definition(),
                A,
                Zone::Battlefield,
            ),
        };
        assert_eq!(db(&mut g, src), 0);
        g.push_to_stack(StackEntry::ability(id, A, vec![Effect::sacrifice_source()]));
        resolve(&mut g);
        assert!(!g.battlefield.contains(&id));
        assert_eq!(
            db(&mut g, src),
            usize::from(if k == "token" { kind != 1 } else { kind != 2 })
        );
    }
}
fn ordering(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let clue =
        g.create_token_object_from_definition(&clue_token_definition(), A, Zone::Battlefield);
    for _ in 0..6 {
        for p in [A, B] {
            g.create_object_from_definition(&body(2), p, Zone::Library);
        }
    }
    mana(&mut g, "2");
    let action = LegalAction::ActivateAbility {
        source: clue,
        ability_index: 0,
    };
    let legal = ironsmith::compute_legal_actions(&g, A).unwrap();
    assert!(legal.contains(&action));
    assert!(
        !legal
            .iter()
            .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
    );
    let mut q = announce(&mut g, action, false, &mut Picks::default());
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack.last().unwrap().object_id, src);
    resolve(&mut g);
    assert!(g.player(A).unwrap().hand.is_empty());
    if c.name == "Ulvenwald Mysteries" {
        assert_eq!(subtype(&g, Subtype::Human).len(), 1);
    }
    if c.name == "Fleeting Memories" {
        assert_eq!(
            [A, B]
                .into_iter()
                .map(|p| g.player(p).unwrap().library.len())
                .sum::<usize>(),
            9
        );
    }
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
}

fn manufacturing(c: &Case, k: &str) {
    let mut g = game();
    if k == "nontoken" {
        let maker = fixture("academy-manufactor", "Academy Manufactor");
        g.create_object_from_definition(&maker, A, Zone::Battlefield);
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let x = g.move_object_by_effect(id, Zone::Battlefield).unwrap();
        assert!(g.current_has_subtype(x, Subtype::Clue));
        assert_ne!(g.object(x).unwrap().kind, ObjectKind::Token);
        assert_eq!(g.battlefield.len(), 2);
        effect(&mut g, x, Effect::investigate(1));
        assert_eq!(g.battlefield.len(), 5);
        assert_eq!(subtype(&g, Subtype::Clue).len(), 2);
    } else {
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let start = subtype(&g, Subtype::Squirrel).len();
        for (i, d) in [
            treasure_token_definition(),
            clue_token_definition(),
            food_token_definition(),
        ]
        .into_iter()
        .enumerate()
        {
            CreateTokenEffect::you(d, 1)
                .execute(&mut g, &mut EffectContext::new_default(id, A))
                .unwrap();
            assert_eq!(subtype(&g, Subtype::Squirrel).len(), start + i + 1);
        }
    }
}
fn effect(g: &mut GameState, id: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    resolve(g);
}
fn phoenix(c: &Case) {
    // Provide a payable choice so the optional trigger can legally be accepted.
    // Phoenix plus a one-mana card would reach four, but Phoenix is excluded.
    struct Evidence {
        phoenix: ObjectId,
        valid: ObjectId,
        small: ObjectId,
        saw: bool,
    }
    impl DecisionMaker for Evidence {
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            c.can_accept
        }
        fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
            let allowed = |id| c.candidates.iter().any(|o| o.legal && o.id == id);
            assert!(allowed(self.valid) && allowed(self.small));
            assert!(
                !allowed(self.phoenix),
                "Phoenix offered as its own evidence"
            );
            self.saw = true;
            vec![self.valid]
        }
    }
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let stable = g.object(id).unwrap().stable_id;
    let valid = g.create_object_from_definition(&body(4), A, Zone::Graveyard);
    let small = g.create_object_from_definition(&body(1), A, Zone::Graveyard);
    effect(&mut g, id, Effect::sacrifice_source());
    let phoenix = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.player(A).unwrap().graveyard.contains(&phoenix));
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert_eq!(q.entries.len(), 1);
    ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
    let mut dm = Evidence {
        phoenix,
        valid,
        small,
        saw: false,
    };
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.saw);
    let now = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&now) && g.is_tapped(now));
    assert!(g.player(A).unwrap().graveyard.contains(&small));
    assert_eq!(g.exile.len(), 1);
}
fn observed(c: &Case, key: &str) {
    let zero = key == "zero";
    for p in [A, B] {
        let mut g = game();
        let d = if zero {
            fixture("evidence-examiner", "Evidence Examiner")
        } else {
            c.def.clone()
        };
        let monitor = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let src = if zero {
            g.create_object_from_definition(&c.def, p, Zone::Battlefield)
        } else {
            g.create_object_from_definition(&body(3), p, Zone::Battlefield)
        };
        if !zero {
            for _ in 0..2 {
                g.create_object_from_definition(&body(2), p, Zone::Graveyard);
            }
        }
        let entry = if zero {
            let mut t = trigger(&mut g, src);
            t.controller = p;
            t.with_x(0)
        } else {
            StackEntry::ability(src, p, vec![Effect::new(CollectEvidenceEffect::new(4))])
        };
        g.push_to_stack(entry);
        resolve_stack_entry_with(&mut g, &mut Picks::default())
            .unwrap()
            .expect_complete();
        assert_eq!(g.exile.len(), if zero { 0 } else { 2 });
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(
            q.entries.iter().filter(|e| e.source == monitor).count(),
            usize::from(p == A)
        );
        if p == A && !zero {
            ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
            resolve(&mut g);
            assert_eq!(
                subtype(
                    &g,
                    if c.name == "Evidence Examiner" {
                        Subtype::Clue
                    } else {
                        Subtype::Thopter
                    }
                )
                .len(),
                1
            );
        }
    }
}
fn end(c: &Case) {
    for life in [3, 4, 9] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        effect(&mut g, src, Effect::gain_life(life));
        assert_eq!(g.player(A).unwrap().life, 20 + life);
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        let mut q = TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        assert_eq!(q.entries.len(), usize::from(life >= 4));
        if life >= 4 {
            ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
            resolve(&mut g);
        }
        assert_eq!(subtype(&g, Subtype::Clue).len(), usize::from(life >= 4));
    }
}
pub(super) fn run(c: &Case) {
    let k = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    match k {
        "materials" | "gnome" | "distinct" => craft(c, k),
        "clue" => clue(c),
        "optional" | "targets" => targets(c, k),
        "announce" | "nonbasic" => casting(c, k),
        "spent" | "payment" | "spent_myr" => cost(c, k),
        "sacrifice" | "token" => sacrifice(c, k),
        "ordering" => ordering(c),
        "nontoken" | "squirrels" => manufacturing(c, k),
        "phoenix" => phoenix(c),
        "zero" | "observed" => observed(c, k),
        "end" => end(c),
        _ => unreachable!(),
    }
}
