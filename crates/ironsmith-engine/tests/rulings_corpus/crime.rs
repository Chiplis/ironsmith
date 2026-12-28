use super::*;
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectFilter,
    PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry, StaticAbility, Subtype,
    Supertype, Target, TriggerQueue,
    cost::TotalCost,
    decision::GameProgress,
    decisions::context::{BooleanContext, OrderContext, SelectOptionsContext, TargetsContext},
    effect::Condition,
    effects::RetargetStackObjectEffect,
    events::{BecomesTargetedEvent, KeywordActionKind},
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm,
        put_triggers_on_stack_with_dm, resolve_stack_entry, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::{Trigger, TriggerEvent},
};
#[derive(Default)]
struct Pick {
    want: Vec<Target>,
    top: Option<ObjectId>,
}
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        ctx.requirements
            .iter()
            .filter_map(|r| {
                self.want
                    .iter()
                    .find(|t| r.legal_targets.contains(t))
                    .copied()
                    .or_else(|| r.legal_targets.first().copied())
            })
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
        ctx.options
            .iter()
            .filter(|o| o.legal)
            .take(ctx.min)
            .map(|o| o.index)
            .collect()
    }
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        false
    }
    fn decide_order(&mut self, _: &GameState, ctx: &OrderContext) -> Vec<ObjectId> {
        let mut order: Vec<_> = ctx.items.iter().map(|i| i.0).collect();
        if let Some(id) = self.top {
            if let Some(i) = ctx.item_sources.iter().position(|s| *s == Some(id)) {
                order.swap(0, i)
            }
        }
        order
    }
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
fn cast(g: &mut GameState, p: PlayerId, d: &CardDefinition, dm: &mut Pick) -> ObjectId {
    g.turn.priority_player = Some(p);
    let id = g.create_object_from_definition(d, p, Zone::Hand);
    let a = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .unwrap();
    let idx = g.stack.len();
    perform(g, a, dm);
    assert!(!g.stack[idx].is_ability);
    g.stack[idx].object_id
}
fn probe(g: &mut GameState, src: ObjectId, e: Effect, dm: &mut Pick) {
    g.push_to_stack(StackEntry::ability(src, A, vec![e]));
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn watch(g: &mut GameState, c: &Case, grave: bool) -> ObjectId {
    let d = if c.scenario.starts_with("shared:") {
        CardDefinitionBuilder::new(CardId::new(), "Crime observer")
            .card_types(vec![Artifact])
            .with_trigger(
                Trigger::keyword_action(KeywordActionKind::CommitCrime, PlayerFilter::You),
                vec![Effect::gain_life(1)],
            )
            .build()
    } else {
        c.def.clone()
    };
    g.create_object_from_definition(
        &d,
        A,
        if grave && c.name == "Forsaken Miner" {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        },
    )
}
fn pending(g: &GameState, id: ObjectId) -> usize {
    g.stack
        .iter()
        .filter(|e| e.is_ability && e.object_id == id)
        .count()
}
fn crime(c: &Case, key: &str) {
    let kinds: &[&str] = match key {
        "scope" => &[
            "player",
            "permanent",
            "spell",
            "ability",
            "graveyard",
            "exile",
            "untargeted",
            "activate",
            "trigger",
        ],
        "one" => &["multiple"],
        _ => &["player"],
    };
    for kind in kinds.iter().copied() {
        for p in [A, B] {
            for first in [true, false] {
                if !first && !matches!(key, "order" | "grave") {
                    continue;
                }
                if matches!(key, "order" | "grave") && p == A {
                    continue;
                }
                let mut g = game();
                let body = CardDefinitionBuilder::new(CardId::new(), "Witness")
                    .card_types(vec![Creature])
                    .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Black]))
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .build();
                for owner in [A, B] {
                    for z in [Zone::Battlefield, Zone::Graveyard, Zone::Library] {
                        g.create_object_from_definition(&body, owner, z);
                    }
                }
                let src = g.create_object_from_definition(&body, p, Zone::Battlefield);
                let observer = watch(&mut g, c, key != "grave" || first);
                let mut dm = Pick::default();
                let mut paired = None;
                if key == "order" {
                    let d = CardDefinitionBuilder::new(CardId::new(), "Cast observer")
                        .card_types(vec![Artifact])
                        .with_trigger(
                            Trigger::spell_cast(
                                Some(
                                    ObjectFilter::default()
                                        .targeting_player(PlayerFilter::Opponent),
                                ),
                                PlayerFilter::You,
                            ),
                            vec![Effect::gain_life(1)],
                        )
                        .build();
                    let other = g.create_object_from_definition(&d, A, Zone::Battlefield);
                    dm.top = Some(if first { observer } else { other });
                    paired = Some(other);
                }
                let player = Effect::gain_life_player(
                    0,
                    ChooseSpec::target(ChooseSpec::Player(PlayerFilter::Any)),
                );
                let tap = |id| {
                    Effect::tap(ChooseSpec::target(ChooseSpec::Object(
                        ObjectFilter::specific(id).in_zone(Zone::Battlefield),
                    )))
                };
                let mut wanted = vec![Target::Player(p)];
                let effects = match kind {
                    "multiple" => {
                        wanted.push(Target::Object(src));
                        vec![player, tap(src)]
                    }
                    "permanent" => {
                        wanted = vec![Target::Object(src)];
                        vec![tap(src)]
                    }
                    "untargeted" => {
                        wanted.clear();
                        vec![Effect::tap_all(
                            ObjectFilter::specific(src).in_zone(Zone::Battlefield),
                        )]
                    }
                    "graveyard" | "exile" => {
                        let z = if kind == "exile" {
                            Zone::Exile
                        } else {
                            Zone::Graveyard
                        };
                        let id = g.create_object_from_definition(&body, p, z);
                        wanted = vec![Target::Object(id)];
                        let s = ChooseSpec::target(ChooseSpec::Object(
                            ObjectFilter::specific(id).in_zone(z),
                        ));
                        vec![if kind == "exile" {
                            Effect::move_to_zone(s, Zone::Hand, false)
                        } else {
                            Effect::exile(s)
                        }]
                    }
                    "spell" | "ability" => {
                        let spec = if kind == "spell" {
                            let id = g.create_object_from_definition(
                                &spell(vec![Effect::gain_life(1)]),
                                p,
                                Zone::Stack,
                            );
                            g.push_to_stack(StackEntry::new(id, p));
                            ChooseSpec::spell()
                        } else {
                            g.push_to_stack(StackEntry::ability(
                                src,
                                p,
                                vec![Effect::gain_life(1)],
                            ));
                            ChooseSpec::Object(ObjectFilter::ability())
                        };
                        wanted = vec![Target::Object(g.stack.last().unwrap().target_id())];
                        vec![Effect::counter(ChooseSpec::target(spec))]
                    }
                    _ => vec![player],
                };
                dm.want = wanted.clone();
                let idx = g.stack.len();
                if matches!(kind, "activate" | "trigger") {
                    let mut a = if kind == "activate" {
                        Ability::activated(TotalCost::free(), effects)
                    } else {
                        Ability::triggered(Trigger::becomes_tapped(), effects)
                    };
                    let choices = vec![ChooseSpec::target(ChooseSpec::Player(PlayerFilter::Any))];
                    match &mut a.kind {
                        AbilityKind::Activated(a) => a.choices = choices,
                        AbilityKind::Triggered(a) => a.choices = choices,
                        _ => unreachable!(),
                    }
                    let d = CardDefinitionBuilder::new(CardId::new(), "Target ability")
                        .card_types(vec![Artifact])
                        .with_ability(a)
                        .build();
                    let source = g.create_object_from_definition(&d, A, Zone::Battlefield);
                    if kind == "activate" {
                        perform(
                            &mut g,
                            LegalAction::ActivateAbility {
                                source,
                                ability_index: 0,
                            },
                            &mut dm,
                        )
                    } else {
                        cast(&mut g, A, &spell(vec![tap(source)]), &mut dm);
                        resolve_stack_entry(&mut g).unwrap();
                        drain(&mut g, &mut TriggerQueue::new(), &mut dm);
                    }
                } else {
                    cast(&mut g, A, &spell(effects), &mut dm);
                }
                let id = g.stack[idx].object_id;
                assert_eq!(g.stack[idx].targets, wanted, "{kind} {p:?}");
                let crime = p == B && !matches!(kind, "untargeted" | "exile");
                let count = usize::from(crime && (key != "grave" || first));
                assert_eq!(pending(&g, observer), count, "{kind} {p:?}");
                if let Some(other) = paired {
                    assert_eq!(pending(&g, other), 1);
                    assert_eq!(g.stack.last().unwrap().object_id, dm.top.unwrap());
                    assert_eq!(g.stack.len(), idx + 3);
                }
                if key == "counter" {
                    probe(
                        &mut g,
                        src,
                        Effect::counter(ChooseSpec::SpecificObject(id)),
                        &mut dm,
                    );
                    assert!(!g.stack.iter().any(|e| e.object_id == id));
                }
                if key == "change" {
                    dm.want = vec![Target::Player(if p == A { B } else { A })];
                    probe(
                        &mut g,
                        src,
                        Effect::new(
                            RetargetStackObjectEffect::new(ChooseSpec::SpecificObject(id))
                                .require_change(),
                        ),
                        &mut dm,
                    );
                    assert_eq!(g.stack[idx].targets, dm.want);
                }
                drain(&mut g, &mut TriggerQueue::new(), &mut dm);
                assert_eq!(pending(&g, observer), count);
                probe(
                    &mut g,
                    src,
                    Effect::conditional(
                        Condition::PlayerCommittedCrimeThisTurn {
                            player: PlayerFilter::You,
                        },
                        vec![Effect::gain_life(2)],
                        vec![],
                    ),
                    &mut dm,
                );
                assert_eq!(
                    g.player(A).unwrap().life,
                    20 + 2 * i32::from(crime),
                    "{kind} {p:?}"
                );
            }
        }
    }
}
fn ward_body(g: &mut GameState, ward: bool) -> ObjectId {
    let mut d = CardDefinitionBuilder::new(
        CardId::new(),
        if ward { "Ward target" } else { "Recipient" },
    )
    .card_types(vec![Artifact, Creature])
    .supertypes(vec![Supertype::Legendary])
    .subtypes(vec![
        Subtype::Human,
        Subtype::Frog,
        Subtype::Dragon,
        Subtype::Merfolk,
    ])
    .power_toughness(PowerToughness::fixed(2, 2));
    if ward {
        d = d.with_ability(Ability::static_ability(StaticAbility::ward(
            TotalCost::mana(ManaCost::from_generic(1)),
        )))
    }
    g.create_object_from_definition(&d.build(), B, Zone::Battlefield)
}

fn ward(c: &Case, key: &str) {
    let mut g = game();
    let uncounterable = key == "uncounterable";
    let mut targets = vec![];
    let src = if uncounterable {
        ward_body(&mut g, true)
    } else if c.name == "The Tarrasque" {
        // Its ward and haste only function if it was cast.
        g.turn.active_player = B;
        let pool = &mut g.player_mut(B).unwrap().mana_pool;
        pool.add(ManaSymbol::Green, 3);
        pool.add(ManaSymbol::Colorless, 6);
        let spell = cast(&mut g, B, &c.def, &mut Pick::default());
        let stable = g.object(spell).unwrap().stable_id;
        resolve_stack_entry(&mut g).unwrap();
        g.find_object_by_stable_id(stable).unwrap()
    } else {
        g.create_object_from_definition(&c.def, B, Zone::Battlefield)
    };
    let primary = match key {
        "gear" | "double" => {
            let body = ward_body(&mut g, key == "double");
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(body)));
            body
        }
        "lost" | "grant" => {
            let body = ward_body(&mut g, false);
            if c.name == "Innkeeper's Talent" {
                assert!(g.set_class_level(src, 2));
                g.add_counters(body, CounterType::PlusOnePlusOne, 1);
            }
            body
        }
        "late" => {
            g.tap(src);
            src
        }
        _ => src,
    };
    if c.name == "Neverwinter Hydra" {
        g.add_counters(src, CounterType::PlusOnePlusOne, 2);
    }
    targets.push(Target::Object(primary));
    if matches!(key, "gear" | "grant" | "ward") {
        let other = CardDefinitionBuilder::new(CardId::new(), "Second ward target")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_ability(Ability::static_ability(StaticAbility::ward(
                TotalCost::mana(ManaCost::from_generic(1)),
            )))
            .build();
        targets.push(Target::Object(g.create_object_from_definition(
            &other,
            B,
            Zone::Battlefield,
        )));
    }
    g.refresh_continuous_state().unwrap();
    let mut e = vec![Effect::tap(ChooseSpec::target(ChooseSpec::creature()))];
    if targets.len() == 2 {
        e.push(Effect::untap(ChooseSpec::target(ChooseSpec::creature())));
    }
    e.push(Effect::gain_life(2));
    let d = if uncounterable {
        c.def.clone()
    } else {
        spell(e)
    };
    let id = g.create_object_from_definition(&d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets.clone()));
    let mut q = TriggerQueue::new();
    for t in targets {
        let ev = TriggerEvent::new_with_provenance(
            BecomesTargetedEvent::from_stack_entry(t, &g.stack[0]),
            Default::default(),
        );
        let found = ironsmith::check_triggers(&g, &ev);
        assert_eq!(
            found.len(),
            match key {
                "late" => 0,
                "double" => 2,
                // Other creatures receive Storvald's ward in addition to
                // the second target's own ward. Each instance triggers.
                _ if c.name.starts_with("Storvald,") && t != Target::Object(src) => 2,
                _ => 1,
            },
            "{t:?}"
        );
        for trigger in found {
            q.add(trigger);
        }
    }
    let mut dm = Pick::default();
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
    assert_eq!(g.stack[0].object_id, id);
    if key == "late" {
        g.untap(src);
        drain(&mut g, &mut q, &mut dm);
        assert_eq!(g.stack.len(), 1);
        resolve_stack_entry(&mut g).unwrap();
        assert!(g.is_tapped(src));
        assert_eq!(g.player(A).unwrap().life, 22);
    } else {
        if key == "lost" {
            g.move_object_by_effect(src, Zone::Exile).unwrap();
        }
        assert!(g.stack.len() > 1);
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        if key == "illusion" {
            assert!(!g.battlefield.contains(&src));
            assert!(
                g.player(B)
                    .unwrap()
                    .graveyard
                    .iter()
                    .any(|o| g.object(*o).unwrap().name == c.name)
            );
            assert_eq!(g.stack.last().unwrap().object_id, id);
            resolve_stack_entry(&mut g).unwrap();
            assert_eq!(g.player(A).unwrap().life, 20);
            assert!(g.stack.is_empty());
        } else {
            assert_eq!(g.stack.iter().any(|e| e.object_id == id), uncounterable);
        }
    }
}

fn casts(c: &Case, key: &str) {
    let mut g = game();
    let mut dm = Pick::default();
    let d = spell(vec![Effect::gain_life(0)]);
    if key == "second" {
        // The second-spell trigger draws or connives. Leave cards for it
        // so the next priority check won't eliminate A for drawing from empty.
        for _ in 0..3 {
            g.create_object_from_definition(&d, A, Zone::Library);
        }
        let actor = if c.name.starts_with("Kraum,") { B } else { A };
        for status in ["resolved", "countered", "pending", "late"] {
            let mut trial = g.clone();
            let marker = creature(&mut trial, "Counter source", 2, 2);
            let first = cast(&mut trial, actor, &d, &mut dm);
            match status {
                "resolved" => resolve_stack_entry(&mut trial).unwrap(),
                "countered" => probe(
                    &mut trial,
                    marker,
                    Effect::counter(ChooseSpec::SpecificObject(first)),
                    &mut dm,
                ),
                "late" => {
                    cast(&mut trial, actor, &d, &mut dm);
                }
                _ => {}
            }
            let id = trial.create_object_from_definition(&c.def, A, Zone::Battlefield);
            for n in (if status == "late" { 3 } else { 2 })..=3 {
                let idx = trial.stack.len();
                cast(&mut trial, actor, &d, &mut dm);
                assert_eq!(pending(&trial, id), usize::from(n == 2), "{status}, {n}");
                if n == 2 {
                    assert_eq!(trial.stack[idx + 1].object_id, id);
                    resolve_stack_entry_with(&mut trial, &mut dm)
                        .unwrap()
                        .expect_complete();
                }
            }
        }
    } else {
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if key == "reservoir" {
            cast(&mut g, A, &d, &mut dm);
            cast(&mut g, A, &d, &mut dm);
            assert_eq!(pending(&g, id), 2);
            for expected in [22, 22, 24] {
                resolve_stack_entry(&mut g).unwrap();
                assert_eq!(g.player(A).unwrap().life, expected);
            }
        } else {
            let hybrid = CardDefinitionBuilder::new(CardId::new(), "Artifact enchantment")
                .card_types(vec![Artifact, Enchantment])
                .mana_cost(ManaCost::new())
                .build();
            let p = g.calculated_power(id).unwrap();
            let t = g.calculated_toughness(id).unwrap();
            cast(&mut g, A, &hybrid, &mut dm);
            while g.stack.len() > 1 {
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
            }
            assert_eq!(g.calculated_power(id), Some(p + 1));
            assert_eq!(g.calculated_toughness(id), Some(t + 1));
        }
    }
}

pub(super) fn run(c: &Case) {
    let key = c.scenario.trim_start_matches("shared:");
    match key {
        "scope" | "one" | "change" | "counter" | "order" | "grave" => crime(c, key),
        "ward" | "gear" | "grant" | "double" | "lost" | "late" | "uncounterable" | "illusion" => {
            ward(c, key)
        }
        "second" | "reservoir" | "multi" => casts(c, key),
        _ => panic!("unknown scenario: {key}"),
    }
}
