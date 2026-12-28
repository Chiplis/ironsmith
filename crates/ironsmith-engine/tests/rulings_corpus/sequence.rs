//! Observe the board between instructions and count trigger events at the end.
use super::*;
use Target::Object as O;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, ManaCost, StackEntry, Step, Subtype, Target, TriggerQueue, Until,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, PartitionContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const BF: Zone = Zone::Battlefield;
const C: PlayerId = PlayerId(2);
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Trace {
    bury: usize,
    looks: Vec<(PlayerId, usize)>,
    yes: Vec<PlayerId>,
    offers_before_look: Vec<usize>,
    targets: Vec<Target>,
    limit: Option<usize>,
    expected_top: Option<ObjectId>,
    choice: Option<String>,
}
impl DecisionMaker for Trace {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes.push(c.player);
        c.can_accept
    }
    fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        self.offers_before_look.push(self.yes.len());
        self.looks.push((c.player, c.cards.len()));
        c.cards.iter().take(self.bury).map(|v| v.0).collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(x) = self.expected_top {
            assert_eq!(g.player(A).unwrap().library.last(), Some(&x))
        }
        if let Some(n) = self.limit {
            assert_eq!(c.requirements[0].max_targets, Some(n))
        }
        if self.targets.is_empty() {
            First.decide_targets(g, c)
        } else {
            assert!(
                self.targets
                    .iter()
                    .all(|x| c.requirements.iter().any(|r| r.legal_targets.contains(x)))
            );
            self.targets.clone()
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(n) = &self.choice {
            let x = c
                .candidates
                .iter()
                .find(|x| x.legal && g.object(x.id).is_some_and(|o| o.name == n.as_str()))
                .expect("desired choice");
            return vec![x.id];
        }
        First.decide_objects(g, c)
    }
}
fn named(r: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.turn_number = 2;
    g
}
fn stock(g: &mut GameState, p: PlayerId, n: usize) -> Vec<ObjectId> {
    (0..n)
        .map(|i| {
            g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), format!("Card{i}"))
                    .card_types(vec![CardType::Artifact])
                    .build(),
                p,
                Zone::Library,
            )
        })
        .collect()
}
fn fresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap()
}
fn pop(g: &mut GameState, d: &mut Trace) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
    fresh(g)
}
fn drain(g: &mut GameState, d: &mut Trace) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap()
}
fn perform(g: &mut GameState, e: Effect, d: &mut Trace) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, A, vec![e]));
    pop(g, d)
}
fn spell(g: &mut GameState, c: &Case, m: Option<Vec<usize>>, ts: Vec<Target>) {
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let r = requirements(
        g,
        c.def.spell_effect.as_ref().unwrap(),
        A,
        Some(s),
        m.as_deref(),
    );
    let mut e = StackEntry::new(s, A).with_chosen_modes(m);
    e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e)
}
fn ability(g: &mut GameState, s: ObjectId, activated: bool, n: usize, ts: Vec<Target>) {
    fresh(g);
    let (idx, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if activated => Some((i, a.effects)),
            AbilityKind::Triggered(a) if !activated => Some((i, a.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let r = requirements(g, &p, A, Some(s), None);
    let o = g.object(s).unwrap();
    let mut e = StackEntry::ability(s, A, p)
        .with_ability_index(idx)
        .with_source_info(o.stable_id, o.name.to_string());
    e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e)
}
fn short(c: &Case) {
    for n in 0_usize..=3 {
        let mut g = game();
        stock(&mut g, A, n);
        spell(&mut g, c, None, vec![]);
        pop(&mut g, &mut Trace::default());
        let p = g.player(A).unwrap();
        let ex = usize::from(c.id == 22141 && n == 3);
        assert_eq!(p.hand.len(), n.min(1));
        assert_eq!(p.library.len(), n.saturating_sub(1) - ex);
        assert_eq!(g.objects_in_zone(Zone::Exile).len(), ex)
    }
}
fn wipe(c: &Case) {
    let mut d = Trace::default();
    if c.id == 54205 {
        let mut g = game();
        let x = g.create_object_from_definition(
            &named("grizzly-bears", "Grizzly Bears"),
            A,
            Zone::Graveyard,
        );
        let y = g.create_object_from_definition(
            &named("holy-strength", "Holy Strength"),
            A,
            Zone::Graveyard,
        );
        spell(&mut g, c, Some(vec![0, 1]), vec![O(x), O(y)]);
        pop(&mut g, &mut d);
        assert_eq!(g.battlefield.len(), 2);
        let z = *g
            .battlefield
            .iter()
            .find(|&&i| g.current_is_creature(i))
            .unwrap();
        assert!(
            g.battlefield
                .iter()
                .any(|&i| g.object(i).unwrap().attached_to == Some(AttachmentTarget::Object(z)))
        );
        assert_eq!(g.current_power(z), Some(3));
        return;
    }
    if c.id == 4382 {
        for shields in 1..=2 {
            let mut g = game();
            let x = g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Golem")
                    .card_types(vec![CardType::Artifact, CardType::Creature])
                    .power_toughness(PowerToughness::fixed(4, 4))
                    .mana_cost(ManaCost::from_generic(4))
                    .build(),
                A,
                BF,
            );
            for _ in 0..shields {
                perform(
                    &mut g,
                    Effect::regenerate(ChooseSpec::SpecificObject(x), Until::EndOfTurn),
                    &mut d,
                )
            }
            spell(&mut g, c, Some(vec![0, 3]), vec![]);
            pop(&mut g, &mut d);
            assert_eq!(g.battlefield.contains(&x), shields == 2);
        }
        return;
    }
    unreachable!()
}
fn each(c: &Case) {
    let mut g = three();
    let s = g.create_object_from_definition(&c.def, A, BF);
    let ids = [A, B, C].map(|p| stock(&mut g, p, 4));
    let mut d = Trace {
        bury: 1,
        ..Default::default()
    };
    ability(&mut g, s, c.id == 36251, usize::from(c.id == 36251), vec![]);
    pop(&mut g, &mut d);
    let mut order = vec![(B, 1), (C, 1)];
    if c.id != 36251 {
        order.insert(0, (A, if c.id == 44127 { 2 } else { 1 }))
    } else {
        assert_eq!(g.player(A).unwrap().hand.len(), 2)
    }
    assert_eq!(d.looks, order);
    assert_eq!(
        d.yes,
        if c.id == 19200 {
            vec![A, B, C]
        } else {
            vec![B, C]
        }
    );
    // All players opt in before anyone chooses the cards to move.
    // Myr Custodian first completes its controller's separate scry 2.
    assert_eq!(
        d.offers_before_look,
        match c.id {
            19200 => vec![3, 3, 3],
            44127 => vec![0, 2, 2],
            36251 => vec![2, 2],
            _ => unreachable!(),
        }
    );
    for (p, idx) in [(B, 1), (C, 2)] {
        assert_eq!(g.player(p).unwrap().library.last(), Some(&ids[idx][2]))
    }
}
fn look(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let s = g.create_object_from_definition(&c.def, A, BF);
        let x = creature(&mut g, "First", 1, 1);
        let y = creature(&mut g, "Second", 1, 1);
        let z = creature(&mut g, "Third", 1, 1);
        let mut d = Trace {
            bury: usize::from(alt),
            ..Default::default()
        };
        fresh(&mut g);
        match c.id {
            3729 => {
                let ids = stock(&mut g, A, 3);
                d.expected_top = Some(ids[2 - usize::from(alt)]);
                d.targets = vec![O(x)];
                perform(&mut g, Effect::scry(1), &mut d);
                drain(&mut g, &mut d);
                assert_eq!(g.stack[0].targets, d.targets);
                pop(&mut g, &mut d);
                assert_eq!(g.counter_count(x, PLUS), 1)
            }
            10384 | 20048 | 20194 => {
                let n = if alt { 2 } else { 3 };
                stock(&mut g, A, n);
                let p = g.current_power(s).unwrap();
                if c.id != 10384 {
                    d.limit = Some(n);
                    d.targets = vec![O(x), O(y), O(z)][..n].to_vec()
                }
                perform(&mut g, Effect::scry(3), &mut d);
                assert_eq!(d.looks, vec![(A, n)]);
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1);
                pop(&mut g, &mut d);
                if c.id == 10384 {
                    assert_eq!(g.current_power(s), Some(p + n as i32))
                } else {
                    for (i, obj) in [x, y, z].into_iter().enumerate() {
                        if c.id == 20048 {
                            assert_eq!(g.counter_count(obj, PLUS), u32::from(i < n))
                        } else {
                            assert_eq!(g.is_tapped(obj), i < n)
                        }
                    }
                }
            }
            16727 => {
                stock(&mut g, A, 3);
                if alt {
                    perform(&mut g, Effect::scry(1), &mut d);
                    perform(&mut g, Effect::surveil(1), &mut d)
                }
                ability(&mut g, s, false, 0, vec![O(x)]);
                pop(&mut g, &mut d);
                assert_eq!(g.current_power(x), Some(2));
                assert_eq!(g.counter_count(x, PLUS), u32::from(alt));
            }
            20834 => {
                if alt {
                    g.create_object_from_definition(&c.def, A, BF);
                }
                stock(&mut g, A, 6);
                fresh(&mut g);
                d.bury = 5;
                perform(&mut g, Effect::surveil(1), &mut d);
                let n = if alt { 5 } else { 3 };
                assert_eq!(d.looks, vec![(A, n)]);
                assert_eq!(g.player(A).unwrap().graveyard.len(), n)
            }
            24178 => {
                let ids = stock(&mut g, A, 3);
                let p = g.current_power(s).unwrap();
                d.bury = 1;
                let mut effects = vec![Effect::scry(1), Effect::draw(1)];
                if alt {
                    effects.reverse()
                }
                g.push_to_stack(StackEntry::ability(x, A, effects));
                pop(&mut g, &mut d);
                assert_eq!(
                    g.object(g.player(A).unwrap().hand[0]).unwrap().name,
                    if alt { "Card2" } else { "Card1" }
                );
                assert_eq!(g.current_power(s), Some(p));
                assert_eq!(
                    g.player(A).unwrap().library[0],
                    ids[if alt { 1 } else { 2 }]
                );
                drain(&mut g, &mut d);
                pop(&mut g, &mut d);
                assert_eq!(g.current_power(s), Some(p + 2))
            }
            25630 => {
                let l =
                    g.create_object_from_definition(&named("island", "Island"), A, Zone::Library);
                let k = g.object(l).unwrap().stable_id;
                stock(&mut g, A, 1);
                perform(&mut g, Effect::scry(1), &mut d);
                drain(&mut g, &mut d);
                pop(&mut g, &mut d);
                let obj = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.battlefield.contains(&obj), alt);
                assert_eq!(g.is_tapped(obj), alt)
            }
            50380 => {
                stock(&mut g, A, 3);
                d.bury = 1;
                super::myriad::fund(&mut g, "2");
                perform(
                    &mut g,
                    if alt {
                        Effect::surveil(1)
                    } else {
                        Effect::scry(1)
                    },
                    &mut d,
                );
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
                assert_eq!(g.player(A).unwrap().library.len(), if alt { 2 } else { 3 });
                assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(alt));
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1);
                pop(&mut g, &mut d);
                assert_eq!(g.counter_count(s, PLUS), 1);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                assert_eq!(
                    g.object(g.player(A).unwrap().hand[0]).unwrap().name,
                    "Card1"
                )
            }
            _ => unreachable!(),
        }
    }
}
fn briefing(c: &Case) {
    for old in [false, true] {
        let mut g = game();
        let dfn = named("lightning-bolt", "Lightning Bolt");
        let x = g.create_object_from_definition(
            &dfn,
            A,
            if old { Zone::Graveyard } else { Zone::Library },
        );
        let k = g.object(x).unwrap().stable_id;
        stock(&mut g, A, if old { 2 } else { 1 });
        super::myriad::fund(&mut g, "r");
        let mut d = Trace {
            bury: 2,
            choice: Some("Lightning Bolt".into()),
            ..Default::default()
        };
        let can = |g: &GameState| {
            ironsmith::compute_legal_actions(g,A).unwrap().iter().any(|a|matches!(a,LegalAction::CastSpell{spell_id,..}if g.object(*spell_id).unwrap().stable_id==k))
        };
        assert!(!can(&g));
        spell(&mut g, c, None, vec![]);
        pop(&mut g, &mut d);
        assert_eq!(d.looks, vec![(A, 2)]);
        assert_eq!(
            g.object(g.find_object_by_stable_id(k).unwrap())
                .unwrap()
                .zone,
            Zone::Graveyard
        );
        assert!(can(&g))
    }
}
fn attacking(c: &Case) {
    for split in [true, false] {
        let mut g = three();
        let s = g.create_object_from_definition(&c.def, A, BF);
        stock(&mut g, A, 3);
        let def = CardDefinitionBuilder::new(CardId::new(), "Scout")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Elf])
            .power_toughness(PowerToughness::fixed(1, 1))
            .build();
        let decls = [B, if split { C } else { B }].map(|p| {
            let x = g.create_object_from_definition(&def, A, BF);
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(p),
            }
        });
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.mark_combat_phase_started();
        fresh(&mut g);
        let mut cs = CombatState::default();
        let mut q = TriggerQueue::new();
        ironsmith::apply_attacker_declarations(&mut g, &mut cs, &mut q, &decls).unwrap();
        g.combat = Some(cs);
        let mut d = Trace::default();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut d).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, s);
        pop(&mut g, &mut d);
        assert_eq!(d.looks, vec![(A, 1)])
    }
}
fn actions(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let s = g.create_object_from_definition(&c.def, A, BF);
        let mut d = Trace {
            bury: usize::from(alt),
            ..Default::default()
        };
        let ids = stock(&mut g, A, 4);
        match c.id {
            1596 | 1597 => {
                let x = creature(&mut g, "Target", 2, 4);
                g.tap(s);
                ability(&mut g, s, false, 0, vec![O(x)]);
                if alt {
                    if c.id == 1596 {
                        g.untap(s)
                    } else {
                        g.move_object_by_effect(x, Zone::Exile).unwrap();
                    }
                }
                pop(&mut g, &mut d);
                assert_eq!(d.looks.len(), usize::from(!alt));
                if !alt || c.id == 1596 {
                    assert_eq!(g.damage_on(x), u32::from(!alt))
                }
            }
            16172 => {
                let l = g.create_object_from_definition(
                    &named("island", "Island"),
                    A,
                    if alt { Zone::Library } else { Zone::Graveyard },
                );
                let k = g.object(l).unwrap().stable_id;
                d.bury = 1;
                d.choice = Some("Island".into());
                ability(&mut g, s, false, 0, vec![]);
                assert!(g.stack[0].targets.is_empty());
                pop(&mut g, &mut d);
                let x = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&x) && g.is_tapped(x));
                assert_eq!(d.looks, vec![(A, 1)])
            }
            31655 => {
                ability(&mut g, s, true, 1, vec![]);
                pop(&mut g, &mut d);
                assert_eq!(d.looks, vec![(A, 2)]);
                assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(alt));
                assert_eq!(g.player(A).unwrap().library.len(), 4 - usize::from(alt))
            }
            38764 => {
                let w = g.create_object_from_definition(
                    &named("flamespeaker-adept", "Flamespeaker Adept"),
                    A,
                    BF,
                );
                fresh(&mut g);
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Upkeep);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut d).unwrap();
                assert_eq!(g.stack.len(), 1);
                pop(&mut g, &mut d);
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1);
                assert_eq!(d.looks, vec![(A, 1)]);
                assert_eq!(g.stack[0].object_id, w);
                pop(&mut g, &mut d);
                g.turn.step = Some(Step::Draw);
                perform(&mut g, Effect::draw(1), &mut d);
                assert_eq!(
                    g.object(g.player(A).unwrap().hand[0]).unwrap().name,
                    if alt { "Card2" } else { "Card3" }
                )
            }
            41367 => {
                let p = if alt { 9 } else { 8 };
                let a = creature(&mut g, "Large", p, 10);
                let b = creature(&mut g, "Small", 1, 1);
                ability(&mut g, s, false, 0, vec![]);
                pop(&mut g, &mut d);
                assert_eq!(g.counter_count(a, PLUS), 1);
                assert_eq!(g.counter_count(b, PLUS), 1);
                assert_eq!(g.player(A).unwrap().life, if alt { 30 } else { 20 })
            }
            47032 | 75657 => {
                let x = creature(&mut g, "Carrier", 2, 2);
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                ability(&mut g, x, true, 0, vec![]);
                pop(&mut g, &mut d);
                assert_eq!(d.looks, vec![(A, 1)]);
                if c.id == 47032 {
                    assert_eq!(
                        g.object(g.player(A).unwrap().hand[0]).unwrap().name,
                        if alt { "Card2" } else { "Card3" }
                    )
                } else {
                    assert_eq!(
                        g.player(A).unwrap().library.last(),
                        Some(&ids[3 - usize::from(alt)])
                    )
                }
            }
            72811 => {
                // Valiant needs the event of becoming a target, including
                // the spell's controller and the turn's targeting history.
                let probe = CardDefinitionBuilder::new(CardId::new(), "Targeting spell")
                    .card_types(vec![CardType::Instant])
                    .mana_cost(ManaCost::from_generic(0))
                    .with_spell_effect(vec![Effect::tap(ChooseSpec::target(ChooseSpec::Object(
                        ironsmith::ObjectFilter::creature(),
                    )))])
                    .build();
                let id = g.create_object_from_definition(&probe, A, Zone::Hand);
                let cast = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
                    .unwrap();
                d.targets = vec![O(s)];
                super::myriad::act(&mut g, A, cast, &mut d).unwrap();
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack[1].object_id, s);
                if alt {
                    g.move_object_by_effect(s, Zone::Exile).unwrap();
                }
                pop(&mut g, &mut d);
                assert_eq!(d.looks, vec![(A, 1)]);
                assert_eq!(
                    g.player(A).unwrap().library.last(),
                    Some(&ids[3 - usize::from(alt)])
                )
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "ability" => actions(c),
        "wipe" => wipe(c),
        "look" => look(c),
        "briefing" => briefing(c),
        "attacking" => attacking(c),
        "each" => each(c),
        "short" => short(c),
        _ => unreachable!(),
    }
}
