//! Test timing, control, copying, cycling and turn boundaries from Soulflayer onward.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library as Lib};
use ironsmith::ObjectFilter;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, ChooseSpec, ColorSet, CombatState,
    DecisionMaker, Effect, LegalAction, ManaCost, StackEntry, StaticAbility as SA, Step, Subtype,
    Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        apply_attacker_declarations_with_dm, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
fn named(name: &str) -> CardDefinition {
    let route = name.to_ascii_lowercase().replace(",", "").replace(' ', "-");
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn unit() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build()
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    place(g, p, &unit())
}
fn pw(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(8)
        .build();
    let x = place(g, p, &d);
    g.add_counters(x, CounterType::Loyalty, 8).unwrap();
    x
}
fn entry(g: &GameState, s: ObjectId, activated: bool, n: usize, ts: Vec<Target>) -> StackEntry {
    let (i, es) = g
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
        .expect("printed ability");
    let obj = g.object(s).unwrap();
    StackEntry::ability(s, g.current_controller(s).unwrap(), es)
        .with_ability_index(i)
        .with_source_info(obj.stable_id, obj.name.to_string())
        .with_targets(ts)
}
fn stage(g: &mut GameState, s: ObjectId, act: bool, n: usize, ts: Vec<Target>) {
    let e = entry(g, s, act, n, ts);
    g.push_to_stack(e);
    resolve(g, true);
}
fn attack(g: &mut GameState, pairs: &[(ObjectId, At)]) -> Result<TriggerQueue, String> {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.refresh_continuous_state().unwrap();
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = pairs
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut co, &mut q, &ds, &mut Pick::default())
        .map_err(|e| format!("{e:?}"))?;
    g.combat = Some(co);
    g.refresh_continuous_state().unwrap();
    Ok(q)
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn card(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&unit(), p, z)
}
fn typed(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    let mut d = unit();
    d.card.subtypes = vec![t].into();
    place(g, p, &d)
}
fn resource(g: &mut GameState, p: PlayerId, z: Zone, n: u32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Resource")
        .card_types(vec![CardType::Artifact])
        .mana_cost(ManaCost::from_generic(n))
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn step(g: &mut GameState, p: PlayerId, t: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = if t == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(t);
    refresh(g);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn pop(g: &mut GameState, d: &mut Pick) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
    refresh(g)
}
fn resolve(g: &mut GameState, yes: bool) {
    pop(
        g,
        &mut Pick {
            skip: !yes,
            ..Default::default()
        },
    )
}
fn watch(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, n: usize, d: &mut Pick) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap();
}
fn check(g: &mut GameState, q: TriggerQueue, s: ObjectId, n: usize) {
    watch(g, q, s, n, &mut Pick::default());
}
fn cast(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A).with_targets(ts));
}
fn enter(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Hand);
    let key = g.object(id).unwrap().stable_id;
    let r = g.move_object_with_etb_processing(id, BF).unwrap();
    assert!(!r.pending && r.programs.is_empty());
    refresh(g);
    g.find_object_by_stable_id(key).unwrap()
}
fn multi() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.turn_number = 3;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    refresh(g)
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn fill(g: &mut GameState, n: usize) {
    for _ in 0..n {
        card(g, A, Lib);
    }
}
fn at(g: &GameState, p: PlayerId, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| match a {
            LegalAction::ActivateAbility { source, .. } => *source == x,
            LegalAction::CastSpell { spell_id, .. } => *spell_id == x,
            _ => false,
        })
}
fn play(g: &mut GameState, p: PlayerId, x: ObjectId, d: &mut Pick) {
    g.turn.priority_player = Some(p);
    refresh(g);
    let a = at(g, p, x).expect("legal action");
    act(g, p, a, d).unwrap();
    assert!(!g.stack.is_empty());
}
fn announce(g: &mut GameState, d: &CardDefinition, mana: &str, dm: &mut Pick) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Hand);
    fund(g, mana);
    play(g, A, x, dm);
    g.stack[0].object_id
}
fn extra(g: &mut GameState, x: ObjectId, e: Effect) {
    let p = g.current_controller(x).unwrap();
    g.push_to_stack(StackEntry::ability(x, p, vec![e]));
    resolve(g, true)
}
fn hit(g: &mut GameState, x: ObjectId, p: PlayerId, n: i32) {
    extra(g, x, Effect::deal_damage(n, ChooseSpec::SpecificPlayer(p)))
}
fn kill(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, GY).unwrap();
    refresh(g)
}
fn count(g: &GameState, p: PlayerId, t: Subtype) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.current_controller(x) == Some(p) && g.current_has_subtype(x, t))
        .count()
}
fn record(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> TriggerQueue {
    let x = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, p));
    let ev = ironsmith::TriggerEvent::new_with_provenance(
        ironsmith::events::SpellCastEvent::from_completed_cast(x, p, Hand, g),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(ironsmith::check_triggers(g, &ev));
    q
}
fn deal(g: &mut GameState) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let ev = ironsmith::execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
use ironsmith::decisions::context::{PartitionContext, TextInputContext, ViewCardsContext};
#[derive(Default)]
struct Pick {
    ts: Vec<Target>,
    skip: bool,
    x: u32,
    select: Option<ObjectId>,
    seat: Vec<PlayerId>,
    decisions: Vec<PlayerId>,
    yes: Vec<bool>,
    forbid: Option<Target>,
    seen: Vec<Vec<ObjectId>>,
    name: Option<String>,
    named: bool,
    hidden: Option<ObjectId>,
    side: Option<usize>,
}
impl Pick {
    fn aim(t: Target) -> Self {
        Self {
            ts: vec![t],
            ..Default::default()
        }
    }
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.decisions.push(c.player);
        assert!(self.decisions.len() < 24);
        if c.can_accept && !self.yes.is_empty() {
            return self.yes.remove(0);
        }
        !self.skip && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.decisions.push(c.player);
        assert!(self.decisions.len() < 24);
        if let Some(x) = self.select {
            if c.candidates.iter().any(|o| o.legal && o.id == x) {
                self.select = None;
                return vec![x];
            }
        }
        if self.skip {
            return c
                .candidates
                .iter()
                .filter(|o| o.legal)
                .take(c.min)
                .map(|o| o.id)
                .collect();
        }
        First.decide_objects(g, c)
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(id) = self.select
            && let Some(opt) = c
                .options
                .iter()
                .find(|o| o.legal && o.object_id == Some(id))
        {
            return vec![opt.index];
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.to_lowercase().contains("entwine"))
        {
            return vec![o.index];
        }
        if c.max == 2 && c.options.len() == 2 && c.description.to_lowercase().contains("mode") {
            return vec![0, 1];
        }
        if let Some(&p) = self.seat.first() {
            if !c.player_choices.is_empty() {
                let count = c.max.min(self.seat.len());
                return self
                    .seat
                    .drain(..count)
                    .map(|y| c.player_choices.iter().position(|&x| x == y).unwrap())
                    .collect();
            }
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == g.player(p).unwrap().name.to_string())
            {
                self.seat.remove(0);
                return vec![o.index];
            }
        }
        if let Some(i) = self.side {
            if c.options.len() == 2
                && c.options
                    .iter()
                    .any(|o| o.description.contains("Wear") || o.description.contains("Tear"))
            {
                self.side = None;
                return vec![c.options[i].index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = &self.forbid {
            assert!(
                !c.requirements.iter().any(|r| r.legal_targets.contains(t)),
                "illegal alternative offered"
            )
        }
        if self.ts.is_empty() {
            return First.decide_targets(g, c);
        }
        c.requirements
            .iter()
            .map(|r| {
                let t = self.ts.remove(0);
                assert!(
                    r.legal_targets.contains(&t),
                    "required target {t:?} missing"
                );
                t
            })
            .collect()
    }
    fn decide_text(&mut self, _: &GameState, c: &TextInputContext) -> String {
        assert_eq!(c.player, B);
        assert!(self.select.is_none(), "name chosen before card");
        self.named = true;
        self.name.clone().unwrap_or_else(|| "Forest".into())
    }
    fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        self.seen.push(c.cards.iter().map(|v| v.0).collect());
        vec![]
    }
    fn view_cards(&mut self, _: &GameState, _: PlayerId, ids: &[ObjectId], ctx: &ViewCardsContext) {
        if ctx.public
            && let Some(x) = self.hidden
        {
            assert!(!ids.contains(&x), "chosen card was prematurely revealed");
        }
    }
}
fn real(g: &mut GameState, c: &Case) -> ObjectId {
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    place(g, A, &c.def)
}
fn exile(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Exile).unwrap();
    refresh(g)
}
fn untap(g: &mut GameState, p: PlayerId) {
    g.turn.turn_number += 1;
    g.turn.active_player = p;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Untap);
    ironsmith::turn::execute_untap_step(g);
    refresh(g);
}
fn cleanup(g: &mut GameState) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::Cleanup);
    ironsmith::turn::execute_cleanup_step(g);
    refresh(g)
}
fn controller(g: &mut GameState, x: ObjectId, p: PlayerId) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            id,
            p,
            EffectTarget::Specific(x),
            Modification::ChangeController(p),
        )
        .until(Until::EndOfTurn),
    );
    refresh(g);
    assert_eq!(g.current_controller(x), Some(p))
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    refresh(g)
}
fn attack_one(g: &mut GameState, x: ObjectId) -> TriggerQueue {
    attack(g, &[(x, At::Player(B))]).unwrap()
}
fn spell(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, p));
    x
}
fn hits(q: &TriggerQueue, s: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == s).count()
}
fn sound(c: &Case) {
    for flag in [false, true] {
        let mut g = multi();
        match c.id {
            61058 => {
                let white = ColorSet::WHITE;
                let d = CardDefinitionBuilder::new(CardId::new(), "Guard")
                    .card_types(vec![CardType::Creature])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .flying()
                    .with_ability(ironsmith::Ability::static_ability(SA::hexproof_from(
                        ObjectFilter::default().with_colors(white),
                    )))
                    .build();
                g.create_object_from_definition(&d, A, if flag { GY } else { Exile });
                for _ in 0..if flag { 3 } else { 4 } {
                    card(&mut g, A, GY);
                }
                let s = announce(&mut g, &c.def, "bb", &mut Pick::default());
                let key = g.object(s).unwrap().stable_id;
                assert!(g.player(A).unwrap().graveyard.is_empty());
                resolve(&mut g, true);
                let t = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(g.object_has_ability(t, &SA::flying()), flag);
                let abilities = g.current_abilities(t).unwrap();
                assert_eq!(abilities.iter().any(|a|matches!(&a.kind,AbilityKind::Static(st)if st.hexproof_from_filter().is_some_and(|f|f.colors==Some(white)))),flag);
                assert!(!g.object_has_ability(t, &SA::hexproof()));
            }
            61062 => {
                let s = real(&mut g, c);
                let x = body(&mut g, A);
                let y = g.move_object_by_effect(x, Exile).unwrap();
                if flag {
                    g.move_object_by_effect(y, Zone::Command).unwrap();
                }
                let q = drain(&mut g);
                check(&mut g, q, s, 1);
                resolve(&mut g, true);
                assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), 1);
            }
            61094 | 61105 => {
                let s = real(&mut g, c);
                assert!(g.transform_permanent(s).unwrap());
                refresh(&mut g);
                let n = if c.id == 61105 && !flag {
                    0
                } else if flag {
                    1
                } else {
                    2
                };
                let mut d = Pick {
                    x: n,
                    ..Default::default()
                };
                announce(
                    &mut g,
                    &named("Stonecoil Serpent"),
                    if n == 0 {
                        ""
                    } else if n == 1 {
                        "1"
                    } else {
                        "2"
                    },
                    &mut d,
                );
                assert_eq!(g.stack[0].x_value.unwrap_or(0), n);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, true);
                let expected = if n % 2 == 0 { "Laserbeak" } else { "Ravage" };
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&x| g.object(x).unwrap().name == expected)
                        .count(),
                    1
                );
            }
            61099 => {
                let s = real(&mut g, c);
                let x = g.create_token_object_from_definition(&unit(), A, BF);
                g.remove_summoning_sickness(x);
                let a = g.create_object_from_definition(&named("Divination"), B, GY);
                let b = g.create_object_from_definition(&named("Opt"), B, GY);
                if flag {
                    body(&mut g, A);
                }
                attack_one(&mut g, x);
                let q = deal(&mut g);
                assert_eq!(life(&g, B), 17);
                watch(
                    &mut g,
                    q,
                    s,
                    1,
                    &mut Pick {
                        forbid: Some(O(b)),
                        ..Pick::aim(O(a))
                    },
                );
                assert_eq!(g.stack[0].targets, [O(a)]);
                resolve(&mut g, false);
                assert!(g.player(B).unwrap().graveyard.contains(&b));
                assert_eq!(g.exile.len(), 1);
            }
            61128 => {
                let s = real(&mut g, c);
                let x = body(&mut g, A);
                let a = g.create_object_from_definition(&named("Holy Strength"), A, Lib);
                let k = g.object(a).unwrap().stable_id;
                let mut q = attack_one(&mut g, x);
                q.entries.retain(|e| e.source == s);
                assert_eq!(q.entries.len(), 2);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                if !flag {
                    kill(&mut g, x);
                }
                for _ in 0..2 {
                    pop(
                        &mut g,
                        &mut Pick {
                            select: Some(a),
                            ..Default::default()
                        },
                    );
                }
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.battlefield.contains(&y), flag);
                assert_eq!(g.player(A).unwrap().library.contains(&y), !flag);
            }
            61131..=61134 => {
                let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let key = g.object(id).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(id, A));
                let pair = if c.id == 61134 && flag {
                    vec![A, B]
                } else {
                    vec![B, C]
                };
                let mut d = Pick {
                    seat: pair.clone(),
                    ..Default::default()
                };
                pop(&mut g, &mut d);
                let s = g.find_object_by_stable_id(key).unwrap();
                let chosen = g.chosen_players(s);
                assert_eq!(chosen.len(), 2);
                assert!(pair.iter().all(|p| chosen.contains(p)));
                let x = body(&mut g, B);

                if c.id == 61132 && flag {
                    g.write_life_total(A, 4);
                }
                if matches!(c.id, 61131 | 61132) {
                    cast(
                        &mut g,
                        &named(if c.id == 61131 {
                            "Inferno"
                        } else {
                            "Flame Rift"
                        }),
                        vec![],
                    );
                    if c.id == 61131 && !flag {
                        change(&mut g, s, Modification::AddAbility(SA::indestructible()));
                    }
                    resolve(&mut g, true);
                    let mut q = drain(&mut g);
                    q.entries.retain(|e| e.source == s);
                    assert_eq!(q.entries.len(), 2);
                    ironsmith::apply_state_based_actions(&mut g).unwrap();
                    let gone = c.id == 61132 && flag;
                    if c.id == 61131 {
                        assert_eq!(g.battlefield.contains(&s), !flag);
                    }
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                    assert_eq!(g.stack.len(), if gone { 0 } else { 2 });
                    for _ in 0..g.stack.len() {
                        resolve(&mut g, true);
                    }
                    let n = if c.id == 61131 { 6 } else { 4 };
                    assert_eq!(life(&g, C), 20 - if gone { n } else { 2 * n });
                } else {
                    hit(&mut g, x, B, 3);
                    let q = drain(&mut g);
                    check(&mut g, q, s, 1);
                    resolve(&mut g, true);
                    assert_eq!(
                        life(&g, pair.iter().copied().find(|&p| p != B).unwrap()),
                        17
                    );
                    assert_eq!(hits(&drain(&mut g), s), 0);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn targetable(g: &GameState, id: ObjectId, src: ObjectId, p: PlayerId) -> bool {
    ironsmith::targeting::can_target_object(g, id, src, p).is_legal()
}
fn spark(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        match c.id {
            61172 => {
                let land = place(&mut g, A, &named("Mountain"));
                let s = g.create_object_from_definition(&c.def, A, Hand);
                let key = g.object(s).unwrap().stable_id;
                fund(&mut g, "2");
                play(&mut g, A, s, &mut Pick::aim(O(land)));
                resolve(&mut g, true);
                let y = g.find_object_by_stable_id(key).unwrap();
                assert!(g.exile.contains(&y));
                let n = g.current_abilities(land).unwrap().len();
                assert!(n >= 2);
                g.move_object_by_effect(y, if flag { GY } else { Hand })
                    .unwrap();
                refresh(&mut g);
                assert_eq!(g.current_abilities(land).unwrap().len(), n);
            }
            61175 => {
                let x = body(&mut g, A);
                let y = body(&mut g, B);
                let z = typed(
                    &mut g,
                    B,
                    if flag {
                        Subtype::Knight
                    } else {
                        Subtype::Human
                    },
                );
                cast(&mut g, &c.def, vec![]);
                resolve(&mut g, true);
                let t = body(&mut g, A);
                controller(&mut g, y, A);
                let legal =
                    |att| ironsmith::can_block(g.object(att).unwrap(), g.object(z).unwrap(), &g);
                assert_eq!(legal(x), !flag);
                assert!(legal(t) && legal(y));
            }
            61193 => {
                let w = pw(&mut g, B);
                let x = body(&mut g, A);
                attack(&mut g, &[(x, At::Planeswalker(w))]).unwrap();
                enter(&mut g, B, &c.def);
                assert!(g.object_has_card_type(w, CardType::Creature));
                assert!(!g.object_has_card_type(w, CardType::Planeswalker));
                assert!(ironsmith::combat_state::is_attacking(
                    g.combat.as_ref().unwrap(),
                    x
                ));
                let mut co = g.combat.clone().unwrap();
                g.turn.step = Some(Step::DeclareBlockers);
                ironsmith::combat_state::declare_blockers(
                    &g,
                    &mut co,
                    if flag { vec![(w, x)] } else { vec![] },
                )
                .unwrap();
                g.combat = Some(co);
                deal(&mut g);
                assert_eq!(g.damage_on(w), if flag { 3 } else { 0 });
                assert_eq!(life(&g, B), 20);
            }
            61197 | 61200 => {
                let x = body(&mut g, B);
                let land = c.id == 61197;
                let y = g.create_object_from_definition(
                    &named(if land { "Forest" } else { "Village Rites" }),
                    A,
                    Lib,
                );
                let key = g.object(y).unwrap().stable_id;
                cast(&mut g, &c.def, vec![O(x)]);
                resolve(&mut g, false);
                let z = g.find_object_by_stable_id(key).unwrap();
                assert!(g.exile.contains(&z));
                assert_eq!(g.damage_on(x), 0);
                g.turn.priority_player = Some(A);
                if land {
                    g.player_mut(A).unwrap().lands_played_this_turn = u32::from(!flag);
                    assert_eq!(
                        ironsmith::compute_legal_actions(&g, A)
                            .unwrap()
                            .iter()
                            .any(|a| matches!(a,LegalAction::PlayLand{land_id,..}if *land_id==z)),
                        flag
                    );
                } else {
                    fund(&mut g, "b");
                    assert!(at(&g, A, z).is_none());
                    if flag {
                        body(&mut g, A);
                        play(&mut g, A, z, &mut Pick::default());
                        assert!(g.player(A).unwrap().graveyard.len() == 2);
                        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                    }
                }
            }
            61249 => {
                let t = place(&mut g, A, &named("Cemetery Puca"));
                let s = real(&mut g, c);
                fund(&mut g, "1");
                kill(&mut g, s);
                let q = drain(&mut g);
                check(&mut g, q, t, 1);
                resolve(&mut g, true);
                assert_eq!(g.current_name(t).as_deref(), Some("Spawnwrithe"));
                attack_one(&mut g, t);
                let q = deal(&mut g);
                check(&mut g, q, t, 1);
                resolve(&mut g, true);
                let tok = *g.battlefield.iter().find(|&&x| x != t).unwrap();
                assert_eq!(g.current_name(tok).as_deref(), Some("Spawnwrithe"));
                let x = body(&mut g, B);
                kill(&mut g, x);
                let mut q = drain(&mut g);
                q.entries.retain(|e| e.source == tok);
                assert_eq!(q.entries.len(), 1);
                fund(&mut g, "1");
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                resolve(&mut g, flag);
                assert_eq!(
                    g.current_name(tok).as_deref(),
                    Some(if flag { "Witness" } else { "Spawnwrithe" })
                );
            }
            61267 => {
                let s = real(&mut g, c);
                let d = if flag {
                    unit()
                } else {
                    ironsmith::cards::tokens::treasure_token_definition()
                };
                let x = g.create_token_object_from_definition(&d, A, BF);
                kill(&mut g, s);
                let mut q = drain(&mut g);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick::aim(O(x))).unwrap();
                resolve(&mut g, true);
                assert_eq!(g.battlefield.len(), 2);
                for &y in &g.battlefield {
                    assert_eq!(g.object_has_card_type(y, CardType::Creature), flag);
                }
            }
            61278 => {
                let x = g.create_object_from_definition(&named("Opt"), B, Hand);
                if flag {
                    card(&mut g, A, Hand);
                }
                cast(&mut g, &c.def, vec![P(B)]);
                pop(
                    &mut g,
                    &mut Pick {
                        select: Some(x),
                        ..Default::default()
                    },
                );
                assert_eq!(g.exile.len(), if flag { 2 } else { 1 });
                assert_eq!((hand(&g, A), hand(&g, B)), (0, 0));
            }
            _ => unreachable!(),
        }
    }
}
fn adversary(c: &Case) {
    for flag in [false, true] {
        let mut g = multi();
        let x = body(&mut g, A);
        let y = body(&mut g, B);
        let t = match c.id {
            61283 => {
                let m = place(&mut g, A, &named("Mind Flayer"));
                stage(&mut g, m, false, 0, vec![O(y)]);
                assert_eq!(g.current_controller(y), Some(A));
                m
            }
            61286 => {
                controller(&mut g, x, B);
                x
            }
            61288 => {
                let a = place(&mut g, A, &named("Glorious Anthem"));
                refresh(&mut g);
                assert_eq!(g.current_power(x), Some(4));
                a
            }
            _ => y,
        };
        let s = enter(&mut g, A, &c.def);
        let q = drain(&mut g);
        check(&mut g, q, s, 1);
        fund(&mut g, "1u");
        let mut d = Pick {
            x: 1,
            yes: vec![true, false],
            ..Pick::aim(O(t))
        };
        pop(&mut g, &mut d);
        if g.stack.is_empty() {
            let q = drain(&mut g);
            watch(&mut g, q, s, 1, &mut d);
        }
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].targets, [O(t)]);
        assert!(!g.is_phased_out(t));
        assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), 0);
        if c.id == 61281 && !flag {
            kill(&mut g, t);
            resolve(&mut g, true);
            assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), 0);
            continue;
        }
        resolve(&mut g, true);
        assert!(g.is_phased_out(t));
        assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), 1);
        match c.id {
            61283 => {
                assert_eq!(g.current_controller(y), Some(B));
                untap(&mut g, A);
                assert!(!g.is_phased_out(t));
                assert_eq!(g.current_controller(y), Some(B));
            }
            61286 => {
                cleanup(&mut g);
                if flag {
                    assert!(g.leave_game(B).unwrap());
                    untap(&mut g, C);
                } else {
                    untap(&mut g, B);
                }
                assert!(!g.is_phased_out(t));
                assert_eq!(g.current_controller(t), Some(A));
            }
            61288 => {
                let src = spell(&mut g, A, &named("Disenchant"));
                assert!(
                    !ironsmith::targeting::compute_legal_targets(
                        &g,
                        &ironsmith::ChooseSpec::target_permanent(),
                        A,
                        Some(src)
                    )
                    .contains(&O(t))
                );
                assert_eq!(g.current_power(x), Some(3));
                g.stack.pop();
                untap(&mut g, A);
                assert_eq!(g.current_power(x), Some(4));
            }
            _ => {}
        }
    }
}
fn spectral(c: &Case) {
    if c.id <= 61288 {
        return adversary(c);
    }
    for flag in [false, true] {
        let mut g = game();
        match c.id {
            61292 => {
                let x = g.create_object_from_definition(&named("Opt"), B, GY);
                fill(&mut g, 2);
                let s = enter(&mut g, A, &c.def);
                let q = drain(&mut g);
                check(&mut g, q, s, 1);
                let mut d = Pick {
                    select: flag.then_some(x),
                    skip: !flag,
                    ..Default::default()
                };
                pop(&mut g, &mut d);
                assert_eq!(g.stack.len(), usize::from(flag));
                if flag {
                    assert_eq!(g.stack[0].controller, A);
                    resolve(&mut g, true);
                    assert_eq!(g.exile.len(), 1);
                } else {
                    fund(&mut g, "u");
                    assert!(at(&g, A, x).is_none());
                }
            }
            61293 => {
                for early in [false, true] {
                    let mut g = game();
                    let s = real(&mut g, c);
                    if early {
                        place(&mut g, B, &named("Black Knight"));
                    }
                    let q = attack_one(&mut g, s);
                    check(&mut g, q, s, usize::from(!early));
                    if !early {
                        if flag {
                            place(&mut g, B, &named("Black Knight"));
                        }
                        resolve(&mut g, true);
                    }
                    untap(&mut g, A);
                    assert_eq!(g.is_tapped(s), !early && !flag);
                }
            }
            61294 => {
                let x = body(&mut g, A);
                let a = place(&mut g, A, &named("Holy Strength"));
                attach(&mut g, a, x);
                let s = real(&mut g, c);
                attach(&mut g, s, x);
                if flag {
                    g.tap(x);
                }
                refresh(&mut g);
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert!(g.battlefield.contains(&a));
                assert_eq!(
                    g.object(a).unwrap().attached_to,
                    Some(AttachmentTarget::Object(x))
                );
                assert_eq!(g.object_has_ability(x, &SA::shroud()), !flag);
            }
            61299 => {
                let s = place(&mut g, if flag { B } else { A }, &c.def);
                if flag {
                    controller(&mut g, s, A);
                    g.remove_summoning_sickness(s);
                }
                let q = attack_one(&mut g, s);
                check(&mut g, q, s, 1);
                resolve(&mut g, true);
                cleanup(&mut g);
                untap(&mut g, if flag { B } else { A });
                assert_eq!(g.is_tapped(s), !flag);
            }
            61307 => {
                let s = real(&mut g, c);
                let p = if flag { A } else { B };
                let mut d = Pick {
                    seat: vec![p],
                    ..Default::default()
                };
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==s))
                    .unwrap();
                act(&mut g, A, a, &mut d).unwrap();
                assert_eq!(g.player(p).unwrap().mana_pool.total(), 1);
            }
            61308 => {
                let x = body(&mut g, B);
                let a = real(&mut g, c);
                attach(&mut g, a, x);
                let src = spell(&mut g, A, &named("Shock"));
                assert!(!targetable(&g, x, src, A));
                g.stack.pop();
                let p = if flag { A } else { B };
                let m = place(&mut g, p, &named("Prodigal Sorcerer"));
                play(&mut g, p, m, &mut Pick::aim(O(x)));
                resolve(&mut g, true);
                assert_eq!(g.damage_on(x), 1);
            }
            61309 => {
                let t = if flag {
                    spell(&mut g, B, &named("Opt"))
                } else {
                    body(&mut g, B)
                };
                let id = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "3u");
                let mut d = Pick {
                    ts: vec![O(t), O(t)],
                    ..Default::default()
                };
                play(&mut g, A, id, &mut d);
                assert_eq!(g.stack.last().unwrap().targets, [O(t), O(t)]);
            }
            _ => unreachable!(),
        }
    }
}
fn imprint(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        match c.id {
            61330 | 61331 => {
                let target = body(&mut g, A);
                let other = body(&mut g, B);
                let spell_card = named(if c.id == 61330 { "Shock" } else { "Divination" });
                let id = spell(&mut g, B, &spell_card);
                let key = g.object(id).unwrap().stable_id;
                if c.id == 61330 {
                    g.stack[0].targets = vec![O(target)];
                }
                let s = enter(&mut g, A, &c.def);
                let q = drain(&mut g);
                watch(&mut g, q, s, 1, &mut Pick::aim(O(id)));
                resolve(&mut g, true);
                assert!(g.stack.is_empty());
                let ex = g.find_object_by_stable_id(key).unwrap();
                assert!(g.exile.contains(&ex));
                kill(&mut g, s);
                let mut q = drain(&mut g);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                let mut d = Pick {
                    skip: !flag,
                    ..Pick::aim(O(other))
                };
                pop(&mut g, &mut d);
                assert_eq!(g.stack.len(), usize::from(flag));
                if flag {
                    assert_eq!(g.stack[0].controller, B);
                    assert_ne!(g.stack[0].object_id, id);
                    assert_eq!(
                        g.stack[0].object_id,
                        g.find_object_by_stable_id(key).unwrap()
                    );
                    if c.id == 61330 {
                        assert_eq!(g.stack[0].targets, [O(other)]);
                    }
                } else {
                    g.turn.active_player = B;
                    g.turn.priority_player = Some(B);
                    g.player_mut(B).unwrap().mana_pool.blue = 3;
                    g.player_mut(B).unwrap().mana_pool.red = 1;
                    assert!(at(&g, B, ex).is_none());
                }
            }
            61348..=61352 => {
                let d = if c.id == 61348 {
                    let faces = subject(&json!({"route":"wear-tear","faces":["Wear","Tear"]}));
                    for f in &faces {
                        g.register_linked_face_definition(f);
                    }
                    faces[0].clone()
                } else {
                    named(match c.id {
                        61351 if flag => "Village Rites",
                        61351 => "Stroke of Genius",
                        _ => "Opt",
                    })
                };
                let id = g.create_object_from_definition(&d, A, Hand);
                let key = g.object(id).unwrap().stable_id;
                let s = enter(&mut g, A, &c.def);
                let q = drain(&mut g);
                check(&mut g, q, s, 1);
                pop(
                    &mut g,
                    &mut Pick {
                        select: Some(id),
                        ..Default::default()
                    },
                );
                let ex = g.find_object_by_stable_id(key).unwrap();
                assert!(g.exile.contains(&ex));
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                attach(&mut g, s, x);
                if c.id == 61349 {
                    attach(&mut g, s, y);
                    assert_eq!(hits(&drain(&mut g), s), 0);
                    assert_eq!(g.exile.len(), 1);
                    assert_eq!(
                        g.object(s).unwrap().attached_to,
                        Some(AttachmentTarget::Object(y))
                    );
                    continue;
                }
                let artifact = resource(&mut g, B, BF, 1);
                let enchantment = place(&mut g, B, &named("Glorious Anthem"));
                attack_one(&mut g, x);
                let q = deal(&mut g);
                check(&mut g, q, s, 1);
                let mut dm = Pick::default();
                if c.id == 61348 {
                    dm.side = Some(usize::from(flag));
                    dm.ts = vec![O(if flag { enchantment } else { artifact })];
                }
                if c.id == 61351 && flag {
                    dm.select = Some(y);
                }
                if c.id == 61352 {
                    dm.yes = if flag { vec![true, false] } else { vec![false] };
                    dm.skip = true;
                }
                pop(&mut g, &mut dm);
                assert!(g.exile.contains(&ex));
                assert_eq!(g.stack.len(), usize::from(c.id != 61352));
                if c.id == 61352 {
                    assert!(dm.yes.is_empty());
                    continue;
                }
                let copy = g.stack[0].object_id;
                assert_ne!(copy, ex);
                assert_eq!(g.stack[0].controller, A);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                assert_eq!(
                    g.object(copy).unwrap().kind,
                    ironsmith::ObjectKind::SpellCopy
                );
                if c.id == 61348 {
                    assert_eq!(
                        g.stack[0].targets,
                        [O(if flag { enchantment } else { artifact })]
                    );
                    resolve(&mut g, true);
                    assert_eq!(g.battlefield.contains(&enchantment), !flag);
                    assert_eq!(g.battlefield.contains(&artifact), flag);
                }
                if c.id == 61351 {
                    if flag {
                        assert!(!g.battlefield.contains(&y));
                    } else {
                        assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
                    }
                }
            }
            61378 => {
                let s = real(&mut g, c);
                let p = g.current_power(s).unwrap();
                let x = resource(&mut g, A, Hand, 4);
                fill(&mut g, 1);
                if flag {
                    let w = place(&mut g, A, &named("Words of Worship"));
                    stage(&mut g, w, true, 0, vec![]);
                }
                let q = attack_one(&mut g, s);
                check(&mut g, q, s, 1);
                pop(
                    &mut g,
                    &mut Pick {
                        select: Some(x),
                        ..Default::default()
                    },
                );
                assert_eq!(hand(&g, A), usize::from(!flag));
                assert_eq!(g.current_power(s), Some(p + 4));
                assert_eq!(life(&g, A), if flag { 25 } else { 20 });
            }
            _ => unreachable!(),
        }
    }
}
fn cycling(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        fill(&mut g, 6);
        let seed =
            g.create_object_from_definition(&c.def, A, if c.id == 61390 { Hand } else { GY });
        let key = g.object(seed).unwrap().stable_id;
        let d = named(if c.id == 61388 || c.id == 61390 {
            "Street Wraith"
        } else {
            "Death Pulse"
        });
        let mut prev = None;
        for i in 0..if flag { 2 } else { 1 } {
            let x = if let Some(k) = prev {
                let id = g.find_object_by_stable_id(k).unwrap();
                g.move_object_by_effect(id, Hand).unwrap()
            } else {
                g.create_object_from_definition(&d, A, Hand)
            };
            if c.id == 61388 {
                prev = Some(g.object(x).unwrap().stable_id);
            }
            let trigger = !matches!(c.id, 61388 | 61390) && !(c.id == 61392 && i == 0);
            let t = if trigger { Some(body(&mut g, B)) } else { None };
            if !matches!(c.id, 61388 | 61390) {
                fund(&mut g, "1bb");
            }
            let mut dm = Pick {
                ts: t.map(O).into_iter().collect(),
                ..Default::default()
            };
            let before = hand(&g, A);
            // Cancel's unused mana from the first trial can also pay for
            // Death Pulse as a spell. Explicitly choose cycling every time.
            g.turn.priority_player = Some(A);
            refresh(&mut g);
            let cycle = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a, LegalAction::ActivateAbility { source, .. } if *source == x))
                .expect("cycling available");
            act(&mut g, A, cycle, &mut dm).unwrap();
            let mut pending = drain(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut pending, &mut dm).unwrap();
            assert_eq!(g.stack.len(), 1 + usize::from(trigger));
            assert!(g.stack.iter().all(|e| e.is_ability));
            assert_eq!(hand(&g, A), before - 1);
            if c.id == 61391 {
                let cancel = g.create_object_from_definition(&named("Cancel"), A, Hand);
                fund(&mut g, "1uu");
                assert!(at(&g, A, cancel).is_none());
                g.move_object_by_effect(cancel, Exile).unwrap();
            }
            if let Some(t) = t {
                let power = g.current_power(t).unwrap();
                resolve(&mut g, true);
                assert_eq!(g.current_power(t), Some(power - 1));
                assert_eq!(hand(&g, A), before - 1);
            }
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), before);
        }
        if c.id == 61390 {
            g.move_object_by_effect(seed, GY).unwrap();
        }
        let s = g.find_object_by_stable_id(key).unwrap();
        let q = step(&mut g, A, Step::End);
        check(&mut g, q, s, usize::from(flag));
        if flag {
            resolve(&mut g, true);
        }
        let now = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.player(A).unwrap().hand.contains(&now), flag);
    }
}
fn sphinx(c: &Case) {
    for flag in [false, true] {
        let mut g = multi();
        match c.id {
            61420 => {
                let s = real(&mut g, c);
                for p in [A, B, C] {
                    let q = record(&mut g, p, &named(if flag { "Ornithopter" } else { "Opt" }));
                    check(&mut g, q, s, 1);
                    resolve(&mut g, true);
                    assert_eq!(life(&g, p), 18);
                    g.stack.pop();
                }
            }
            61427 => {
                let two = spell(&mut g, B, &named("Counterspell"));
                let three = spell(&mut g, B, &named("Divination"));
                let x = typed(&mut g, A, Subtype::Faerie);
                let s = enter(&mut g, A, &c.def);
                let q = drain(&mut g);
                watch(
                    &mut g,
                    q,
                    s,
                    1,
                    &mut Pick {
                        forbid: Some(O(three)),
                        ..Pick::aim(O(two))
                    },
                );
                assert_eq!(g.stack.last().unwrap().targets, [O(two)]);
                if !flag {
                    kill(&mut g, x);
                }
                resolve(&mut g, true);
                assert_eq!(g.stack.iter().any(|e| e.object_id == two), !flag);
                assert!(g.stack.iter().any(|e| e.object_id == three));
            }
            61466 => {
                let s = place(&mut g, B, &c.def);
                let x = place(&mut g, A, &named("Ornithopter"));
                let b = body(&mut g, B);
                g.add_counters(b, CounterType::PlusOnePlusOne, 1).unwrap();
                attack_one(&mut g, x);
                assert!(g.object_has_ability(b, &SA::reach()));
                let mut co = g.combat.take().unwrap();
                g.turn.step = Some(Step::DeclareBlockers);
                ironsmith::combat_state::declare_blockers(&g, &mut co, vec![(b, x)]).unwrap();
                g.combat = Some(co);
                if flag {
                    kill(&mut g, s)
                } else {
                    g.remove_counters(b, CounterType::PlusOnePlusOne, 1, None, None)
                        .unwrap();
                }
                refresh(&mut g);
                assert!(!g.object_has_ability(b, &SA::reach()));
                assert!(ironsmith::combat_state::is_blocking(
                    g.combat.as_ref().unwrap(),
                    b
                ));
                deal(&mut g);
                assert_eq!(g.damage_on(x), if flag { 4 } else { 3 });
            }
            61470..=61473 => {
                let s = real(&mut g, c);
                let noncreature = c.id == 61473 && flag;
                let name = if noncreature { "Forest" } else { "Ornithopter" };
                let x = g.create_object_from_definition(&named(name), B, Lib);
                let key = g.object(x).unwrap().stable_id;
                card(&mut g, B, Lib);
                attack_one(&mut g, s);
                let q = deal(&mut g);
                check(&mut g, q, s, 1);
                let same = flag && c.id != 61473;
                let mut d = Pick {
                    select: Some(x),
                    name: Some(if same { name } else { "Island" }.into()),
                    hidden: Some(x),
                    ..Default::default()
                };
                pop(&mut g, &mut d);
                assert!(d.named);
                let id = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(g.battlefield.contains(&id), !flag);
                if flag {
                    assert!(g.player(B).unwrap().library.contains(&id));
                } else {
                    assert_eq!(g.current_controller(id), Some(A));
                }
            }
            61474 => {
                let s = real(&mut g, c);
                if flag {
                    g.tap(s);
                }
                let q = step(&mut g, A, Step::End);
                check(&mut g, q, s, 1);
                if flag {
                    g.untap(s);
                } else {
                    g.tap(s);
                }
                resolve(&mut g, true);
                assert_eq!(life(&g, A), if flag { 23 } else { 20 });
                for p in [B, C] {
                    assert_eq!(life(&g, p), if flag { 20 } else { 17 });
                }
            }
            61475 => {
                let wrong = card(&mut g, A, Lib);
                let second = resource(&mut g, A, Lib, 1);
                let x = g.create_object_from_definition(&named("Ornithopter"), A, Lib);
                let s = enter(&mut g, A, &c.def);
                let q = drain(&mut g);
                check(&mut g, q, s, 1);
                pop(
                    &mut g,
                    &mut Pick {
                        select: Some(x),
                        ..Default::default()
                    },
                );
                assert_eq!(hand(&g, A), 1);
                for i in [wrong, second] {
                    assert!(g.player(A).unwrap().library.contains(&i));
                }
                assert_eq!(
                    g.object(g.player(A).unwrap().hand[0]).unwrap().name,
                    "Ornithopter"
                );
            }
            61480 => {
                g.turn.turn_number = 1;
                fill(&mut g, 6);
                let n = if flag { 2 } else { 1 };
                for _ in 0..n {
                    let x = g.create_object_from_definition(&c.def, A, Hand);
                    let effects = c
                        .def
                        .abilities
                        .iter()
                        .find_map(|a| match &a.kind {
                            AbilityKind::Static(st) => st.pregame_action_effects(),
                            _ => None,
                        })
                        .unwrap()
                        .to_vec();
                    g.reveal_opening_hand_card(x);
                    g.push_to_stack(StackEntry::ability(x, A, effects));
                    resolve(&mut g, true);
                }
                g.mark_upkeep_began(A);
                let mut q = step(&mut g, A, Step::Upkeep);
                assert_eq!(q.entries.len(), n);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                let mut dm = Pick::default();
                for _ in 0..n {
                    pop(&mut g, &mut dm);
                }
                assert_eq!(dm.seen.len(), n);
                assert_eq!(dm.seen[0].len(), 3);
                if flag {
                    let mut a = dm.seen[0].clone();
                    let mut b = dm.seen[1].clone();
                    a.sort();
                    b.sort();
                    assert_eq!(a, b);
                }
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "sound" => sound(c),
        "spark" => spark(c),
        "spectral" => spectral(c),
        "imprint" => imprint(c),
        "cycling" => cycling(c),
        "sphinx" => sphinx(c),
        _ => unreachable!(),
    }
}
