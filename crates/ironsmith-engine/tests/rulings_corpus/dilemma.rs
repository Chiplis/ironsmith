//! Bind mode choices during announcement, then inspect and resolve the stack.
use super::myriad::fund;
use super::*;
use ironsmith::{
    Ability, CardType, ChooseSpec, DecisionMaker, Effect, EffectContext, LegalAction, ManaCost,
    PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry, StaticAbility, Step, Target,
    TriggerQueue, compute_legal_actions,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, DecisionContext, SelectOptionsContext},
    events::KeywordActionKind,
    execute_effect,
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, resolve_stack_entry_with,
    },
    triggers::Trigger,
};

fn printed(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace([' ', '\''],"-"),"faces":[name]})).remove(0)
}
fn play(g: &mut GameState, id: ObjectId, modes: &[usize], targets: &[Target]) -> TriggerQueue {
    let action = compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| {
            matches!(a,
        LegalAction::CastSpell{spell_id,..} if *spell_id==id)
        })
        .expect("cast offered");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut First,
    )
    .unwrap();
    let mut prompted = false;
    for _ in 0..26 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("announcement paused")
        };
        let answer = match &ctx {
            DecisionContext::Modes(m) => {
                assert!(!prompted);
                prompted = true;
                for &i in modes {
                    assert!(m.spec.modes[i].legal, "mode {i} unavailable");
                }
                if modes.is_empty() {
                    assert_eq!(m.spec.min_modes, 0);
                }
                Some(PriorityResponse::Modes(modes.to_vec()))
            }
            DecisionContext::Targets(_) if !targets.is_empty() => {
                Some(PriorityResponse::Targets(targets.to_vec()))
            }
            _ => None,
        };
        progress = if let Some(r) = answer {
            apply_priority_response_with_dm(g, &mut q, &mut state, &r, &mut First)
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, &mut First)
        }
        .unwrap();
    }
    assert!(prompted && state.pending_cast.is_none());
    // The final priority response can already have stacked the triggers
    // caused by the announcement. The single spell must be below them.
    assert_eq!(g.stack.iter().filter(|entry| !entry.is_ability).count(), 1);
    assert!(!g.stack[0].is_ability);
    assert_eq!(
        g.stack[0].chosen_modes.as_deref().unwrap_or_default(),
        modes
    );
    if !targets.is_empty() {
        assert_eq!(g.stack[0].targets, targets);
    }
    q
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn copy(g: &mut GameState, src: ObjectId) {
    let orig = g.stack[0].object_id;
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::copy_spell_n(ChooseSpec::SpecificObject(orig), 1)],
    ));
    resolve(g);
    assert_eq!(g.stack.len(), 2);
    assert_ne!(orig, g.stack[1].object_id);
    assert_eq!(g.stack[0].chosen_modes, g.stack[1].chosen_modes);
}

fn dilemma(c: &Case) {
    let spell = printed("Season of Weaving");
    let watcher = CardDefinitionBuilder::new(CardId::new(), "Dilemma observer")
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::triggered(
            Trigger::keyword_action(KeywordActionKind::FaceDilemma, PlayerFilter::You),
            vec![Effect::gain_life(1)],
        ))
        .build();
    for n in 0..=2 {
        let mut g = game();
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if c.name.starts_with("Gabriel Lorca") {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            },
        );
        let obs = g.create_object_from_definition(&watcher, A, Zone::Battlefield);
        for _ in 0..5 {
            g.create_object_from_definition(&watcher, A, Zone::Library);
        }
        let id = g.create_object_from_definition(&spell, A, Zone::Hand);
        fund(&mut g, "4uu");
        let mut q = play(&mut g, id, &vec![0; n], &[]);
        let original = g.stack[0].object_id;
        ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
        let triggers = |g: &GameState, id| g.stack.iter().filter(|e| e.object_id == id).count();
        assert_eq!(
            triggers(&g, obs),
            usize::from(n > 0),
            "one event per modal action"
        );
        let end = matches!(c.name.as_str(), "Captain Benjamin Sisko" | "The Caretaker");
        if !end {
            assert_eq!(triggers(&g, src), usize::from(n > 0));
        }
        g.push_to_stack(StackEntry::ability(
            obs,
            A,
            vec![Effect::counter(ChooseSpec::SpecificObject(original))],
        ));
        resolve(&mut g);
        assert!(!g.stack.iter().any(|e| e.object_id == original));
        assert_eq!(triggers(&g, obs), usize::from(n > 0));
        while !g.stack.is_empty() {
            resolve(&mut g);
        }
        if end {
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::generate_and_queue_step_triggers(&mut g, &mut q);
            ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
            if c.name == "The Caretaker" {
                assert_eq!(triggers(&g, src), usize::from(n > 0));
            } else {
                let before = g.battlefield.len();
                resolve(&mut g);
                assert_eq!(g.battlefield.len(), before + usize::from(n > 0));
            }
        }
    }
}
struct Mode(usize);
impl DecisionMaker for Mode {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        First.decide_objects(g, c)
    }
    fn decide_targets(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::TargetsContext,
    ) -> Vec<Target> {
        First.decide_targets(g, c)
    }
    fn decide_options(&mut self, g: &GameState, x: &SelectOptionsContext) -> Vec<usize> {
        if x.description.starts_with("Choose mode for")
            || x.description.starts_with("Choose a mode")
        {
            return vec![self.0];
        }
        First.decide_options(g, x)
    }
}
fn tier(c: &Case, cost: &str, free: bool) {
    let extra = match c.name.as_str() {
        "Thunder Magic" => 3,
        "Fire Magic" | "Ice Magic" | "Tifa's Limit Break" => 2,
        "Restoration Magic" | "Cloud's Limit Break" | "Vincent's Limit Break" => 1,
        _ => unreachable!(),
    };
    for i in 0..=1 {
        let mut g = game();
        let t = creature(&mut g, "Subject", 3, 10);
        g.tap(t);
        if i == 1 {
            g.player_mut(A).unwrap().mana_pool.colorless = extra;
        }
        if free {
            g.create_object_from_definition(&c.def, A, Zone::Library);
            execute_effect(
                &mut g,
                &Effect::discover(3),
                &mut EffectContext::new(t, A, &mut Mode(i)),
            )
            .unwrap();
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(&[i][..]));
        } else {
            fund(&mut g, cost);
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            play(&mut g, id, &[i], &[]);
        }
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        resolve(&mut g);
        match c.name.as_str() {
            "Thunder Magic" => assert_eq!(g.damage_on(t), if i == 0 { 2 } else { 4 }),
            "Fire Magic" => assert_eq!(g.damage_on(t), if i == 0 { 1 } else { 2 }),
            "Tifa's Limit Break" => {
                assert_eq!(g.current_power(t), Some(if i == 0 { 5 } else { 6 }))
            }
            "Vincent's Limit Break" => {
                assert_eq!(g.current_power(t), Some(if i == 0 { 3 } else { 5 }))
            }
            "Ice Magic" => {
                assert!(!g.battlefield.contains(&t));
                assert_eq!(g.player(A).unwrap().library.len(), i);
            }
            "Restoration Magic" => {
                assert_eq!(g.player(A).unwrap().life, if i == 0 { 20 } else { 23 })
            }
            "Cloud's Limit Break" => {
                if i == 0 {
                    assert!(!g.battlefield.contains(&t))
                }
            }
            _ => unreachable!(),
        }
    }
}
fn season(c: &Case, cost: &str) {
    let mut g = game();
    let t = creature(&mut g, "Token maker", 4, 4);
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    fund(&mut g, cost);
    play(&mut g, id, &[0, 0], &[]);
    copy(&mut g, t);
    assert_eq!(g.stack[1].chosen_modes.as_deref(), Some(&[0, 0][..]));
}
fn invalid(c: &Case, key: &str) {
    let burrow = key == "burrow";
    let d = if c.scenario.starts_with("shared:") {
        printed(if burrow {
            "Season of the Burrow"
        } else {
            "Ojutai's Command"
        })
    } else {
        c.def.clone()
    };
    for remove in [false, true] {
        let mut g = game();
        let d2 = CardDefinitionBuilder::new(CardId::new(), "Victim")
            .card_types(vec![CardType::Creature])
            .mana_cost(ManaCost::from_generic(1))
            .power_toughness(PowerToughness::fixed(1, 1))
            .build();
        let t = g.create_object_from_definition(
            &d2,
            A,
            if burrow {
                Zone::Battlefield
            } else {
                Zone::Graveyard
            },
        );
        g.create_object_from_definition(&d2, A, Zone::Library);
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        fund(&mut g, if burrow { "3ww" } else { "2wu" });
        play(&mut g, id, &[0, 1], &[Target::Object(t)]);
        if remove {
            g.move_object_by_effect(t, Zone::Exile).unwrap();
        }
        resolve(&mut g);
        assert_eq!(g.battlefield.len(), usize::from(!remove));
        if burrow {
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(!remove));
        } else {
            assert_eq!(g.player(A).unwrap().life, if remove { 20 } else { 24 });
        }
    }
}
fn command(c: &Case, cost: &str) {
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Test artifact")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    let creature = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let dead = g.create_object_from_definition(&d, A, Zone::Graveyard);
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    fund(&mut g, cost);
    let (modes, targets) = match c.name.as_str() {
        "Atarka's Command" => ([1, 3], vec![]),
        "Kolaghan's Command" => ([0, 2], vec![Target::Object(dead), Target::Object(creature)]),
        "Dromoka's Command" => ([1, 2], vec![Target::Player(B), Target::Object(creature)]),
        "Silumgar's Command" => (
            [1, 2],
            vec![Target::Object(creature), Target::Object(creature)],
        ),
        "Ojutai's Command" => ([0, 1], vec![Target::Object(dead)]),
        _ => unreachable!(),
    };
    play(&mut g, id, &modes, &targets);
    resolve(&mut g);
    match c.name.as_str() {
        "Atarka's Command" => {
            assert_eq!(g.player(B).unwrap().life, 17);
            assert_eq!(g.current_power(creature), Some(4));
        }
        "Dromoka's Command" => {
            assert_eq!(g.counter_count(creature, CounterType::PlusOnePlusOne), 1)
        }
        "Kolaghan's Command" | "Silumgar's Command" => {
            assert!(!g.battlefield.contains(&creature));
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        "Ojutai's Command" => {
            assert_eq!(g.battlefield.len(), 2);
            assert_eq!(g.player(A).unwrap().life, 24);
        }
        _ => unreachable!(),
    }
}
fn targets(c: &Case, key: &str, cost: &str) {
    let repeat = key == "repeat";
    let d = if repeat {
        printed("Fiery Confluence")
    } else if c.scenario.starts_with("shared:") {
        printed("Borrowed Malevolence")
    } else {
        c.def.clone()
    };
    for same in [false, true] {
        let mut g = game();
        let relic = CardDefinitionBuilder::new(CardId::new(), "Relic")
            .card_types(vec![CardType::Artifact, CardType::Creature])
            .power_toughness(PowerToughness::fixed(3, 3))
            .build();
        let x = g.create_object_from_definition(&relic, A, Zone::Battlefield);
        let y = g.create_object_from_definition(&relic, A, Zone::Battlefield);
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        fund(&mut g, cost);
        if !repeat {
            fund(&mut g, if cost == "r" { "3" } else { "2" });
        }
        let z = if same { x } else { y };
        let modes: &[usize] = if repeat { &[1, 2, 2] } else { &[0, 1] };
        play(&mut g, id, modes, &[Target::Object(x), Target::Object(z)]);
        resolve(&mut g);
        if repeat {
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.battlefield.contains(&y), same);
            assert_eq!(g.player(B).unwrap().life, 18);
        } else if cost == "r" {
            assert_eq!(g.current_power(x), Some(6));
            assert!(g.object_has_ability(z, &StaticAbility::first_strike()));
        } else {
            assert_eq!(g.current_power(x), Some(if same { 3 } else { 4 }));
            assert_eq!(g.current_power(y), Some(if same { 3 } else { 2 }));
        }
    }
}
struct Accept(bool, usize);
impl DecisionMaker for Accept {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.1 += 1;
        self.0
    }
}
fn independent() {
    for accept in [false, true] {
        let mut g = game();
        let source = creature(&mut g, "Copier", 2, 2);
        let d = CardDefinitionBuilder::new(CardId::new(), "Optional gain")
            .card_types(vec![CardType::Sorcery])
            .with_spell_effect(vec![Effect::may(vec![Effect::gain_life(3)])])
            .build();
        let id = g.create_object_from_definition(&d, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A));
        copy(&mut g, source);
        for (i, yes) in [accept, !accept].into_iter().enumerate() {
            let mut dm = Accept(yes, 0);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(dm.1, 1);
            assert_eq!(
                g.player(A).unwrap().life,
                if i == 1 || accept { 23 } else { 20 }
            );
        }
    }
}
fn will(c: &Case, cost: &str) {
    let mut g = game();
    let commander = creature(&mut g, "Commander", 4, 4);
    g.set_as_commander(commander, A);
    let friend = creature(&mut g, "Other", 2, 2);
    let d = if c.scenario.starts_with("shared:") {
        printed("Jeska's Will")
    } else {
        c.def.clone()
    };
    for _ in 0..3 {
        g.create_object_from_definition(&d, A, Zone::Library);
    }
    g.create_object_from_definition(&d, B, Zone::Hand);
    let id = g.create_object_from_definition(&d, A, Zone::Hand);
    fund(&mut g, cost);
    let targets: &[Target] = if cost == "2r" {
        &[Target::Player(B)]
    } else {
        &[]
    };
    play(&mut g, id, &[0, 1], targets);
    g.move_object_by_effect(commander, Zone::Hand).unwrap();
    assert!(!g.player_controls_own_commander(A));
    resolve(&mut g);
    if cost == "2r" {
        assert_eq!(g.exile.len(), 3);
        assert_eq!(g.player(A).unwrap().mana_pool.red, 1);
    } else {
        assert!(g.object_has_ability(friend, &StaticAbility::flying()));
        assert!(g.object_has_ability(friend, &StaticAbility::lifelink()));
    }
}
pub(super) fn run(c: &Case) {
    let key = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    let (key, cost) = key.split_once(':').unwrap_or((key, ""));
    match key {
        "dilemma" => dilemma(c),
        "tier" | "free" => tier(c, cost, key == "free"),
        "season" => season(c, cost),
        "burrow" | "ojutai" => invalid(c, key),
        "command" => command(c, cost),
        "escalate" => targets(c, key, cost),
        "repeat" => targets(c, key, "2rr"),
        "will" => will(c, cost),
        "independent" => independent(),
        "modal" => {
            let mut g = game();
            let src = creature(&mut g, "Source", 1, 6);
            let id = g.create_object_from_definition(&printed("Fiery Confluence"), A, Zone::Hand);
            fund(&mut g, "2rr");
            play(&mut g, id, &[0, 1, 1], &[]);
            copy(&mut g, src);
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().life, 16);
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().life, 12);
            assert_eq!(g.damage_on(src), 2);
        }
        _ => panic!("unknown dilemma scenario"),
    }
}
