use super::*;
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    CastingMethod, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol,
    ObjectFilter, PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry, StaticAbility,
    Step, Target, TriggerQueue, check_triggers, compute_legal_actions,
    cost::TotalCost,
    decision::GameProgress,
    decisions::context::{BooleanContext, SelectOptionsContext, TargetsContext},
    events::{SpellCastEvent, zones::matchers::WouldChangeZoneMatcher},
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    generate_step_trigger_events,
    object::AttachmentTarget,
    replacement::{ReplacementAction, ReplacementEffect},
    triggers::{Trigger, TriggerEvent, check_delayed_triggers},
};
#[derive(Default)]
struct Pick {
    accept: bool,
    last: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().copied().take(r.min_targets))
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let mut v: Vec<_> = c
            .options
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.index)
            .collect();
        if self.last && c.description.to_lowercase().contains("replacement") {
            v.reverse();
        }
        v.truncate(if self.accept { c.min.max(1) } else { c.min });
        v
    }
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn perform(g: &mut GameState, a: LegalAction, dm: &mut Pick) {
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        dm,
    )
    .unwrap();
    for _ in 0..16 {
        if state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("pending action")
        };
        progress = apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm).unwrap();
    }
    assert!(
        state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
    );
    drain(g, &mut q, dm)
}
fn drain(g: &mut GameState, q: &mut TriggerQueue, dm: &mut Pick) {
    try_drain_pending_trigger_events(g, q).unwrap();
    put_triggers_on_stack_with_dm(g, q, dm).unwrap();
}
fn spell(e: Vec<Effect>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Probe")
        .card_types(vec![Instant])
        .mana_cost(ManaCost::new())
        .with_spell_effect(e)
        .build()
}

fn channel(c: &Case) {
    let (mode, costs) = c.scenario.split_once(':').unwrap();
    let mut base = game();
    let source = base.create_object_from_definition(&c.def, A, Zone::Hand);
    let indexes: Vec<_> = base
        .object(source)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            (matches!(a.kind, AbilityKind::Activated(_)) && a.functions_in(&Zone::Hand))
                .then_some(i)
        })
        .collect();
    assert_eq!(indexes.len(), costs.split(',').count());
    for (index, cost) in indexes.into_iter().zip(costs.split(',')) {
        let mut g = base.clone();
        for pip in cost.trim_matches(['{', '}']).split("}{") {
            let pool = &mut g.player_mut(A).unwrap().mana_pool;
            match pip {
                "W" => pool.white += 1,
                "U" => pool.blue += 1,
                "B" => pool.black += 1,
                "R" => pool.red += 1,
                "G" => pool.green += 1,
                "X" => {}
                n => pool.colorless += n.parse::<u64>().unwrap(),
            }
        }
        let action = LegalAction::ActivateAbility {
            source,
            ability_index: index,
        };
        if mode == "channel_target" && c.name == "Jukai Preserver" {
            // "Up to two" permits zero. Contrast with a mandatory target.
            assert!(compute_legal_actions(&g, A).unwrap().contains(&action));
            let mut zero = g.clone();
            perform(&mut zero, action.clone(), &mut Pick::default());
            assert!(zero.stack.last().unwrap().targets.is_empty());
            assert!(zero.player(A).unwrap().hand.is_empty());
            let def = super::subject(
                &serde_json::json!({"route":"ironhoof-boar","faces":["Ironhoof Boar"]}),
            )
            .remove(0);
            channel(&Case {
                id: c.id,
                name: def.card.name.clone(),
                comment: c.comment.clone(),
                scenario: "channel_target:{1}{R}".into(),
                subject: Subject {
                    faces: vec![def.clone()],
                    def,
                },
                accessed: Default::default(),
            });
        } else if mode == "channel_target" {
            assert!(
                !compute_legal_actions(&g, A).unwrap().contains(&action),
                "no target is legal"
            );
            assert!(g.player(A).unwrap().hand.contains(&source));
        }
        let d = CardDefinitionBuilder::new(CardId::new(), "Flying construct")
            .card_types(vec![Creature, Artifact])
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_ability(Ability::static_ability(StaticAbility::flying()))
            .build();
        let body = g.create_object_from_definition(&d, A, Zone::Battlefield);
        g.create_object_from_definition(&d, B, Zone::Battlefield);
        g.create_object_from_definition(&d, A, Zone::Graveyard);
        let land = CardDefinitionBuilder::new(CardId::new(), "Target land")
            .card_types(vec![Land])
            .build();
        g.create_object_from_definition(&land, A, Zone::Battlefield);
        if c.name.starts_with("Eiganjo,") {
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut combat = ironsmith::CombatState::default();
            combat.attackers.push(ironsmith::AttackerInfo {
                creature: body,
                target: ironsmith::AttackTarget::Player(B),
            });
            g.combat = Some(combat);
        }
        if c.name == "Mirrorshell Crab" {
            let id =
                g.create_object_from_definition(&spell(vec![Effect::gain_life(1)]), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(id, B));
        }
        let stable = g.object(source).unwrap().stable_id;
        assert!(
            compute_legal_actions(&g, A).unwrap().contains(&action),
            "channel cost {cost}"
        );
        let n = g.stack.len();
        perform(&mut g, action, &mut Pick::default());
        assert!(g.stack[n].is_ability);
        if mode == "channel_target" && c.name != "Jukai Preserver" {
            assert!(!g.stack[n].targets.is_empty());
        }
        assert!(g.player(A).unwrap().hand.is_empty());
        let card = g.find_object_by_stable_id(stable).unwrap();
        assert!(
            g.player(A).unwrap().graveyard.contains(&card),
            "discard before resolution"
        );
    }
}

fn engine(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Activator")
        .card_types(vec![Artifact, Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .with_ability(Ability::activated(
            TotalCost::free(),
            vec![Effect::gain_life(1)],
        ))
        .with_ability(Ability::mana(
            TotalCost::from_costs(vec![ironsmith::costs::Cost::tap()]),
            vec![ManaSymbol::Green],
        ))
        .with_trigger(Trigger::becomes_tapped(), vec![Effect::gain_life(2)])
        .build();
    let id = g.create_object_from_definition(&d, p, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    id
}
fn availability(
    g: &mut GameState,
    p: PlayerId,
    id: ObjectId,
    spell: Option<ObjectId>,
) -> (bool, bool, bool) {
    g.turn.priority_player = Some(p);
    g.refresh_continuous_state().unwrap();
    let actions = compute_legal_actions(g, p).unwrap();
    assert!(actions.contains(&LegalAction::PassPriority));
    (
        actions.contains(&LegalAction::ActivateAbility {
            source: id,
            ability_index: 0,
        }),
        actions
            .iter()
            .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==id)),
        actions
            .iter()
            .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if Some(*spell_id)==spell)),
    )
}
fn restrict(c: &Case) {
    let mut g = game();
    let body = engine(&mut g, B);
    assert_eq!(availability(&mut g, B, body, None), (true, true, false));
    let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.scenario.starts_with("aura") {
        assert!(g.attach_object_to_target(source, AttachmentTarget::Object(body)));
    }
    assert_eq!(
        availability(&mut g, B, body, None),
        (false, c.scenario.ends_with("mana"), false)
    );
    let mut q = TriggerQueue::new();
    let mut dm = Pick::default();
    g.push_to_stack(StackEntry::ability(
        source,
        A,
        vec![Effect::tap(ChooseSpec::SpecificObject(body))],
    ));
    resolve(&mut g, &mut dm);
    drain(&mut g, &mut q, &mut dm);
    assert!(
        g.stack.iter().any(|e| e.is_ability && e.object_id == body),
        "trigger remains active"
    );
    g.move_object_by_effect(source, Zone::Exile).unwrap();
    g.untap(body);
    assert_eq!(availability(&mut g, B, body, None), (true, true, false));
}

fn split(g: &mut GameState, c: &Case, kicked: bool) -> ObjectId {
    let id = if c.name == "Samut, Tyrant of Naktamun" {
        // Samut grants split second to its controller's spells.
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.create_object_from_definition(&spell(vec![Effect::gain_life(1)]), A, Zone::Stack)
    } else {
        g.create_object_from_definition(&c.def, A, Zone::Stack)
    };
    if kicked {
        g.object_mut(id)
            .unwrap()
            .optional_costs_paid
            .mark_label_paid("Kicker");
    }
    g.push_to_stack(StackEntry::new(id, A));
    id
}
fn lock(c: &Case) {
    for p in [A, B] {
        let mut g = game();
        let body = engine(&mut g, p);
        let d = spell(vec![Effect::gain_life(1)]);
        let hand = g.create_object_from_definition(&d, p, Zone::Hand);
        let previous = g.create_object_from_definition(&d, B, Zone::Stack);
        g.push_to_stack(StackEntry::new(previous, B));
        g.push_to_stack(StackEntry::ability(body, p, vec![Effect::gain_life(3)]));
        let open = (true, true, true);
        assert_eq!(availability(&mut g, p, body, Some(hand)), open);
        if c.name == "Molten Disaster" {
            let mut normal = g.clone();
            split(&mut normal, c, false);
            assert_eq!(availability(&mut normal, p, body, Some(hand)), open);
        }
        let id = split(&mut g, c, c.name == "Molten Disaster");
        assert_eq!(
            availability(&mut g, p, body, Some(hand)),
            (false, true, false)
        );
        assert_eq!(g.stack[0].object_id, previous);
        assert_eq!(g.stack[1].object_id, body);
        let mut dm = Pick::default();
        g.push_to_stack(StackEntry::ability(
            body,
            p,
            vec![Effect::counter(ChooseSpec::SpecificObject(id))],
        ));
        resolve(&mut g, &mut dm);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(availability(&mut g, p, body, Some(hand)), open);
        resolve(&mut g, &mut dm);
        resolve(&mut g, &mut dm);
        assert_eq!(g.player(p).unwrap().life, 23 + i32::from(p == B));
    }
}
fn triggered(c: &Case) {
    let offer = c.scenario == "offer";
    for locked in [true, false] {
        let mut g = game();
        let d = spell(vec![Effect::gain_life(2)]);
        let victim = creature(&mut g, "Recipient", 3, 3);
        let response = g.create_object_from_definition(&d, A, Zone::Hand);
        let effect = if offer {
            Effect::may_cast_matching_spell_without_paying_mana_cost(
                PlayerFilter::You,
                ObjectFilter::default(),
                Zone::Hand,
            )
        } else {
            Effect::tap(ChooseSpec::target(ChooseSpec::creature()))
        };
        let mut a = Ability::triggered(Trigger::spell_cast(None, PlayerFilter::You), vec![effect]);
        if !offer {
            if let AbilityKind::Triggered(t) = &mut a.kind {
                t.choices = vec![ChooseSpec::target(ChooseSpec::creature())];
            }
        }
        let obs = CardDefinitionBuilder::new(CardId::new(), "Watch cast")
            .card_types(vec![Artifact])
            .with_ability(a)
            .build();
        let source = g.create_object_from_definition(&obs, A, Zone::Battlefield);
        let id = if locked {
            split(&mut g, c, c.name == "Molten Disaster")
        } else {
            let s = g.create_object_from_definition(&d, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A));
            s
        };
        let ev = TriggerEvent::new_with_provenance(
            SpellCastEvent::from_completed_cast(id, A, Zone::Hand, &g),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        for tr in check_triggers(&g, &ev) {
            if tr.source == source {
                q.add(tr);
            }
        }
        let mut dm = Pick {
            accept: true,
            last: false,
        };
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].object_id, source);
        if !offer {
            assert_eq!(g.stack[1].targets, vec![Target::Object(victim)]);
        }
        resolve(&mut g, &mut dm);
        assert_eq!(g.stack[0].object_id, id);
        if offer {
            assert_eq!(g.player(A).unwrap().hand.contains(&response), locked);
            assert_eq!(g.stack.len(), if locked { 1 } else { 2 });
        } else {
            assert!(g.is_tapped(victim));
        }
    }
}

fn upkeep(g: &mut GameState, p: PlayerId, dm: &mut Pick) {
    g.turn.turn_number += 1;
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let event = generate_step_trigger_events(g).unwrap();
    let mut q = TriggerQueue::new();
    for t in check_delayed_triggers(g, &event) {
        q.add(t);
    }
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}

fn rebound(c: &Case) {
    let key = c.scenario.as_str();
    let mut g = game();
    let mut dm = Pick::default();
    let marker = creature(&mut g, "Response source", 2, 2);
    let body = CardDefinitionBuilder::new(CardId::new(), "Recipient")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build();
    let opponent = g.create_object_from_definition(&body, B, Zone::Battlefield);
    let grave = g.create_object_from_definition(&body, A, Zone::Graveyard);
    if c.name == "Profound Journey" {
        // The first resolution removes the original target from the graveyard.
        g.create_object_from_definition(&body, A, Zone::Graveyard);
    }
    let own = g.create_object_from_definition(&body, A, Zone::Battlefield);
    for p in [A, B] {
        for _ in 0..4 {
            g.create_object_from_definition(&body, p, Zone::Library);
        }
    }
    let targets = match c.name.as_str() {
        "Artful Maneuver" | "Center Soul" | "Emerge Unscathed" | "Ephemerate"
        | "Distortion Strike" | "Prey's Vengeance" | "Taigam's Strike" | "Virulent Swipe" => {
            vec![Target::Object(own)]
        }
        "Blessed Reincarnation" | "Ojutai's Breath" | "Void Squall" => {
            vec![Target::Object(opponent)]
        }
        "Recurring Insight" | "Consuming Vapors" | "Staggershock" => vec![Target::Player(B)],
        "Profound Journey" => vec![Target::Object(grave)],
        _ => vec![],
    };
    let d = if c.name == "Cast Through Time" {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        spell(vec![Effect::gain_life(1)])
    } else {
        c.def.clone()
    };
    if key == "free" {
        let mut g = g.clone();
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        let stable = g.object(id).unwrap().stable_id;
        g.push_to_stack(StackEntry::ability(
            marker,
            A,
            vec![Effect::may_cast_matching_spell_without_paying_mana_cost(
                PlayerFilter::You,
                ObjectFilter::default(),
                Zone::Hand,
            )],
        ));
        dm.accept = true;
        resolve(&mut g, &mut dm);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.object(g.stack[0].object_id).unwrap().stable_id, stable);
        assert_eq!(
            g.object(g.stack[0].object_id)
                .unwrap()
                .mana_spent_to_cast
                .total(),
            0
        );
        dm.accept = false;
        resolve(&mut g, &mut dm);
        assert_eq!(
            g.object(g.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            Zone::Exile
        );
    }
    let id = g.create_object_from_definition(&d, A, Zone::Stack);
    let stable = g.object(id).unwrap().stable_id;
    let mut entry = StackEntry::new(id, A).with_targets(targets);
    if key == "origin" {
        entry.casting_method = CastingMethod::PlayFrom {
            source: marker,
            zone: Zone::Exile,
            use_alternative: None,
        };
    }
    g.push_to_stack(entry);
    let zone = |g: &GameState| {
        g.object(g.find_object_by_stable_id(stable).unwrap())
            .unwrap()
            .zone
    };
    if key == "replace" {
        let replacement = ReplacementEffect::with_matcher(
            marker,
            A,
            WouldChangeZoneMatcher::new(
                ObjectFilter::specific(id),
                Some(Zone::Stack),
                Some(Zone::Graveyard),
            ),
            ReplacementAction::ChangeDestination(Zone::Hand),
        );
        g.effect_store
            .replacement_effects
            .add_one_shot_effect(replacement);
        let mut outcomes = vec![];
        for last in [false, true] {
            let mut trial = g.clone();
            dm.last = last;
            resolve(&mut trial, &mut dm);
            outcomes.push(zone(&trial));
        }
        assert!(
            outcomes.contains(&Zone::Hand) && outcomes.contains(&Zone::Exile),
            "{outcomes:?}"
        );
        return;
    }
    if key == "counter" {
        g.push_to_stack(StackEntry::ability(
            marker,
            B,
            vec![Effect::counter(ChooseSpec::SpecificObject(id))],
        ));
        resolve(&mut g, &mut dm);
        assert!(g.stack.is_empty());
        assert_eq!(zone(&g), Zone::Graveyard);
        upkeep(&mut g, A, &mut dm);
        assert!(g.stack.is_empty());
        return;
    }
    if key == "copy" {
        g.push_to_stack(StackEntry::ability(
            marker,
            A,
            vec![Effect::copy_spell_n(ChooseSpec::SpecificObject(id), 1)],
        ));
        resolve(&mut g, &mut dm);
        assert_eq!(g.stack.len(), 2);
        let copy = g.stack[1].object_id;
        let sid = g.object(copy).unwrap().stable_id;
        resolve(&mut g, &mut dm);
        assert_ne!(
            g.find_object_by_stable_id(sid)
                .and_then(|o| g.object(o))
                .map(|o| o.zone),
            Some(Zone::Exile)
        );
        assert_eq!(g.stack[0].object_id, id);
        g.push_to_stack(StackEntry::ability(
            marker,
            B,
            vec![Effect::counter(ChooseSpec::SpecificObject(id))],
        ));
        resolve(&mut g, &mut dm);
        upkeep(&mut g, A, &mut dm);
        assert!(g.stack.is_empty());
        return;
    }
    resolve(&mut g, &mut dm);
    assert!(g.stack.is_empty());
    if key == "origin" {
        assert_eq!(zone(&g), Zone::Graveyard);
        upkeep(&mut g, A, &mut dm);
        assert!(g.stack.is_empty());
    } else {
        assert_eq!(zone(&g), Zone::Exile);
        if matches!(key, "decline" | "recast") {
            upkeep(&mut g, B, &mut dm);
            assert!(g.stack.is_empty());
            upkeep(&mut g, A, &mut dm);
            assert_eq!(g.stack.len(), 1);
            if key == "decline" {
                let mut decline = g.clone();
                resolve(&mut decline, &mut dm);
                assert_eq!(zone(&decline), Zone::Exile);
                upkeep(&mut decline, A, &mut dm);
                assert!(decline.stack.is_empty());
            }
            dm.accept = true;
            resolve(&mut g, &mut dm);
            assert_eq!(zone(&g), Zone::Stack);
            assert_eq!(g.stack.len(), 1);
            let again = g.stack[0].object_id;
            if key == "recast" {
                let mut counter = g.clone();
                counter.push_to_stack(StackEntry::ability(
                    marker,
                    B,
                    vec![Effect::counter(ChooseSpec::SpecificObject(again))],
                ));
                resolve(&mut counter, &mut dm);
                assert_eq!(zone(&counter), Zone::Graveyard);
            }
            dm.accept = false;
            resolve(&mut g, &mut dm);
            assert_eq!(zone(&g), Zone::Graveyard);
            upkeep(&mut g, A, &mut dm);
            assert!(g.stack.is_empty());
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        key if key.starts_with("channel_") => channel(c),
        "lock" => lock(c),
        "trigger" | "offer" => triggered(c),
        "aura" | "aura_mana" | "lock_all" | "lock_mana" => restrict(c),
        "counter" | "replace" | "copy" | "origin" | "hand" | "decline" | "recast" | "free" => {
            rebound(c)
        }
        _ => panic!("unexpected case {}", c.scenario),
    }
}
