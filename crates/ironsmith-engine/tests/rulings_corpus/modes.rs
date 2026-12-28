//! Exercise actual priority decisions, then resolve with or without responses.
//! Shared rows concern general rules, using fixed spells with observable outcomes.
use super::*;
use ironsmith::{
    CastingMethod, ChooseSpec, DecisionMaker, Effect, EffectContext, LegalAction, ManaSymbol,
    PriorityLoopState, PriorityResponse, StackEntry, Target, TriggerQueue,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::{BooleanContext, DecisionContext, TargetsContext},
    effect::EffectId,
    execute_effect,
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm,
        extract_target_requirements_from_program_with_modes, resolve_stack_entry,
        validate_stack_entry_targets,
    },
    game_state::{TargetAssignment, TargetDistribution},
};

fn catalog(name: &str) -> CardDefinition {
    subject(&serde_json::json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]}))
        .remove(0)
}
fn action(g: &GameState, id: ObjectId, method: CastingMethod) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==id&&casting_method==&method))
}
fn cast(g: &mut GameState, id: ObjectId, method: CastingMethod, modes: &[usize], artifact: bool) {
    let a = action(g, id, method).expect("payable cast");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let dm = &mut SelectFirstDecisionMaker;
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        dm,
    )
    .unwrap();
    let mut prompted = false;
    for _ in 0..32 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("cast paused")
        };
        progress = if let DecisionContext::Modes(m) = &ctx {
            assert!(!prompted);
            prompted = true;
            assert_eq!(m.spec.min_modes, 1);
            assert!(!m.spec.allow_repeated_modes);
            assert!(m.spec.modes[0].legal);
            assert_eq!(m.spec.modes[1].legal, artifact);
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::Modes(modes.to_vec()),
                dm,
            )
            .unwrap()
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm).unwrap()
        };
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    assert_eq!(g.stack.len(), 1);
    if !modes.is_empty() {
        assert!(prompted);
        assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(modes));
    }
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn board(g: &mut GameState, artifact: bool) -> (ObjectId, Option<ObjectId>) {
    let body = creature(g, "Ogre", 3, 8);
    let relic = artifact.then(|| {
        g.create_object_from_definition(
            &CardDefinitionBuilder::new(CardId::new(), "Relic")
                .card_types(vec![CardType::Artifact])
                .build(),
            B,
            Zone::Battlefield,
        )
    });
    (body, relic)
}
fn shroud(g: &mut GameState, id: ObjectId) {
    use ironsmith::{
        EffectExecutor, Modification, StaticAbility, Until, continuous::EffectTarget,
        effects::ApplyContinuousEffect,
    };
    ApplyContinuousEffect::new(
        EffectTarget::Specific(id),
        Modification::AddAbility(StaticAbility::shroud()),
        Until::EndOfTurn,
    )
    .execute(g, &mut EffectContext::new_default(id, A))
    .unwrap();
    g.refresh_continuous_state().unwrap();
}
fn spree(def: &CardDefinition, key: &str) {
    for both in [false, true] {
        let mut base = game();
        let (body, relic) = board(&mut base, both);
        let id = base.create_object_from_definition(def, A, Zone::Hand);
        base.player_mut(A)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Red, 1);
        assert!(action(&base, id, CastingMethod::Normal).is_none());
        base.player_mut(A)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Colorless, if both { 4 } else { 2 });
        let modes: &[usize] = if both { &[0, 1] } else { &[0] };
        cast(&mut base, id, CastingMethod::Normal, modes, both);
        let targets = std::iter::once(body)
            .chain(relic)
            .map(Target::Object)
            .collect::<Vec<_>>();
        assert_eq!(base.stack[0].targets, targets);
        let last = if key == "invalid" {
            if both { 3 } else { 1 }
        } else {
            0
        };
        for mask in 0..=last {
            let mut g = base.clone();
            if mask & 1 != 0 {
                shroud(&mut g, body)
            }
            if mask & 2 != 0 {
                shroud(&mut g, relic.unwrap())
            }
            assert_eq!(
                validate_stack_entry_targets(&g, &g.stack[0]).unwrap().2,
                mask == if both { 3 } else { 1 }
            );
            resolve_stack_entry(&mut g).unwrap();
            assert_eq!(g.damage_on(body), if mask & 1 == 0 { 4 } else { 0 });
            if let Some(r) = relic {
                assert_eq!(g.battlefield.contains(&r), mask & 2 != 0)
            }
        }
    }
}
fn opposing(g: &mut GameState) {
    for protected in [false, true] {
        let mut d = CardDefinitionBuilder::new(
            CardId::new(),
            if protected { "Protected" } else { "Ordinary" },
        )
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 3));
        if protected {
            d = d.hexproof()
        }
        g.create_object_from_definition(&d.build(), B, Zone::Battlefield);
    }
}
fn overload(def: &CardDefinition) {
    for overloaded in [false, true] {
        let mut g = game();
        opposing(&mut g);
        let own = creature(&mut g, "Own", 1, 1);
        let id = g.create_object_from_definition(def, A, Zone::Hand);
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        pool.add(ManaSymbol::Blue, 1);
        pool.add(ManaSymbol::Colorless, if overloaded { 6 } else { 1 });
        cast(
            &mut g,
            id,
            if overloaded {
                CastingMethod::Alternative(0)
            } else {
                CastingMethod::Normal
            },
            &[],
            false,
        );
        assert_eq!(g.stack[0].targets.len(), usize::from(!overloaded));
        assert_eq!(
            ironsmith::UnifiedObjectSnapshot::from_object(
                g.object(g.stack[0].object_id).unwrap(),
                &g
            )
            .mana_value(),
            2
        );
        resolve_stack_entry(&mut g).unwrap();
        assert!(g.battlefield.contains(&own));
        assert_eq!(
            g.player(B).unwrap().hand.len(),
            if overloaded { 2 } else { 1 }
        );
    }
}
fn free(def: &CardDefinition, rift: bool) {
    for funded in [false, true] {
        let mut g = game();
        let source = creature(&mut g, "Discover", 2, 8);
        if rift {
            opposing(&mut g);
        }
        g.create_object_from_definition(def, A, Zone::Library);
        if funded {
            let pool = &mut g.player_mut(A).unwrap().mana_pool;
            if rift {
                pool.add(ManaSymbol::Blue, 1);
            }
            pool.add(ManaSymbol::Colorless, if rift { 6 } else { 2 });
        }
        let mut dm = SelectFirstDecisionMaker;
        execute_effect(
            &mut g,
            &Effect::discover(2),
            &mut EffectContext::new(source, A, &mut dm),
        )
        .unwrap();
        assert_eq!(g.stack.len(), usize::from(rift || funded));
        if rift || funded {
            assert_eq!(g.stack[0].targets.len(), 1);
            if !rift {
                assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(&[0usize][..]))
            }
            resolve_stack_entry(&mut g).unwrap();
            if rift {
                assert_eq!(g.player(B).unwrap().hand.len(), 1)
            } else {
                assert_eq!(g.damage_on(source), 4)
            }
        }
        assert_eq!(
            g.player(A).unwrap().mana_pool.total(),
            if rift && funded { 7 } else { 0 }
        );
    }
}

fn order() {
    // First mode makes the second observable. A waiting draw trigger would
    // gain life if it were allowed to resolve between the two instructions.
    thread_local! {static SPELL:CardDefinition=ironsmith_compiler_runtime::compile_to_runtime_definition(
    "Ordering witness","Mana cost: {U}\nType: Instant\nChoose one or more —\n• Draw a card.\n• Discard a card.",false).unwrap();}
    let def = SPELL.with(Clone::clone);
    let mut g = game();
    let watch = CardDefinitionBuilder::new(CardId::new(), "Draw observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            ironsmith::triggers::Trigger::you_draw_card(),
            vec![Effect::gain_life(1)],
        )
        .build();
    let observer = g.create_object_from_definition(&watch, A, Zone::Battlefield);
    g.create_object_from_definition(&watch, A, Zone::Library);
    let id = g.create_object_from_definition(&def, A, Zone::Hand);
    g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Blue, 1);
    cast(&mut g, id, CastingMethod::Normal, &[0, 1], true);
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    for _ in 0..g.players_in_game() {
        apply_priority_response_with_dm(
            &mut g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut SelectFirstDecisionMaker,
        )
        .unwrap();
    }
    assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
    assert!(g.player(A).unwrap().hand.is_empty());
    assert_eq!(g.player(A).unwrap().life, 20);
    assert_eq!(g.stack.len() + q.entries.len(), 1);
    ironsmith::game_loop::put_triggers_on_stack(&mut g, &mut q).unwrap();
    assert_eq!(g.stack[0].object_id, observer);
    resolve_stack_entry(&mut g).unwrap();
    assert_eq!(g.player(A).unwrap().life, 21);
}

struct Retarget(Vec<Vec<Target>>);
impl DecisionMaker for Retarget {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        !self.0.is_empty()
    }
    fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        assert_eq!(
            ctx.requirements
                .iter()
                .map(|r| r.min_targets)
                .sum::<usize>(),
            2
        );
        assert_eq!(
            ctx.requirements
                .iter()
                .map(|r| r.max_targets.unwrap())
                .sum::<usize>(),
            2
        );
        self.0.remove(0)
    }
}
pub(super) fn copy(multiple: bool) {
    let d = catalog("Arc Lightning");
    for change in [false, true] {
        let mut g = game();
        let ids = ["One", "Two", "Three", "Four"].map(|n| creature(&mut g, n, 2, 10));
        let [a, b, c, dest] = ids.map(Target::Object);
        let spell = g.create_object_from_definition(&d, A, Zone::Stack);
        let mut entry = StackEntry::new(spell, A).with_targets(vec![a, b]);
        let req = extract_target_requirements_from_program_with_modes(
            &g,
            d.spell_effect.as_ref().unwrap(),
            A,
            Some(spell),
            None,
        )
        .pop()
        .unwrap();
        for t in [a, b, c, dest] {
            assert!(req.legal_targets.contains(&t))
        }
        entry.target_assignments.push(TargetAssignment {
            spec: req.spec.clone(),
            range: 0..2,
        });
        entry.target_distributions.push(TargetDistribution {
            spec: req.spec,
            range: 0..2,
            allocations: vec![(a, 1), (b, 2)],
        });
        g.push_to_stack(entry);
        let count = if multiple { 2 } else { 1 };
        let mut choices = vec![vec![a, c]];
        if multiple {
            choices.push(vec![dest, b])
        }
        if !change {
            choices.clear()
        }
        let mut dm = Retarget(choices.clone());
        g.push_to_stack(StackEntry::ability(
            ids[0],
            A,
            vec![
                Effect::with_id(
                    0,
                    Effect::copy_spell_n(ChooseSpec::SpecificObject(spell), count),
                ),
                Effect::may_choose_new_targets(EffectId(0)),
            ],
        ));
        let mut state = PriorityLoopState::new(g.players_in_game());
        let mut q = TriggerQueue::new();
        for _ in 0..g.players_in_game() {
            apply_priority_response_with_dm(
                &mut g,
                &mut q,
                &mut state,
                &PriorityResponse::PriorityAction(LegalAction::PassPriority),
                &mut dm,
            )
            .unwrap();
        }
        assert_eq!(g.stack.len(), 1 + count as usize);
        assert_eq!(g.stack[0].targets, vec![a, b]);
        let mut damage = [0u32; 4];
        for e in &g.stack {
            assert_eq!(e.targets.len(), 2);
            assert_eq!(e.target_distributions.len(), 1);
            assert_eq!(
                e.target_distributions[0].allocations,
                vec![(e.targets[0], 1), (e.targets[1], 2)]
            );
            for (i, t) in e.targets.iter().enumerate() {
                damage[ids.iter().position(|&id| Target::Object(id) == *t).unwrap()] += 1 + i as u32
            }
        }
        if change {
            for ch in choices {
                assert!(g.stack.iter().skip(1).any(|e| e.targets == ch))
            }
        } else {
            assert!(g.stack.iter().all(|e| e.targets == [a, b]))
        }
        while !g.stack.is_empty() {
            resolve_stack_entry(&mut g).unwrap()
        }
        assert_eq!(ids.map(|id| g.damage_on(id)), damage);
    }
}
pub(super) fn run(c: &Case) {
    let key = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    match key {
        "history" => history(c),
        "etb-mode" => etb_mode(c),
        "rankle" => rankle(c),
        "epiphany" => epiphany(c),
        "epiphany-counter" => counter_mode(c),
        "modal-choice" => choice(c),
        "entwined" => entwined(c),
        "escalate" => escalate(c),
        "partial" => partial(c),
        "order" => order(),
        "division" | "copies" => copy(key == "copies"),
        _ => {
            let d = if c.scenario.starts_with("shared:") {
                catalog(if key.contains("overload") {
                    "Cyclonic Rift"
                } else {
                    "Explosive Derailment"
                })
            } else {
                c.def.clone()
            };
            match key {
                "price" | "choices" | "invalid" => spree(&d, key),
                "overload" => overload(&d),
                "free-spree" | "free-overload" => free(&d, key == "free-overload"),
                _ => unreachable!(),
            }
        }
    }
}

use Target::{Object as O, Player as P};
use ironsmith::{
    AttackEventTarget, Step, TriggerEvent, UnifiedObjectSnapshot,
    decisions::context::SelectOptionsContext,
    events::{CreatureAttackedEvent, DamageEvent, DamageTarget, EventCause, SpellCastEvent},
    game_loop::{
        build_target_assignments, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
};
struct Mode {
    pick: Option<Vec<usize>>,
    legal: Vec<usize>,
    target: Option<Target>,
}
impl DecisionMaker for Mode {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !c.description.to_lowercase().contains("mode") {
            return SelectFirstDecisionMaker.decide_options(g, c);
        }
        self.legal = c
            .options
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.index)
            .collect();
        assert!(c.options.iter().all(|o| !o.repeatable));
        self.pick.clone().unwrap_or_else(|| vec![self.legal[0]])
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            SelectFirstDecisionMaker.decide_targets(g, c)
        }
    }
}
fn trigger(
    c: &Case,
    g: &mut GameState,
    id: ObjectId,
    p: PlayerId,
    pick: Option<Vec<usize>>,
    target: Option<Target>,
) -> Mode {
    let mut q = TriggerQueue::new();
    let ev = match c.name.as_str() {
        "Demonic Pact" | "Captive Audience" | "Kobayashi Maru Scenario" => {
            g.turn.active_player = p;
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            ironsmith::generate_and_queue_step_triggers(g, &mut q);
            None
        }
        "Gandalf the Grey" => {
            let spell = g.create_object_from_definition(&catalog("Divination"), p, Zone::Stack);
            g.push_to_stack(StackEntry::new(spell, p));
            Some(TriggerEvent::new(
                SpellCastEvent::from_completed_cast(spell, p, Zone::Hand, g),
                Default::default(),
            ))
        }
        "Breeches, Eager Pillager" => Some(TriggerEvent::new(
            CreatureAttackedEvent::new(id, AttackEventTarget::Player(B)),
            Default::default(),
        )),
        "Rankle, Master of Pranks" | "Silent Hallcreeper" => Some(TriggerEvent::new(
            DamageEvent::with_cause(
                id,
                DamageTarget::Player(B),
                2,
                true,
                EventCause::combat_damage(id),
            ),
            Default::default(),
        )),
        _ => {
            if c.scenario == "history" {
                let leave = c.name == "Genku, Future Shaper";
                let x = g.create_object_from_definition(
                    &catalog("Grizzly Bears"),
                    p,
                    if leave { Zone::Battlefield } else { Zone::Hand },
                );
                g.move_object_by_effect(
                    x,
                    if leave {
                        Zone::Graveyard
                    } else {
                        Zone::Battlefield
                    },
                )
                .unwrap();
            }
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            None
        }
    };
    if let Some(ev) = ev {
        q.entries.extend(ironsmith::check_triggers(g, &ev));
    }
    q.entries.retain(|e| e.source == id);
    assert_eq!(q.entries.len(), 1);
    let mut dm = Mode {
        pick,
        legal: vec![],
        target,
    };
    put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
    dm
}
fn history(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let count = if matches!(
        c.name.as_str(),
        "Gandalf the Grey" | "Kobayashi Maru Scenario" | "Demonic Pact"
    ) {
        4
    } else {
        3
    };
    let helper = g.create_object_from_definition(
        &catalog("Grizzly Bears"),
        if c.name == "Kobayashi Maru Scenario" {
            B
        } else {
            A
        },
        Zone::Battlefield,
    );
    if c.id == 9783 {
        g.player_mut(A).unwrap().life = 4;
    }
    if matches!(c.id, 16497 | 25810 | 37278) {
        trigger(c, &mut g, src, A, Some(vec![0]), Some(O(helper)));
        g.move_object_by_effect(helper, Zone::Exile).unwrap();
        resolve_stack_entry(&mut g).unwrap();
        let dm = trigger(c, &mut g, src, A, None, None);
        assert!(!dm.legal.contains(&0));
        assert_ne!(
            g.stack.last().unwrap().chosen_modes.as_deref(),
            Some(&[0usize][..])
        );
        return;
    }
    if matches!(c.id, 16502 | 25813) {
        shroud(&mut g, helper);
        let dm = trigger(c, &mut g, src, A, Some(vec![0]), None);
        assert!(dm.legal.contains(&0));
        let e = g.stack.last().unwrap();
        assert_eq!(e.targets.len(), 1);
        assert!(!e.targets.contains(&O(helper)));
        return;
    }
    // Stacking consumes choices even before any earlier instance resolves.
    let transfer = matches!(c.id, 16499 | 25811 | 25662 | 37280);
    for i in 0..count {
        let p = if transfer && i >= count - 1 { B } else { A };
        if p == B {
            g.set_current_controller(src, B).unwrap();
        }
        let dm = trigger(c, &mut g, src, p, None, None);
        let e = g.stack.last().unwrap();
        assert_eq!(e.object_id, src);
        assert_eq!(e.chosen_modes.as_deref(), Some(&[i][..]));
        assert!(dm.legal.iter().all(|&x| x >= i));
        // Remove earlier instances as if countered, except for overlapping triggers.
        if c.id != 25661 {
            g.pop_from_stack().unwrap();
        }
    }
    let p = if transfer { B } else { A };
    let before = g.stack.len();
    trigger(c, &mut g, src, p, None, None);
    assert_eq!(
        g.stack.len(),
        before + usize::from(c.name == "Gandalf the Grey")
    );
    if !transfer && c.name != "Captive Audience" {
        let fresh = g.move_object_by_effect(src, Zone::Exile).unwrap();
        let fresh = g.move_object_by_effect(fresh, Zone::Battlefield).unwrap();
        trigger(c, &mut g, fresh, A, None, None);
        assert_eq!(
            g.stack.last().unwrap().chosen_modes.as_deref(),
            Some(&[0usize][..])
        );
    }
}
fn etb_mode(c: &Case) {
    etb_availability(c, &c.def, &c.name);
    // Both Guide modes are untargeted. Contrast the same modal ETB with
    // Surveyor, whose second mode becomes unavailable with no legal target.
    if c.scenario == "shared:etb-mode" {
        etb_availability(c, &catalog("Aven Surveyor"), "Aven Surveyor");
    }
}
fn etb_availability(c: &Case, def: &CardDefinition, name: &str) {
    for available in [false, true] {
        let mut g = game();
        let subject = g.create_object_from_definition(def, A, Zone::Hand);
        let src = g.move_object_by_effect(subject, Zone::Battlefield).unwrap();
        let unrestricted = matches!(name, "Sandsteppe Outcast" | "Ainok Guide");
        if !available && name == "Aven Surveyor" {
            shroud(&mut g, src);
        }
        if available {
            let x = g.create_object_from_definition(&catalog("Ornithopter"), B, Zone::Battlefield);
            execute_effect(
                &mut g,
                &Effect::deal_damage(1, ChooseSpec::SpecificObject(x)),
                &mut EffectContext::new_default(src, A),
            )
            .unwrap();
        }
        let dm = trigger(c, &mut g, src, A, Some(vec![0]), None);
        assert_eq!(dm.legal.contains(&1), available || unrestricted);
        assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(&[0usize][..]));
        g.move_object_by_effect(src, Zone::Exile).unwrap();
        resolve_stack_entry(&mut g).unwrap();
        assert_eq!(g.battlefield.len(), usize::from(available));
        assert_eq!(g.player(B).unwrap().hand.len(), 0);
    }
}
fn rankle(c: &Case) {
    for n in [0, 1, 3] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        for p in [A, B] {
            g.create_object_from_definition(&catalog("Forest"), p, Zone::Library);
        }
        let picks = (0..n).collect::<Vec<_>>();
        let dm = trigger(c, &mut g, src, A, Some(picks.clone()), None);
        assert_eq!(dm.legal, vec![0, 1, 2]);
        if n == 0 {
            assert!(g.stack.is_empty());
        } else {
            assert_eq!(g.stack[0].chosen_modes.as_ref(), Some(&picks));
            resolve_stack_entry(&mut g).unwrap();
        }
        for p in [A, B] {
            assert_eq!(g.player(p).unwrap().life, if n == 3 { 19 } else { 20 });
            assert_eq!(g.player(p).unwrap().hand.len(), usize::from(n == 3));
        }
        assert_eq!(g.battlefield.contains(&src), n != 3);
    }
}
fn modal(g: &mut GameState, c: &Case, m: &[usize], t: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(id, A).with_chosen_modes(Some(m.to_vec()));
    // Kaya's Guile chooses two modes without entwine and all four with it.
    if m.len() > (if c.name == "Kaya's Guile" { 2 } else { 1 })
        && (c.name.starts_with("Inscription") || c.scenario == "entwined")
        && !c.def.optional_costs.is_empty()
    {
        let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
        paid.pay_times(0, 1);
        g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
        e = e.with_optional_costs_paid(paid);
    }
    let r = extract_target_requirements_from_program_with_modes(
        g,
        c.def.spell_effect.as_ref().unwrap(),
        A,
        Some(id),
        Some(m),
    );
    e.target_assignments = build_target_assignments(&r, &t, 0).unwrap();
    e.targets = t;
    g.push_to_stack(e);
    id
}
fn finish(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn draw_pile(g: &mut GameState) {
    for _ in 0..7 {
        g.create_object_from_definition(&catalog("Forest"), A, Zone::Library);
    }
}
fn epiphany(c: &Case) {
    for lose in [false, true] {
        let mut g = game();
        draw_pile(&mut g);
        let d = catalog("Grizzly Bears");
        let src = if c.id == 63558 {
            g.create_token_object_from_definition(&d, A, Zone::Battlefield)
        } else {
            g.create_object_from_definition(&d, A, Zone::Battlefield)
        };
        g.add_counters(src, CounterType::PlusOnePlusOne, 2);
        g.tap(src);
        let aura = g.create_object_from_definition(&catalog("Holy Strength"), A, Zone::Battlefield);
        assert!(g.attach_object_to_target(aura, ironsmith::object::AttachmentTarget::Object(src)));
        assert_eq!(g.calculated_power(src), Some(5));
        let bounce = c.id == 63560;
        if bounce {
            modal(&mut g, c, &[2, 3, 4], vec![O(src), O(src), P(A)]);
        } else {
            modal(&mut g, c, &[3, 4], vec![O(src), P(A)]);
        }
        if lose {
            g.move_object_by_effect(src, Zone::Exile).unwrap();
        }
        finish(&mut g);
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            1 + usize::from(bounce && !lose)
        );
        let new = g
            .battlefield
            .iter()
            .copied()
            .filter(|&x| x != src && x != aura)
            .collect::<Vec<_>>();
        assert_eq!(new.len(), usize::from(!lose));
        if !lose {
            let x = new[0];
            assert!(!g.is_tapped(x));
            assert_eq!(g.calculated_power(x), Some(2));
            assert_eq!(g.calculated_toughness(x), Some(2));
            assert_eq!(g.object(x).unwrap().name.to_string(), "Grizzly Bears");
            assert!(
                !g.object(aura)
                    .unwrap()
                    .attached_to
                    .eq(&Some(ironsmith::object::AttachmentTarget::Object(x)))
            );
        }
    }
}
fn counter_mode(c: &Case) {
    let mut g = game();
    let equip = g.create_object_from_definition(&catalog("Bonesplitter"), A, Zone::Battlefield);
    let body = creature(&mut g, "Body", 2, 2);
    let mana = g.create_object_from_definition(&catalog("Forest"), A, Zone::Battlefield);
    let replacement = g.create_object_from_definition(&catalog("Clone"), A, Zone::Battlefield);
    let d = catalog("Bonesplitter");
    let p = d
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            ironsmith::AbilityKind::Activated(t) => Some(t.effects.clone()),
            _ => None,
        })
        .unwrap();
    let mut e = StackEntry::ability(equip, A, p.clone()).with_targets(vec![O(body)]);
    let r = extract_target_requirements_from_program_with_modes(&g, &p, A, Some(equip), None);
    e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
    g.push_to_stack(e.clone());
    let aid = g.stack[0].target_id();
    let id = modal(&mut g, c, &[1], vec![O(aid)]);
    let req = extract_target_requirements_from_program_with_modes(
        &g,
        c.def.spell_effect.as_ref().unwrap(),
        A,
        Some(id),
        Some(&[1]),
    );
    for bad in [mana, replacement, equip] {
        assert!(!req[0].legal_targets.contains(&O(bad)));
    }
    finish(&mut g);
    assert!(g.stack.is_empty());
    assert!(g.object(equip).unwrap().attached_to.is_none());
    g.push_to_stack(e);
    finish(&mut g);
    assert_eq!(
        g.object(equip).unwrap().attached_to,
        Some(ironsmith::object::AttachmentTarget::Object(body))
    );
    assert_eq!(g.calculated_power(body), Some(4));
}
fn entwined(c: &Case) {
    for same in [false, true] {
        let mut g = game();
        draw_pile(&mut g);
        match c.name.as_str() {
            "Goblin War Party" => {
                let m = if same { vec![0, 1] } else { vec![0] };
                modal(&mut g, c, &m, vec![]);
                finish(&mut g);
                assert_eq!(g.battlefield.len(), 3);
                for &id in g.battlefield.iter() {
                    assert_eq!(g.calculated_power(id), Some(if same { 2 } else { 1 }));
                    assert_eq!(
                        UnifiedObjectSnapshot::from_object_with_calculated_characteristics(
                            g.object(id).unwrap(),
                            &g
                        )
                        .has_haste(),
                        same
                    );
                }
            }
            "Promise of Power" => {
                let m = if same { vec![0, 1] } else { vec![1] };
                g.create_object_from_definition(&catalog("Forest"), A, Zone::Hand);
                modal(&mut g, c, &m, vec![]);
                finish(&mut g);
                assert_eq!(g.player(A).unwrap().life, if same { 15 } else { 20 });
                assert_eq!(
                    g.calculated_power(g.battlefield[0]),
                    Some(if same { 6 } else { 1 })
                );
            }
            "Grab the Reins" => {
                let x = g.create_object_from_definition(
                    &catalog("Grizzly Bears"),
                    B,
                    Zone::Battlefield,
                );
                modal(&mut g, c, &[0, 1], vec![O(x), P(B)]);
                if !same {
                    g.move_object_by_effect(x, Zone::Exile).unwrap();
                }
                finish(&mut g);
                assert_eq!(g.player(B).unwrap().life, if same { 18 } else { 20 });
                assert_eq!(g.player(B).unwrap().graveyard.len(), usize::from(same));
            }
            "Kaya's Guile" => {
                let x = g.create_object_from_definition(
                    &catalog("Doomed Traveler"),
                    B,
                    Zone::Battlefield,
                );
                let key = g.object(x).unwrap().stable_id;
                let m = if same { vec![0, 1, 2, 3] } else { vec![0, 2] };
                modal(&mut g, c, &m, vec![]);
                finish(&mut g);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    if same { Zone::Exile } else { Zone::Graveyard }
                );
                assert_eq!(g.player(A).unwrap().life, if same { 24 } else { 20 });
                assert_eq!(g.battlefield.len(), 1);
                assert!(g.stack.is_empty());
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert!(q.entries.iter().any(|e| e.source == x));
            }
            "Twisted Reflection" => {
                let x = creature(&mut g, "A", 8, 4);
                let y = creature(&mut g, "B", 7, 1);
                let id = modal(&mut g, c, &[0, 1], vec![O(x), O(if same { x } else { y })]);
                assert_eq!(g.current_colors(id), Some(ironsmith::ColorSet::BLUE));
                finish(&mut g);
                assert_eq!(
                    (g.calculated_power(x), g.calculated_toughness(x)),
                    if same {
                        (Some(4), Some(2))
                    } else {
                        (Some(2), Some(4))
                    }
                );
                assert_eq!(g.calculated_power(y), Some(if same { 7 } else { 1 }));
            }
            _ => unreachable!(),
        }
    }
}
fn choice(c: &Case) {
    for populated in [false, true] {
        let mut g = game();
        let (cost, valid) = match c.name.as_str() {
            "Bant Charm" => ("GWU", vec![populated, populated, false]),
            "Esper Charm" => ("WUB", vec![populated, true, true]),
            "Grixis Charm" => ("UBR", vec![populated, populated, true]),
            "Jund Charm" => ("BRG", vec![true, true, populated]),
            "Naya Charm" => ("RGW", vec![populated, populated, true]),
            "Cryptic Command" => ("CUUU", vec![false, populated, true, true]),
            "Kaya's Guile" => ("CWB", vec![true; 4]),
            "Rootcast Apprenticeship" => ("CCCG", vec![populated, false, true, true]),
            "Sublime Epiphany" => ("CCCCUU", vec![false, false, populated, populated, true]),
            _ => unreachable!(),
        };
        for b in cost.bytes() {
            g.player_mut(A).unwrap().mana_pool.add(
                match b {
                    b'W' => ManaSymbol::White,
                    b'U' => ManaSymbol::Blue,
                    b'B' => ManaSymbol::Black,
                    b'R' => ManaSymbol::Red,
                    b'G' => ManaSymbol::Green,
                    _ => ManaSymbol::Colorless,
                },
                1,
            );
        }
        if populated {
            g.create_object_from_definition(&catalog("Ornithopter"), A, Zone::Battlefield);
            g.create_object_from_definition(&catalog("Glorious Anthem"), A, Zone::Battlefield);
            g.create_object_from_definition(&catalog("Forest"), A, Zone::Graveyard);
        }
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let a = action(&g, id, CastingMethod::Normal);
        if !valid.iter().any(|x| *x) {
            assert!(a.is_none());
            continue;
        }
        let mut q = TriggerQueue::new();
        let mut state = PriorityLoopState::new(g.players_in_game());
        let dm = &mut SelectFirstDecisionMaker;
        let mut progress = apply_priority_response_with_dm(
            &mut g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(a.unwrap()),
            dm,
        )
        .unwrap();
        let mut selected = vec![];
        for _ in 0..28 {
            if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
                break;
            }
            let GameProgress::NeedsDecisionCtx(ctx) = progress else {
                panic!("missing decision")
            };
            progress = if let DecisionContext::Modes(m) = &ctx {
                assert_eq!(
                    m.spec.modes.iter().map(|x| x.legal).collect::<Vec<_>>(),
                    valid
                );
                let repeat = c.name == "Rootcast Apprenticeship";
                assert_eq!(m.spec.allow_repeated_modes, repeat);
                let min = if repeat {
                    3
                } else if matches!(c.name.as_str(), "Kaya's Guile" | "Cryptic Command") {
                    2
                } else {
                    1
                };
                assert_eq!(m.spec.min_modes, min);
                let mut legal = valid
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &x)| x.then_some(i));
                selected = if repeat {
                    vec![2; 3]
                } else {
                    legal.by_ref().take(min).collect()
                };
                apply_priority_response_with_dm(
                    &mut g,
                    &mut q,
                    &mut state,
                    &PriorityResponse::Modes(selected.clone()),
                    dm,
                )
                .unwrap()
            } else {
                apply_decision_context_with_dm(&mut g, &mut q, &mut state, &ctx, dm).unwrap()
            };
        }
        assert_eq!(g.stack.len(), 1);
        assert!(!selected.is_empty());
        assert_eq!(g.stack[0].chosen_modes.as_ref(), Some(&selected));
        if c.name.ends_with("Charm") {
            let expected = match (c.name.as_str(), selected[0]) {
                ("Esper Charm", 1) | ("Grixis Charm", 2) => 0,
                _ => 1,
            };
            assert_eq!(g.stack[0].targets.len(), expected);
        }
    }
}
fn escalate(c: &Case) {
    for extra in [false, true] {
        let mut g = game();
        let src = creature(&mut g, "New arrival", 4, 7);
        g.create_object_from_definition(&catalog("Glorious Anthem"), B, Zone::Battlefield);
        g.create_object_from_definition(&catalog("Bonesplitter"), B, Zone::Battlefield);
        let (cost, green) = match c.id {
            6778 | 8007 | 8022 => (2, false),
            8014 => (3, false),
            12303 => (1, true),
            12264 | 12279 | 12283 => (0, false),
            _ => (1, false),
        };
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        if c.id == 8007 {
            // Borrowed Grace's escalate payment is {1}{W}.
            pool.add(ManaSymbol::White, 1);
            pool.add(ManaSymbol::Colorless, 1);
        } else {
            pool.add(
                if green {
                    ManaSymbol::Green
                } else {
                    ManaSymbol::Colorless
                },
                cost,
            );
        }
        if c.id == 12264 {
            g.create_object_from_definition(&catalog("Forest"), A, Zone::Hand);
        }
        g.create_object_from_definition(&c.def, A, Zone::Library);
        let selected = if extra { vec![0usize, 1] } else { vec![0] };
        let mut dm = Mode {
            pick: Some(selected.clone()),
            legal: vec![],
            target: None,
        };
        execute_effect(
            &mut g,
            &Effect::discover(5),
            &mut EffectContext::new(src, A, &mut dm),
        )
        .unwrap();
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].chosen_modes.as_ref(), Some(&selected));
        assert_eq!(
            g.player(A).unwrap().mana_pool.total() as usize,
            if extra { 0 } else { cost as usize }
        );
        if matches!(c.id, 12279 | 12283) {
            assert_eq!(g.is_tapped(src), extra);
        }
        if c.id == 12264 {
            assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(extra));
        }
    }
}
fn partial(c: &Case) {
    for mask in 0u32..4 {
        let mut g = game();
        draw_pile(&mut g);
        let a = creature(&mut g, "Friendly", if c.id == 33236 { -2 } else { 3 }, 8);
        let b = g.create_object_from_definition(&catalog("Grizzly Bears"), B, Zone::Battlefield);
        let remove = |g: &mut GameState, a: ObjectId, b: ObjectId| {
            for (x, bit) in [(a, 1), (b, 2)] {
                if mask & bit != 0 {
                    g.move_object_by_effect(x, Zone::Exile).unwrap();
                }
            }
        };
        match c.id {
            8728 | 8729 | 33234 => {
                let fight = c.id == 33234;
                modal(&mut g, c, &[if fight { 2 } else { 0 }], vec![O(a), O(b)]);
                remove(&mut g, a, b);
                finish(&mut g);
                if mask & 1 == 0 {
                    assert_eq!(g.damage_on(a), if fight && mask == 0 { 2 } else { 0 });
                    assert_eq!(g.calculated_power(a), Some(if fight { 3 } else { 4 }));
                }
                if mask & 2 == 0 {
                    assert_eq!(
                        g.damage_on(b),
                        if mask != 0 {
                            0
                        } else if fight {
                            3
                        } else {
                            4
                        }
                    );
                }
            }
            33235 => {
                modal(&mut g, c, &[0, 1, 2], vec![O(a), P(A), O(a), O(b)]);
                remove(&mut g, a, b);
                finish(&mut g);
                assert_eq!(
                    g.player(A).unwrap().life,
                    if mask & 1 == 0 { 25 } else { 20 }
                );
                if mask == 0 {
                    assert_eq!(g.damage_on(b), 5);
                }
            }
            33236 => {
                if mask % 2 == 0 {
                    creature(&mut g, "Positive", 3, 4);
                }
                modal(&mut g, c, &[1], vec![P(A)]);
                finish(&mut g);
                assert_eq!(
                    g.player(A).unwrap().life,
                    if mask % 2 == 0 { 23 } else { 20 }
                );
            }
            12304 => {
                let art =
                    g.create_object_from_definition(&catalog("Bonesplitter"), B, Zone::Battlefield);
                let ench = g.create_object_from_definition(
                    &catalog("Glorious Anthem"),
                    B,
                    Zone::Battlefield,
                );
                modal(&mut g, c, &[0, 1], vec![O(art), O(ench)]);
                remove(&mut g, art, ench);
                assert_eq!(
                    validate_stack_entry_targets(&g, &g.stack[0]).unwrap().2,
                    mask == 3
                );
                finish(&mut g);
                assert_eq!(
                    g.player(B).unwrap().graveyard.len(),
                    2 - mask.count_ones() as usize
                );
            }
            14346 | 44187 | 33244 | 33245 => {
                let insight = matches!(c.id, 33244 | 33245);
                let extra = insight && mask >= 2;
                let modes = match c.id {
                    14346 => vec![1, 3],
                    44187 => vec![1, 2, 2],
                    _ if extra => vec![0, 1, 2],
                    _ => vec![0, 1],
                };
                let mut t = vec![O(a)];
                if extra {
                    t.push(P(A));
                }
                modal(&mut g, c, &modes, t);
                remove(&mut g, a, b);
                finish(&mut g);
                let hand = usize::from(mask & 1 == 0)
                    + if mask & 1 == 0 || extra {
                        if c.id == 14346 { 1 } else { 2 }
                    } else {
                        0
                    };
                assert_eq!(g.player(A).unwrap().hand.len(), hand);
                if extra {
                    assert!(
                        g.battlefield
                            .iter()
                            .any(|&x| x != b && g.calculated_power(x) == Some(hand as i32))
                    );
                }
            }
            _ => unreachable!(),
        }
    }
}
