//! Card-specific rulings from Bane’s Contingency to Battletide Alchemist.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, LegalAction, ObjectKind, StackEntry, StaticAbility, Step, Subtype,
    Target, TriggerEvent, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::BlockerDeclaration,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::TargetsContext,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    object::AttachmentTarget,
};
use ironsmith::{ChooseSpec, Effect, decisions::context::NumberContext};
const BF: Zone = Zone::Battlefield;
fn named(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ',char::from(39)],"-"),"faces":[n]})).remove(0)
}
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
}
fn stage(g: &mut GameState, id: ObjectId, trigger: bool, n: usize, targets: Vec<Target>) {
    let (i, p) = g
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    g.push_to_stack(
        StackEntry::ability(id, A, p)
            .with_ability_index(i)
            .with_targets(targets),
    );
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn test(g: &mut GameState, p: PlayerId, t: CardType) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Control")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(3, 6))
        .build();
    place(g, &d, p, BF)
}
fn attach(g: &mut GameState, x: ObjectId, y: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
    g.refresh_continuous_state().unwrap();
}
fn pend(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn at(g: &mut GameState, s: Step) {
    g.turn.phase = match s {
        Step::End => Phase::Ending,
        Step::Upkeep => Phase::Beginning,
        _ => Phase::Combat,
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let id = place(g, d, p, Zone::Hand);
    let k = g.object(id).unwrap().stable_id;
    let moved = g
        .move_object_with_etb_processing_with_dm(id, BF, &mut First)
        .unwrap();
    assert!(!moved.pending);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn triggers(g: &mut GameState, id: ObjectId, n: usize) {
    let mut q = pend(g);
    q.entries.retain(|t| t.source == id);
    assert_eq!(q.entries.len(), n, "triggers");
    stack(g, q);
}
fn stats(g: &GameState, x: ObjectId, p: i32, t: i32) {
    assert!(g.current_is_creature(x));
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t))
    );
}
fn put(g: &mut GameState, n: &str) -> ObjectId {
    place(g, &named(n), A, BF)
}
fn activate(g: &mut GameState, src: ObjectId, i: usize, x: Option<ObjectId>) {
    stage(
        g,
        src,
        false,
        i,
        x.into_iter().map(Target::Object).collect(),
    );
    solve(g);
}
fn activate_action(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
}
#[derive(Default)]
struct Pick {
    number: u32,
    seen: Vec<usize>,
    sizes: Vec<(PlayerId, usize, usize)>,
    last: bool,
    limit: Option<usize>,
    second: bool,
}
impl DecisionMaker for Pick {
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.number.clamp(c.min, c.max)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.limit != Some(0) && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.number > 0
            && c.options
                .iter()
                .all(|o| o.description.starts_with("Chapter "))
        {
            return vec![self.number as usize - 1];
        }
        if let Some(o) = c.options.iter().find(|o| {
            o.legal
                && o.description.eq_ignore_ascii_case(if self.second {
                    "Island"
                } else {
                    "Mountain"
                })
        }) {
            self.second = true;
            return vec![o.index];
        }
        if self.last && c.max == 1 && c.options.len() > 1 {
            return vec![c.options.iter().rev().find(|o| o.legal).unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        self.seen.push(ids.len());
        self.sizes
            .push((c.player, c.min, c.max.unwrap_or(ids.len())));
        if self.last {
            ids.reverse();
        }
        ids.truncate(
            self.limit
                .unwrap_or(ids.len())
                .max(c.min)
                .min(c.max.unwrap_or(ids.len())),
        );
        ids
    }
}
fn choose(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn valid(g: &GameState) -> bool {
    !validate_stack_entry_targets(g, g.stack.last().unwrap())
        .unwrap()
        .2
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn remove(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("attachments not stable")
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
struct Aim(ObjectId);
impl DecisionMaker for Aim {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let t = Target::Object(self.0);
        assert!(c.requirements.iter().any(|r| r.legal_targets.contains(&t)));
        vec![t]
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.candidates.iter().any(|o| o.id == self.0 && o.legal) {
            vec![self.0]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
fn spell_named(g: &mut GameState, n: &str, t: Vec<Target>) {
    let s = place(g, &named(n), A, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(t));
    solve(g);
}
fn offered(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        place(g, &named("Forest"), p, z);
    }
}
fn direct(g: &mut GameState, s: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    solve(g);
}
fn declare(g: &mut GameState, a: ObjectId) -> (CombatState, TriggerQueue) {
    g.remove_summoning_sickness(a);
    g.mark_combat_phase_started();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    ironsmith::apply_attacker_declarations(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: a,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    (combat, q)
}
fn blocks(g: &mut GameState, a: ObjectId, bs: &[ObjectId]) -> TriggerQueue {
    let (mut combat, mut q) = declare(g, a);
    g.turn.step = Some(Step::DeclareBlockers);
    let ds = bs
        .iter()
        .map(|&b| BlockerDeclaration {
            blocker: b,
            blocking: a,
        })
        .collect::<Vec<_>>();
    ironsmith::apply_blocker_declarations(g, &mut combat, &mut q, &ds, B).unwrap();
    g.combat = Some(combat);
    q
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
const GY: Zone = Zone::Graveyard;
const H: Zone = Zone::Hand;
const L: Zone = Zone::Library;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn die(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, GY).unwrap();
}
fn filtered(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, n: usize) {
    q.entries.retain(|t| t.source == s);
    assert_eq!(q.entries.len(), n);
    stack(g, q);
}
fn sub(g: &mut GameState, t: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .subtypes(vec![t])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    place(g, &d, A, BF)
}
fn hit(g: &mut GameState, s: ObjectId, t: ChooseSpec, n: i32) {
    direct(g, s, Effect::deal_damage(n, t));
}
fn cast(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            5086 => {
                fill(&mut g, A, L, 4);
                let x = place(&mut g, &named("Isamaru, Hound of Konda"), B, BF);
                g.set_as_commander(x, B);
                if alt {
                    g.set_current_controller(x, A).unwrap();
                }
                let bolt = place(&mut g, &named("Lightning Bolt"), B, Zone::Stack);
                g.push_to_stack(StackEntry::new(bolt, B).with_targets(vec![Target::Object(x)]));
                spell(&mut g, c, vec![Target::Object(bolt)]);
                solve(&mut g);
                assert!(g.stack.is_empty());
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(alt));
            }
            5087 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = creature(&mut g, "Fallen", 1, if alt { 3 } else { 1 });
                let y = place(&mut g, &named("Grizzly Bears"), A, H);
                die(&mut g, x);
                triggers(&mut g, s, 1);
                struct Decline(ObjectId);
                impl DecisionMaker for Decline {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.player == A && c.can_accept
                    }
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        c.candidates
                            .iter()
                            .filter(|o| o.id == self.0 && o.legal)
                            .map(|o| o.id)
                            .collect()
                    }
                }
                resolve_stack_entry_with(&mut g, &mut Decline(y))
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.player(A).unwrap().hand.contains(&y), !alt);
            }
            5105 | 5107 | 5120 => {
                let dual = CardDefinitionBuilder::new(CardId::new(), "Dual")
                    .card_types(vec![Artifact, Enchantment])
                    .build();
                let y = test(&mut g, B, Creature);
                g.tap(y);
                let prior = if !alt {
                    Some(place(&mut g, &dual, A, BF))
                } else {
                    None
                };
                if c.id == 5120 {
                    spell(&mut g, c, vec![Target::Object(y)]);
                } else {
                    let id = place(&mut g, &c.def, A, H);
                    fund(&mut g, "4wu");
                    let a = offered(&g, id).unwrap();
                    act(&mut g, A, a, &mut Aim(y)).unwrap();
                    assert_eq!(g.stack.len(), 2);
                }
                if let Some(x) = prior {
                    remove(&mut g, x);
                } else {
                    place(&mut g, &dual, A, BF);
                }
                solve(&mut g);
                if c.id == 5120 {
                    assert_eq!(tokens(&g).len(), usize::from(alt));
                    if alt {
                        assert!(g.current_has_subtype(tokens(&g)[0], Subtype::Samurai));
                    }
                } else {
                    assert_eq!(g.stack.len(), if alt { 3 } else { 1 });
                }
            }
            5112 => {
                let host = place(&mut g, &named("Grizzly Bears"), B, BF);
                let aura = place(&mut g, &named("Wild Growth"), B, BF);
                let land = place(&mut g, &named("Forest"), B, BF);
                assert!(g.set_face_down(aura));
                g.set_manifested(aura);
                let k = g.object(aura).unwrap().stable_id;
                let priest = place(&mut g, &c.def, A, BF);
                stage(&mut g, priest, true, 0, vec![Target::Object(aura)]);
                solve(&mut g);
                assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
                let choice = if alt {
                    let l = place(&mut g, &named("Island"), B, BF);
                    change(&mut g, l, Modification::AddAbility(StaticAbility::shroud()));
                    l
                } else {
                    land
                };
                let mut aim = Aim(choice);
                let s = place(&mut g, &named("Murder"), A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(priest)]));
                resolve_stack_entry_with(&mut g, &mut aim)
                    .unwrap()
                    .expect_complete();
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(
                    g.object(z).unwrap().attached_to,
                    Some(AttachmentTarget::Object(choice))
                );
                assert!(g.battlefield.contains(&host));
            }
            5114 => {
                let player = if alt { B } else { A };
                let x = test(&mut g, player, Creature);
                test(&mut g, A, Artifact);
                g.remove_summoning_sickness(x);
                spell(&mut g, c, vec![Target::Object(x)]);
                solve(&mut g);
                for p in [A, B] {
                    g.turn.priority_player = Some(p);
                    assert_eq!(
                        ironsmith::compute_legal_actions(&g, p).unwrap().iter().any(
                            |a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x)
                        ),
                        p == player
                    );
                }
            }
            5136 => {
                let x = place(&mut g, &c.def, A, H);
                let k = g.object(x).unwrap().stable_id;
                let y = test(&mut g, A, Creature);
                fund(&mut g, "9ggg");
                if alt {
                    g.move_object_by_effect(x, GY).unwrap();
                } else {
                    let a = activate_action(&g, x).unwrap();
                    act(&mut g, A, a, &mut Aim(y)).unwrap();
                    let z = g.find_object_by_stable_id(k).unwrap();
                    assert_eq!(g.object(z).unwrap().zone, GY);
                    g.turn.priority_player = Some(A);
                    assert!(activate_action(&g, z).is_none());
                    assert_eq!(g.counter_count(y, PLUS), 0);
                    solve(&mut g);
                    assert_eq!(g.counter_count(y, PLUS), 2);
                }
                let z = g.find_object_by_stable_id(k).unwrap();
                g.turn.priority_player = Some(A);
                assert!(g.stack.is_empty());
                assert!(
                    activate_action(&g, z).is_some(),
                    "scavenge after reinforce, alt={alt}, mana={:?}",
                    g.player(A).unwrap().mana_pool
                );
            }
            5138 => {
                place(&mut g, &c.def, A, BF);
                let x = place(&mut g, &named("Grizzly Bears"), A, if alt { H } else { BF });
                let k = g.object(x).unwrap().stable_id;
                die(&mut g, x);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert!(offered(&g, y).is_none());
                fund(&mut g, "1g");
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                assert!(offered(&g, y).is_none());
                g.turn.phase = Phase::FirstMain;
                g.turn.step = None;
                assert_eq!(offered(&g, y).is_some(), alt);
            }
            5190 => {
                let baral = place(&mut g, &c.def, A, BF);
                let t = test(&mut g, B, Creature);
                let bolt = place(&mut g, &named("Lightning Bolt"), B, Zone::Stack);
                g.push_to_stack(StackEntry::new(bolt, B).with_targets(vec![Target::Object(t)]));
                if alt {
                    spell_named(&mut g, "Counterspell", vec![Target::Object(bolt)]);
                } else {
                    remove(&mut g, t);
                    solve(&mut g);
                }
                triggers(&mut g, baral, usize::from(alt));
            }
            5195 | 5197 => {
                place(&mut g, &c.def, A, BF);
                if c.id == 5197 {
                    put(&mut g, "Mirror Gallery");
                    place(&mut g, &c.def, A, BF);
                }
                let x = place(&mut g, &named("History of Benalia"), A, H);
                let k = g.object(x).unwrap().stable_id;
                let n = if alt { 3 } else { 2 };
                dm.number = n;
                let result = g
                    .move_object_with_etb_processing_with_dm(x, BF, &mut dm)
                    .unwrap();
                assert!(!result.pending);
                assert!(g.stack.is_empty());
                let s = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.counter_count(s, CounterType::Lore), n);
                triggers(&mut g, s, 1);
            }
            _ => unreachable!(),
        }
    }
}
fn bar(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            5210 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let y = test(&mut g, B, Creature);
                place(
                    &mut g,
                    &named(if alt {
                        "Snow-Covered Mountain"
                    } else {
                        "Mountain"
                    }),
                    B,
                    BF,
                );
                stage(&mut g, s, false, 0, vec![Target::Object(x)]);
                choose(&mut g, &mut dm);
                let (co, _) = declare(&mut g, x);
                g.combat = Some(co);
                assert_eq!(
                    ironsmith::rules::combat::can_block(
                        g.object(x).unwrap(),
                        g.object(y).unwrap(),
                        &g
                    ),
                    !alt
                );
            }
            5215 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = put(&mut g, "Mountain");
                attach(&mut g, s, x);
                let y = place(
                    &mut g,
                    &named(if alt {
                        "Silver Knight"
                    } else {
                        "Grizzly Bears"
                    }),
                    B,
                    BF,
                );
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
                    .unwrap();
                act(&mut g, A, a, &mut Aim(y)).unwrap();
                solve(&mut g);
                assert_eq!(g.damage_on(y), 1);
            }
            5216 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let n = if alt { 3 } else { 1 };
                hit(&mut g, x, ChooseSpec::SpecificObject(s), n);
                triggers(&mut g, s, 1);
                solve(&mut g);
                assert_eq!(g.player(B).unwrap().life, 20 - n);
            }
            5223 => {
                let s = place(&mut g, &c.def, A, BF);
                let n = if alt { 4 } else { 1 };
                fill(&mut g, B, H, n);
                fill(&mut g, B, L, 6);
                hit(&mut g, s, ChooseSpec::SpecificPlayer(B), 2);
                triggers(&mut g, s, 1);
                solve(&mut g);
                let p = g.player(B).unwrap();
                assert_eq!(
                    (p.hand.len(), p.library.len(), p.graveyard.len()),
                    (n, 6 - n, n)
                );
            }
            5240 => {
                let s = place(&mut g, &c.def, A, BF);
                let company = put(&mut g, "Bard's Company");
                place(&mut g, &named("Grizzly Bears"), A, L);
                if alt {
                    place(&mut g, &named("Grizzly Bears"), A, L);
                    direct(&mut g, s, Effect::draw(1));
                }
                stage(&mut g, company, true, 0, vec![]);
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
                assert_eq!(
                    tokens(&g).len(),
                    1,
                    "recruit after discarding a nonland card"
                );
                let x = tokens(&g)[0];
                let mut q = pend(&mut g);
                q.entries.retain(|t| t.source == s);
                assert_eq!(q.entries.len(), usize::from(alt));
                if alt {
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(x)).unwrap();
                    solve(&mut g);
                    assert_eq!(g.counter_count(x, PLUS), 1);
                }
            }
            5246 => {
                let x = place(&mut g, &c.def, A, H);
                let k = g.object(x).unwrap().stable_id;
                fund(&mut g, "2wu");
                g.turn.active_player = B;
                assert!(offered(&g, x).is_none());
                let h = sub(&mut g, Subtype::Human);
                let a = offered(&g, x).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                if alt {
                    die(&mut g, h);
                }
                solve(&mut g);
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
            }
            5257 => {
                let s = place(&mut g, &c.def, A, BF);
                fill(&mut g, A, L, 2);
                fill(&mut g, B, H, if alt { 3 } else { 2 });
                fund(&mut g, "2");
                assert_eq!(activate_action(&g, s).is_some(), !alt);
                if alt {
                    fund(&mut g, "1");
                }
                let a = activate_action(&g, s).unwrap();
                dm.number = if alt { 3 } else { 2 };
                act(&mut g, A, a, &mut dm).unwrap();
                assert!(g.stack.last().unwrap().targets.is_empty());
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            5263 => {
                let s = place(&mut g, &c.def, if alt { B } else { A }, BF);
                if alt {
                    g.set_current_controller(s, A).unwrap();
                }
                for p in [A, B] {
                    place(&mut g, &named("Grizzly Bears"), p, GY);
                }
                die(&mut g, s);
                triggers(&mut g, s, 1);
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().library.len(), 1);
                assert!(g.player(B).unwrap().library.is_empty());
            }
            5290 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                if alt {
                    g.tap(x);
                }
                fund(&mut g, "3");
                let a = activate_action(&g, s).unwrap();
                act(&mut g, A, a, &mut Aim(x)).unwrap();
                assert!(valid(&g));
            }
            5291 => {
                let x = put(&mut g, "Forest");
                if alt {
                    place(&mut g, &c.def, A, BF);
                }
                direct(&mut g, x, Effect::create_tokens(c.def.clone(), 1));
                let q = pend(&mut g);
                assert_eq!(q.entries.len(), 1 + usize::from(alt));
                sba(&mut g);
                stack(&mut g, q);
                while !g.stack.is_empty() {
                    solve(&mut g);
                }
                assert_eq!(
                    tokens(&g)
                        .iter()
                        .filter(|&&z| g.current_has_subtype(z, Subtype::Vampire)
                            && g.current_has_subtype(z, Subtype::Rogue))
                        .count(),
                    1 + usize::from(alt)
                );
            }
            5307 => {
                let x = test(&mut g, A, Creature);
                let bs: Vec<_> = (0..if alt { 2 } else { 1 })
                    .map(|_| test(&mut g, B, Creature))
                    .collect();
                spell(&mut g, c, vec![Target::Object(x)]);
                solve(&mut g);
                assert!(g.object_has_ability(x, &StaticAbility::trample()));
                let mut q = blocks(&mut g, x, &bs);
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert_eq!(
                    q.entries.len(),
                    1,
                    "blocked attacker should trigger delayed pump"
                );
                stack(&mut g, q);
                solve(&mut g);
                let n = bs.len() as i32;
                stats(&g, x, 3 + n, 6 + n);
                assert!(g.object_has_ability(x, &StaticAbility::trample()));
                ironsmith::turn::execute_cleanup_step(&mut g);
                stats(&g, x, 3, 6);
                assert!(!g.object_has_ability(x, &StaticAbility::trample()));
            }
            5309 => {
                for phase in 0..3 {
                    let mut g = game();
                    place(&mut g, &c.def, A, BF);
                    let add =
                        |g: &mut GameState| place(g, &named("Forest"), A, if alt { H } else { BF });
                    if phase == 0 {
                        add(&mut g);
                    }
                    at(&mut g, Step::Upkeep);
                    assert_eq!(g.stack.len(), usize::from(phase != 0));
                    if phase != 0 {
                        let x = add(&mut g);
                        if phase == 2 {
                            remove(&mut g, x);
                        }
                        solve(&mut g);
                        assert_eq!(g.player(B).unwrap().has_lost, phase == 2);
                    }
                }
            }
            5311 => {
                let id = place(&mut g, &c.def, A, H);
                dm.last = true;
                assert!(
                    !g.move_object_with_etb_processing_with_dm(id, BF, &mut dm)
                        .unwrap()
                        .pending
                );
                let x = test(&mut g, if alt { A } else { B }, Creature);
                let y = test(&mut g, B, Creature);
                die(&mut g, x);
                at(&mut g, Step::End);
                assert_eq!(g.stack.len(), usize::from(alt));
                if alt {
                    solve(&mut g);
                    assert!(!g.battlefield.contains(&y));
                }
            }
            _ => unreachable!(),
        }
    }
}
fn permanent(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            5314 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let a = put(&mut g, "Bonesplitter");
                if alt {
                    attach(&mut g, a, x);
                }
                let (co, q) = declare(&mut g, s);
                g.combat = Some(co);
                filtered(&mut g, q, s, 1);
                if alt {
                    remove(&mut g, a);
                } else {
                    attach(&mut g, a, x);
                }
                solve(&mut g);
                assert_eq!(g.player(B).unwrap().life, if alt { 20 } else { 19 });
            }
            5315 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = sub(&mut g, Subtype::Rebel);
                let a = put(&mut g, "Bonesplitter");
                if alt {
                    change(&mut g, a, Modification::AddCardTypes(vec![Creature]));
                    // Keep the animated Equipment alive through state-based
                    // actions so that only attachment legality differs.
                    change(&mut g, a, Modification::SetPowerToughness {
                        power: 2.into(),
                        toughness: 2.into(),
                        sublayer: ironsmith::continuous::PtSublayer::Setting,
                    });
                    assert_eq!(g.current_toughness(a), Some(2));
                }
                struct Both(Vec<Target>);
                impl DecisionMaker for Both {
                    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                        self.0.clone()
                    }
                }
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                q.entries.retain(|e| e.source == s);
                assert_eq!(q.entries.len(), 1, "combat trigger");
                let ts = vec![Target::Object(a), Target::Object(x)];
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Both(ts.clone())).unwrap();
                assert_eq!(
                    g.stack.last().expect("legal Rebel and equipment").targets,
                    ts
                );
                solve(&mut g);
                assert_eq!(
                    g.object(a).unwrap().attached_to,
                    (!alt).then_some(AttachmentTarget::Object(x))
                );
            }
            5328 | 5331 => {
                fill(&mut g, A, L, 3);
                let x = put(&mut g, "Grizzly Bears");
                let y = g.move_object_by_effect(x, H).unwrap();
                if alt {
                    die(&mut g, y);
                }
                place(&mut g, &c.def, A, BF);
                at(&mut g, Step::End);
                assert_eq!(g.stack.len(), 1);
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().library.len(), 2);
            }
            5350 => {
                if alt {
                    g.record_completed_dungeon(A, "Lost Mine of Phandelver");
                }
                let x = place(&mut g, &named("Grizzly Bears"), A, GY);
                let s = place(&mut g, &c.def, A, BF);
                let (co, mut q) = declare(&mut g, s);
                g.combat = Some(co);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(x)).unwrap();
                if !g.stack.is_empty() {
                    solve(&mut g);
                }
                assert_eq!(g.player(A).unwrap().graveyard.is_empty(), alt);
            }
            5360 | 5361 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let a = put(&mut g, "Pacifism");
                attach(&mut g, a, x);
                if alt {
                    let z = put(&mut g, "Seal of Fire");
                    activate(&mut g, z, 0, Some(s));
                    assert_eq!(g.damage_on(s), 2);
                } else {
                    let z = place(&mut g, &named("Pacifism"), A, Zone::Stack);
                    g.push_to_stack(StackEntry::new(z, A).with_targets(vec![Target::Object(s)]));
                    assert!(!valid(&g));
                    solve(&mut g);
                }
                direct(
                    &mut g,
                    x,
                    Effect::attach_objects(
                        ChooseSpec::SpecificObject(a),
                        ChooseSpec::SpecificObject(s),
                    ),
                );
                assert_eq!(
                    g.object(a).unwrap().attached_to,
                    Some(AttachmentTarget::Object(s))
                );
            }
            5363 => {
                let x = test(&mut g, A, Creature);
                if alt {
                    for _ in 0..3 {
                        test(&mut g, B, Creature);
                    }
                }
                spell(&mut g, c, vec![]);
                solve(&mut g);
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.battlefield.len(), usize::from(alt));
            }
            5369 => {
                let x = test(&mut g, B, Creature);
                let y = test(&mut g, B, Creature);
                sub(&mut g, Subtype::Bird);
                if alt {
                    sub(&mut g, Subtype::Bird);
                }
                let s = enter(&mut g, &c.def, A);
                assert_eq!(g.current_power(s), Some(4));
                triggers(&mut g, s, 1);
                assert_eq!(g.stack.last().unwrap().targets.len(), 1);
                solve(&mut g);
                let mut damage = [g.damage_on(x), g.damage_on(y)];
                damage.sort();
                assert_eq!(damage, [0, if alt { 4 } else { 2 }]);
            }
            _ => unreachable!(),
        }
    }
}
fn combat(c: &Case) {
    for alt in [false, true] {
        let mut g = if c.id == 5462 { three() } else { game() };
        let s = place(&mut g, &c.def, A, BF);
        let mut dm = Pick::default();
        match c.id {
            5462 | 5470 => {
                activate(&mut g, s, 1, None);
                let x = test(&mut g, A, Creature);
                if alt && c.id == 5470 {
                    g.add_counters(x, PLUS, 2).unwrap();
                }
                let (co, q) = declare(&mut g, x);
                g.combat = Some(co);
                stack(&mut g, q);
                dm.last = alt;
                choose(&mut g, &mut dm);
                assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
                if c.id == 5470 {
                    assert_eq!(g.counter_count(x, PLUS), if alt { 3 } else { 1 });
                } else {
                    let y = tokens(&g)[0];
                    let t = g
                        .combat
                        .as_ref()
                        .unwrap()
                        .attackers
                        .iter()
                        .find(|a| a.creature == y)
                        .unwrap();
                    assert_eq!(
                        t.target,
                        AttackTarget::Player(if alt { PlayerId(2) } else { B })
                    );
                }
            }
            5469 => {
                let x = test(&mut g, A, Creature);
                g.add_counters(x, PLUS, if alt { 4 } else { 1 }).unwrap();
                die(&mut g, x);
                triggers(&mut g, s, 1);
                solve(&mut g);
                assert_eq!(tokens(&g).len(), 1);
                assert!(g.current_has_subtype(tokens(&g)[0], Subtype::Knight));
            }
            5522 | 5523 => {
                let ev = TriggerEvent::new_with_provenance(
                    DamageEvent::with_cause(
                        s,
                        DamageTarget::Player(B),
                        2,
                        true,
                        EventCause::combat_damage(s),
                    ),
                    Default::default(),
                );
                let mut q = TriggerQueue::new();
                q.entries.extend(ironsmith::check_triggers(&g, &ev));
                filtered(&mut g, q, s, 1);
                fill(&mut g, A, L, 3);
                place(&mut g, &named("Forest"), B, BF);
                if alt {
                    fill(&mut g, B, H, 2);
                    g.player_mut(B).unwrap().life = 22;
                }
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(alt));
                assert_eq!(g.player(A).unwrap().life, if alt { 23 } else { 20 });
                assert_eq!(tokens(&g).len(), 1);
                assert!(g.current_has_subtype(tokens(&g)[0], Subtype::Treasure));
            }
            5538 => {
                fill(&mut g, A, L, 2);
                g.turn.active_player = B;
                g.turn.priority_player = Some(B);
                let id = place(&mut g, &named("Giant Growth"), B, H);
                g.player_mut(B)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Green, 1);
                let a = ironsmith::compute_legal_actions(&g, B)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
                    .unwrap();
                act(&mut g, B, a, &mut Aim(s)).unwrap();
                assert_eq!(g.stack.len(), 2);
                assert!(g.player(A).unwrap().hand.is_empty());
                if !alt {
                    dm.limit = Some(0);
                }
                choose(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(alt));
            }
            _ => unreachable!(),
        }
    }
}
fn chapter(g: &mut GameState, s: ObjectId) {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::add_lore_counters_and_check_chapters(g, s, 1, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    filtered(g, q, s, 1);
}
fn final_cases(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        if c.id == 5615 {
            let s = enter(&mut g, &c.def, A);
            triggers(&mut g, s, 1);
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(s)]);
            let p = g.current_power(s).unwrap();
            if alt {
                dm.limit = Some(0);
            }
            choose(&mut g, &mut dm);
            assert_eq!(g.current_power(s), Some(p + 2));
            continue;
        }
        let s = place(&mut g, &c.def, A, BF);
        match c.id {
            5567 | 5570 | 5576 | 5577 => {
                for _ in 0..2 {
                    chapter(&mut g, s);
                    solve(&mut g);
                }
                let t = tokens(&g);
                assert_eq!(t.len(), 2);
                assert_ne!(g.object(t[0]).unwrap().name, g.object(t[1]).unwrap().name);
                let x = t[usize::from(alt)];
                g.tap(x);
                g.add_counters(x, PLUS, 2).unwrap();
                chapter(&mut g, s);
                assert!(g.stack.last().unwrap().targets.is_empty());
                direct(
                    &mut g,
                    s,
                    Effect::create_tokens(named("Elvish Visionary"), 1),
                );
                let before = tokens(&g);
                assert_eq!(before.len(), 3);
                g.take_pending_trigger_events();
                choose(&mut g, &mut dm);
                let new: Vec<_> = tokens(&g)
                    .into_iter()
                    .filter(|id| !before.contains(id))
                    .collect();
                assert_eq!(new.len(), 3);
                for &z in &new {
                    assert!(!g.is_tapped(z));
                    assert_eq!(g.counter_count(z, PLUS), 0);
                    stats(&g, z, 1, 1);
                }
                let y = *new
                    .iter()
                    .find(|&&v| g.object(v).unwrap().name == "Elvish Visionary")
                    .unwrap();
                fill(&mut g, A, L, 2);
                triggers(&mut g, y, 1);
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            5585 => {
                g.add_counters(s, CounterType::Lore, 2).unwrap();
                g.take_pending_trigger_events();
                chapter(&mut g, s);
                solve(&mut g);
                if alt {
                    die(&mut g, s);
                }
                fill(&mut g, A, L, 6);
                for n in 1..=2 {
                    g.turn.priority_player = Some(A);
                    let x = place(&mut g, &named("Serra Angel"), A, H);
                    fund(&mut g, "3ww");
                    let a = offered(&g, x).unwrap();
                    act(&mut g, A, a, &mut First).unwrap();
                    assert_eq!(g.stack.len(), 2);
                    solve(&mut g);
                    assert_eq!(g.player(A).unwrap().hand.len(), n);
                    solve(&mut g);
                }
            }
            5595 => {
                let x = if alt { test(&mut g, A, Creature) } else { s };
                let p = g.current_power(x).unwrap();
                for i in 1..=2 {
                    g.mark_combat_phase_started();
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(Step::BeginCombat);
                    let mut q = TriggerQueue::new();
                    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(x)).unwrap();
                    choose(&mut g, &mut dm);
                    assert_eq!(g.current_power(x), Some(p + 2 * i));
                    g.turn.phase = Phase::NextMain;
                    g.turn.step = None;
                }
            }
            5600 => {
                let x = test(&mut g, A, Creature);
                let y = sub(&mut g, Subtype::Cleric);
                stage(&mut g, s, false, 0, vec![Target::Object(x)]);
                if alt {
                    die(&mut g, y);
                }
                solve(&mut g);
                if !alt {
                    die(&mut g, y);
                } else {
                    sub(&mut g, Subtype::Cleric);
                }
                hit(&mut g, s, ChooseSpec::SpecificObject(x), 4);
                assert_eq!(g.damage_on(x), if alt { 3 } else { 2 });
            }
            5627 => {
                let x = put(&mut g, "Vampire Nighthawk");
                if alt {
                    place(&mut g, &c.def, A, BF);
                }
                let (co, q) = declare(&mut g, x);
                g.combat = Some(co.clone());
                stack(&mut g, q);
                while !g.stack.is_empty() {
                    solve(&mut g);
                }
                let n = if alt { 4 } else { 3 };
                assert_eq!(g.current_power(x), Some(n));
                ironsmith::game_loop::execute_combat_damage_step(&mut g, &co, false);
                assert_eq!(
                    (g.player(A).unwrap().life, g.player(B).unwrap().life),
                    (20 + n, 20 - n)
                );
            }
            5629 => {
                let x = put(&mut g, "Prodigal Sorcerer");
                let observer = put(&mut g, "Archmage Emeritus");
                attach(&mut g, s, x);
                let y = test(&mut g, B, Creature);
                if alt {
                    fund(&mut g, "1");
                }
                let a = activate_action(&g, x).unwrap();
                act(&mut g, A, a, &mut Aim(y)).unwrap();
                assert_eq!(g.stack.len(), 2);
                choose(&mut g, &mut dm);
                assert_eq!(g.stack.len(), 1 + usize::from(alt));
                triggers(&mut g, observer, 0);
            }
            5633 => {
                struct Alternate(bool);
                impl DecisionMaker for Alternate {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        self.0 = !self.0;
                        self.0 && c.can_accept
                    }
                }
                let x = place(&mut g, &named("Flame Rift"), A, Zone::Stack);
                g.push_to_stack(StackEntry::new(x, A));
                resolve_stack_entry_with(&mut g, &mut Alternate(alt))
                    .unwrap()
                    .expect_complete();
                let mut totals = [g.player(A).unwrap().life, g.player(B).unwrap().life];
                totals.sort();
                assert_eq!(totals, [16, 17]);
            }
            5634 | 5635 => {
                let x = test(&mut g, A, Creature);
                for i in 0..2 {
                    if i == 1 && alt {
                        sub(&mut g, Subtype::Cleric);
                    }
                    g.push_to_stack(StackEntry::ability(
                        x,
                        A,
                        vec![Effect::deal_damage(3, ChooseSpec::SpecificPlayer(B))],
                    ));
                    choose(&mut g, &mut dm);
                    assert_eq!(
                        g.player(B).unwrap().life,
                        if i == 0 {
                            18
                        } else if alt {
                            17
                        } else {
                            16
                        }
                    );
                }
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "cast" => cast(c),
        "bar" => bar(c),
        "permanent" => permanent(c),
        "combat" => combat(c),
        "final" => final_cases(c),
        _ => unreachable!(),
    }
}
