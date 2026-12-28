//! Library look permissions, visibility during announcement and keyword ordering.
use super::*;
use ironsmith::{
    Ability, AbilityKind, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol,
    PriorityLoopState, PriorityResponse, StackEntry, StaticAbility, Step, Target, TriggerQueue,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::{BooleanContext, PartitionContext, TargetsContext, ViewCardsContext},
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, build_target_assignments,
        extract_target_requirements_from_program_with_modes, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    grant_registry::{GrantSource, PlayFromConstraints},
    static_abilities::StaticAbilityId as Keyword,
};

fn fill(g: &mut GameState, ty: CardType) -> ObjectId {
    let def = CardDefinitionBuilder::new(CardId::new(), "Library card")
        .card_types(vec![ty])
        .build();
    g.create_object_from_definition(&def, A, Zone::Library)
}
fn trigger(g: &mut GameState, id: ObjectId) {
    let (index, program) = g
        .current_abilities(id)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(x) => Some((i, x.effects)),
            _ => None,
        })
        .unwrap();
    let o = g.object(id).unwrap();
    g.push_to_stack(
        StackEntry::ability(id, A, program)
            .with_ability_index(index)
            .with_source_info(o.stable_id, o.name.to_string()),
    );
}
fn resolve(g: &mut GameState, dm: &mut dyn DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn explore(c: &Case) {
    let times = if c.scenario == "explore_twice" { 2 } else { 1 };
    for top in [None, Some(CardType::Land), Some(CardType::Artifact)] {
        let mut g = game();
        let other = creature(&mut g, "Control", 1, 1);
        let subject = if c.scenario == "shared:empty" {
            let src = g.create_object_from_definition(&c.def, A, Zone::Exile);
            let id = creature(&mut g, "Explorer", 2, 2);
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::explore(ChooseSpec::SpecificObject(id))],
            ));
            id
        } else {
            // Use a real entry event. "It explores" is bound to the
            // permanent from that event, not just the trigger's source ID.
            let card = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let id = g.move_object_by_effect(card, Zone::Battlefield).unwrap();
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(q.entries.iter().filter(|e| e.source == id).count(), 1);
            ironsmith::game_loop::put_triggers_on_stack(&mut g, &mut q).unwrap();
            assert_eq!(g.stack.last().unwrap().object_id, id);
            id
        };
        let original = top.map(|ty| fill(&mut g, ty));
        struct Keep;
        impl DecisionMaker for Keep {
            fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
                false
            }
        }
        resolve(&mut g, &mut Keep);
        let lands = u32::from(top == Some(CardType::Land));
        assert_eq!(
            g.counter_count(subject, CounterType::PlusOnePlusOne),
            times - lands
        );
        assert_eq!(g.counter_count(other, CounterType::PlusOnePlusOne), 0);
        assert_eq!(g.player(A).unwrap().hand.len(), lands as usize);
        assert!(g.player(A).unwrap().graveyard.is_empty());
        assert_eq!(
            g.player(A).unwrap().library.last().copied(),
            original.filter(|_| lands == 0)
        );
    }
}

#[derive(Default)]
struct Look {
    questions: usize,
    seen: Vec<ObjectId>,
}
impl DecisionMaker for Look {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.questions += 1;
        self.questions == 1 // Look but decline the separate reveal.
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        viewer: PlayerId,
        cards: &[ObjectId],
        _: &ViewCardsContext,
    ) {
        if viewer == A {
            self.seen.extend_from_slice(cards);
        }
    }
}
fn kinship(c: &Case) {
    for matched in [true, false] {
        let mut g = game();
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        let n = if c.scenario == "kinship_pair" { 2 } else { 1 };
        for _ in 0..n {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        }
        if c.scenario == "kinship_public" {
            let d = CardDefinitionBuilder::new(CardId::new(), "Reveal source")
                .card_types(vec![CardType::Enchantment])
                .with_ability(Ability::static_ability(
                    StaticAbility::all_players_look_at_your_top_library_card(),
                ))
                .build();
            g.create_object_from_definition(&d, A, Zone::Battlefield);
        }
        let bottom = fill(&mut g, CardType::Instant);
        if matched {
            g.create_object_from_definition(&c.def, A, Zone::Library);
        } else {
            fill(&mut g, CardType::Land);
        }
        g.refresh_continuous_state().unwrap();
        let top = *g.player(A).unwrap().library.last().unwrap();
        let mut q = TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        assert_eq!(q.entries.len(), n);
        ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
        for remaining in (0..n).rev() {
            let mut dm = Look::default();
            resolve(&mut g, &mut dm);
            assert_eq!(g.stack.len(), remaining);
            assert_eq!(dm.questions, 1 + usize::from(matched));
            assert_eq!(dm.seen, vec![top]);
            assert_eq!(g.player(A).unwrap().library.to_vec(), vec![bottom, top]);
        }
    }
}

struct Window(bool);
impl DecisionMaker for Window {
    fn decide_targets(&mut self, g: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        assert!(g.has_library_top_announcement());
        assert!(!g.static_library_top_visible_during_announcements(A));
        assert!(g.static_library_top_visible_during_announcements(B));
        self.0 = true;
        ctx.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().take(r.min_targets).copied())
            .collect()
    }
}
fn visibility(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let bottom = fill(&mut g, CardType::Land);
    let identity = g.object(bottom).unwrap().stable_id;
    let spell = CardDefinitionBuilder::new(CardId::new(), "Targeted spell")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::new())
        .with_spell_effect(vec![Effect::gain_life_target(1)])
        .build();
    let top = g.create_object_from_definition(&spell, A, Zone::Library);
    g.refresh_continuous_state().unwrap();
    let private = Keyword::LookAtTopCardOfLibrary;
    let public = [
        Keyword::AllPlayersLookAtYourTopLibraryCard,
        Keyword::AllPlayersLookAtTopCardsOfLibraries,
    ];
    if c.scenario == "announce_public" {
        assert!(
            public
                .iter()
                .any(|k| g.current_has_static_ability_id(src, *k))
        );
    } else {
        assert!(g.current_has_static_ability_id(src, private));
        assert!(
            public
                .iter()
                .all(|k| !g.current_has_static_ability_id(src, *k))
        );
    }
    if c.scenario == "private" {
        g.turn.priority_player = Some(B);
        g.turn.active_player = B;
        assert!(g.current_has_static_ability_id(src, private));
        assert!(g.static_library_top_visible_during_announcements(A));
        assert!(g.stack.is_empty());
        // Hide and uncover the same card. A private view doesn't start
        // a new public reveal epoch (CR 401.6).
        let cover = fill(&mut g, CardType::Land);
        g.refresh_continuous_state().unwrap();
        g.move_object_by_effect(cover, Zone::Hand).unwrap();
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.player(A).unwrap().library.last(), Some(&top));
        assert_eq!(g.turn.priority_player, Some(B));
        assert!(g.stack.is_empty());
    } else {
        // Keep the visibility rule independent from which spells the
        // permanent itself permits its controller to cast.
        g.effect_store.grant_registry.grant_play_from_to_card(
            top,
            Zone::Library,
            A,
            PlayFromConstraints::default(),
            GrantSource::Effect {
                source_id: src,
                expires_end_of_turn: 2,
            },
        );
        let action = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|x| matches!(x,LegalAction::CastSpell{spell_id,..} if *spell_id==top))
            .unwrap();
        let mut q = TriggerQueue::new();
        let mut state = PriorityLoopState::new(g.players_in_game());
        let mut dm = Window(false);
        let mut progress = apply_priority_response_with_dm(
            &mut g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(action),
            &mut dm,
        )
        .unwrap();
        for _ in 0..12 {
            if state.pending_cast.is_none() && !g.stack.is_empty() {
                break;
            }
            let GameProgress::NeedsDecisionCtx(ctx) = progress else {
                panic!("incomplete cast");
            };
            progress =
                apply_decision_context_with_dm(&mut g, &mut q, &mut state, &ctx, &mut dm).unwrap();
        }
        assert!(dm.0);
        // Melek's copy trigger and Elsha's prowess may be above the cast.
        assert_eq!(g.stack.iter().filter(|e| !e.is_ability).count(), 1);
        assert!(!g.stack[0].is_ability);
        assert!(g.stack.iter().skip(1).all(|e| e.object_id == src));
        assert!(!g.has_library_top_announcement());
        assert!(g.static_library_top_visible_during_announcements(A));
        assert_eq!(
            g.player(A).unwrap().library.last().copied(),
            g.find_object_by_stable_id(identity)
        );
        assert_eq!(g.player(A).unwrap().library.len(), 1);
    }
}

fn not_hand(c: &Case) {
    let mut g = game();
    let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let d =
        super::subject(&serde_json::json!({"route":"drannith-healer","faces":["Drannith Healer"]}))
            .remove(0);
    let hand = g.create_object_from_definition(&d, A, Zone::Hand);
    let top = g.create_object_from_definition(&d, A, Zone::Library);
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 1);
    g.refresh_continuous_state().unwrap();
    let actions = ironsmith::compute_legal_actions(&g, A).unwrap();
    let can_cycle = |id| {
        actions
            .iter()
            .any(|x| matches!(x,LegalAction::ActivateAbility{source,..} if *source==id))
    };
    assert!(can_cycle(hand));
    assert!(!can_cycle(top));
    g.push_to_stack(StackEntry::ability(source, A, vec![Effect::discard_hand()]));
    resolve(&mut g, &mut SelectFirstDecisionMaker);
    assert!(g.player(A).unwrap().hand.is_empty());
    assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    assert_eq!(g.player(A).unwrap().library.last(), Some(&top));
}

#[derive(Default)]
struct Arrange {
    counts: Vec<usize>,
    bury: bool,
    before: Option<(String, ObjectId)>,
}
impl DecisionMaker for Arrange {
    fn decide_partition(&mut self, g: &GameState, ctx: &PartitionContext) -> Vec<ObjectId> {
        self.counts.push(ctx.cards.len());
        if let Some((name, id)) = &self.before {
            let id = *id;
            match name.as_str() {
                "Bolt of Keranos" => assert_eq!(g.damage_on(id), 3),
                "Magma Jet" => assert_eq!(g.damage_on(id), 2),
                "Spark Jolt" | "Scouring Sands" => assert_eq!(g.damage_on(id), 1),
                "Fated Conflagration" => assert_eq!(g.damage_on(id), 5),
                "Rage of Purphoros" => assert_eq!(g.damage_on(id), 4),
                "Dazzling Lights" | "Lost in a Labyrinth" => {
                    assert_eq!(g.calculated_power(id), Some(2))
                }
                "Titan's Strength" => assert_eq!(g.calculated_power(id), Some(8)),
                "Battlewise Valor" => assert_eq!(g.calculated_power(id), Some(7)),
                "Mephitic Vapors" => assert_eq!(g.calculated_power(id), Some(4)),
                "Fated Infatuation" => assert_eq!(g.battlefield.len(), 2),
                "Fated Intervention" => assert_eq!(g.battlefield.len(), 3),
                "Sudden Storm" => assert!(g.is_tapped(id)),
                "Portent of Betrayal" => assert_eq!(g.current_controller(id), Some(A)),
                "Artisan's Sorrow"
                | "Deadly Visit"
                | "Price of Fame"
                | "Vanquish the Foul"
                | "Voyage's End"
                | "Unexplained Disappearance" => assert!(!g.battlefield.contains(&id)),
                _ => unreachable!(),
            }
        }
        ctx.cards
            .iter()
            .take(usize::from(self.bury))
            .map(|p| p.0)
            .collect()
    }
}

fn watch(c: &Case) {
    let mill = c.scenario == "watch_milled";
    for count in [0, 1, 3] {
        let mut g = game();
        let zone = if mill {
            Zone::Library
        } else if c.name == "Blood Operative" {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        };
        let source = creature(&mut g, "Surveil source", 2, 2);
        for _ in 0..count {
            fill(&mut g, CardType::Land);
        }
        let id = g.create_object_from_definition(&c.def, A, zone);
        let stable = g.object(id).unwrap().stable_id;
        g.refresh_continuous_state().unwrap();
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert!(
            !q.entries
                .iter()
                .any(|e| e.source == id && zone != Zone::Battlefield)
        );
        let mut q = TriggerQueue::new();
        g.push_to_stack(StackEntry::ability(source, A, vec![Effect::surveil(3)]));
        let mut dm = Arrange {
            bury: true,
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        let observer = g.find_object_by_stable_id(stable).unwrap();
        if mill {
            assert_eq!(g.object(observer).unwrap().zone, Zone::Graveyard);
        }
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(q.entries.iter().filter(|e| e.source == observer).count(), 1);
        if matches!(
            c.name.as_str(),
            "Dimir Spybug" | "Thoughtbound Phantasm" | "Mirko, Obsessive Theorist"
        ) {
            ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
            resolve(&mut g, &mut SelectFirstDecisionMaker);
            assert_eq!(g.counter_count(observer, CounterType::PlusOnePlusOne), 1);
        }
    }
}

fn entry(c: &Case) {
    for bury in [false, true] {
        let mut g = game();
        for _ in 0..5 {
            fill(&mut g, CardType::Land);
        }
        let top = *g.player(A).unwrap().library.last().unwrap();
        let stable = g.object(top).unwrap().stable_id;
        let draw = c.scenario == "then_draw";
        if draw {
            let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(spell, A));
        } else {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            trigger(&mut g, id);
        }
        let mut dm = Arrange {
            bury,
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        let p = g.player(A).unwrap();
        let now = g.find_object_by_stable_id(stable).unwrap();
        if c.scenario == "three_scries" {
            assert_eq!(dm.counts, vec![1, 2, 3]);
            assert_eq!(
                p.library.iter().position(|x| *x == now),
                Some(if bury { 2 } else { 4 })
            );
        } else {
            let n = match c.name.as_str() {
                "Horizon Scholar"
                | "Omenspeaker"
                | "Dimir Informant"
                | "Watcher in the Mist"
                | "Discovery // Dispersal" => 2,
                _ => 1,
            };
            assert_eq!(dm.counts, vec![n]);
            if draw {
                assert_eq!(p.hand.len(), 1);
                assert_eq!(
                    g.object(now).unwrap().zone,
                    if bury { Zone::Graveyard } else { Zone::Hand }
                );
            } else if !bury {
                assert_eq!(p.library.last(), Some(&now));
            } else if c.scenario == "entry_scry" {
                assert_eq!(p.library.first(), Some(&now));
            } else {
                assert_eq!(p.graveyard.last(), Some(&now));
            }
        }
    }
}

fn spell(c: &Case) {
    let scenario = c.scenario.as_str();
    for branch in [false, true] {
        let mut g = game();
        for _ in 0..5 {
            fill(&mut g, CardType::Land);
        }
        let threshold = if c.name == "Consuming Ashes" { 3 } else { 2 };
        let mv = threshold + u8::from(branch && scenario == "last_known");
        let mut builder = CardDefinitionBuilder::new(CardId::new(), "Victim")
            .card_types(vec![CardType::Creature, CardType::Artifact])
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(mv)]))
            .power_toughness(PowerToughness::fixed(5, 8));
        if scenario == "indestructible" && branch {
            builder = builder.indestructible();
        }
        let owner = if matches!(
            c.name.as_str(),
            "Fated Infatuation"
                | "Gods Willing"
                | "Titan's Strength"
                | "Battlewise Valor"
                | "Daring Escape"
                | "Boon of Safety"
        ) {
            A
        } else {
            B
        };
        let id = g.create_object_from_definition(&builder.build(), owner, Zone::Battlefield);
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let mut e = StackEntry::new(spell, A);
        if c.name == "Glimpse the Sun God" {
            e.x_value = Some(usize::from(branch) as _);
            g.object_mut(spell).unwrap().x_value = e.x_value;
        }
        g.refresh_continuous_state().unwrap();
        let reqs = extract_target_requirements_from_program_with_modes(
            &g,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(spell),
            None,
        );
        if !reqs.is_empty() && (scenario != "zero" || branch) {
            assert!(reqs[0].legal_targets.contains(&Target::Object(id)));
            e.targets = vec![Target::Object(id)];
            e.target_assignments = build_target_assignments(&reqs, &e.targets, 0).unwrap();
        }
        g.push_to_stack(e);
        let invalid = branch && matches!(scenario, "zero" | "illegal");
        if invalid {
            g.move_object_by_effect(id, Zone::Exile).unwrap();
        }
        let mut dm = Arrange {
            bury: branch,
            before: (scenario == "sequence").then(|| (c.name.clone(), id)),
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        assert_eq!(
            dm.counts.len(),
            usize::from(!invalid && !(scenario == "last_known" && branch))
        );
        if scenario == "last_known" {
            assert!(!g.battlefield.contains(&id));
            if !branch {
                assert_eq!(dm.counts, vec![2]);
            }
        }
        if scenario == "zero" && !branch {
            assert_eq!(dm.counts, vec![1]);
            assert!(!g.is_tapped(id));
        }
        if scenario == "indestructible" {
            assert_eq!(g.battlefield.contains(&id), branch);
        }
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "explore" | "explore_twice" | "shared:empty" => explore(c),
        "kinship_top" | "kinship_pair" | "kinship_may" | "kinship_public" => kinship(c),
        "private" | "announce_public" | "announce_private" => visibility(c),
        "not_hand" => not_hand(c),
        "watch" | "watch_milled" => watch(c),
        "entry_scry" | "entry_surveil" | "three_scries" | "then_draw" => entry(c),
        "illegal" | "indestructible" | "zero" | "last_known" | "sequence" => spell(c),
        _ => unreachable!(),
    }
}
