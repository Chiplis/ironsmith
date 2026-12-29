//! Remaining rulings from Echo Storm through Elvish Eulogist.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, ObjectKind, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    apply_attacker_declarations,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, OrderContext, PartitionContext, SelectObjectsContext,
        TargetsContext,
    },
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Plan {
    targets: Vec<Target>,
    ids: Vec<ObjectId>,
    no: bool,
    mode: Option<usize>,
    last: bool,
    empty: bool,

    order: Vec<PlayerId>,
    booleans: Vec<PlayerId>,
    legal: Vec<Target>,

    offered: Vec<ObjectId>,
}
impl DecisionMaker for Plan {
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        self.order.push(c.player);
        if let Some(i) = self.mode
            && c.options.len() > i
            && c.options[i].legal
        {
            return vec![c.options[i].index];
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id.is_some_and(|x| self.ids.contains(&x)))
        {
            return vec![o.index];
        }
        if c.options.iter().any(|o| o.description == "Don't copy")
            && let Some(o) = c.options.iter().find(|o| o.legal && o.object_id.is_some())
        {
            return vec![o.index];
        }
        if let Some(i) = c
            .soulbond_partners
            .iter()
            .position(|x| self.ids.contains(x))
        {
            return vec![i];
        }
        if self.last
            && let Some(o) = c.options.iter().rev().find(|o| o.legal)
        {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let mut xs = c.items.iter().map(|o| o.0).collect::<Vec<_>>();
        if self.last {
            xs.reverse();
        }
        xs
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        {
            self.booleans.push(c.player);
            !self.no && c.can_accept
        }
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.legal.extend(
            c.requirements
                .iter()
                .flat_map(|r| r.legal_targets.iter().cloned()),
        );
        if self.empty {
            return vec![];
        }
        if self.targets.is_empty() {
            return First.decide_targets(g, c);
        }
        for t in &self.targets {
            assert!(
                c.requirements.iter().any(|r| r.legal_targets.contains(t)),
                "missing {t:?} in {:?}",
                c.requirements
            );
        }
        self.targets.clone()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.order.push(c.player);
        let legal: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        self.offered.extend(legal.iter().copied());
        let wanted: Vec<_> = self
            .ids
            .iter()
            .copied()
            .filter(|x| legal.contains(x))
            .collect();
        if !wanted.is_empty() {
            return wanted;
        }
        legal
            .into_iter()
            .take(if self.no { c.min } else { c.min.max(1) })
            .collect()
    }
    fn decide_text(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::TextInputContext,
    ) -> String {
        "Bear".into()
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        2u32.clamp(c.min, c.max)
    }
    fn decide_partition(&mut self, _: &GameState, _: &PartitionContext) -> Vec<ObjectId> {
        vec![]
    }
}
fn resolve(g: &mut GameState, dm: &mut Plan) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn put(g: &mut GameState, dm: &mut Plan, mut q: TriggerQueue, n: usize) {
    let before = g.stack.len();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    assert_eq!(g.stack.len(), before + n);
}
fn gather(g: &mut GameState, dm: &mut Plan, n: usize) {
    let q = pending(g);
    put(g, dm, q, n);
}
fn add(g: &mut GameState, name: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&named(name), p, z)
}
fn play(g: &mut GameState, e: Effect) {
    let y = g.new_object_id();
    g.push_to_stack(StackEntry::ability(y, A, vec![e]));
    resolve(g, &mut Plan::default());
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Hand);
    let k = g.object(x).unwrap().stable_id;
    play(
        g,
        Effect::move_to_zone(ChooseSpec::SpecificObject(x), BF, false),
    );
    g.find_object_by_stable_id(k).unwrap()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn tokens(g: &GameState) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .count()
}
fn named(name: &str) -> CardDefinition {
    super::subject(&json!({"route":name.to_lowercase().split(|c:char|!c.is_ascii_alphanumeric()).filter(|x|!x.is_empty()).collect::<Vec<_>>().join("-"),"faces":[name]})).remove(0)
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    declare(g, ids, AttackTarget::Player(B))
}
fn declare(g: &mut GameState, ids: &[ObjectId], target: AttackTarget) -> TriggerQueue {
    let v = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: target.clone(),
            }
        })
        .collect::<Vec<_>>();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut q = TriggerQueue::new();
    let mut state = CombatState::default();
    apply_attacker_declarations(g, &mut state, &mut q, &v).unwrap();
    g.combat = Some(state);
    q
}
fn part(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = if step == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(step);
    if step == Step::BeginCombat || step == Step::EndCombat {
        g.turn.phase = Phase::Combat;
    }
    if step == Step::Upkeep {
        g.mark_upkeep_began(p);
    }
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn setup(c: &Case) -> (GameState, Plan) {
    let mut g = game();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    (g, Plan::default())
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Stack);
    g.push_to_stack(StackEntry::new(x, p).with_targets(ts));
    x
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let a = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(a, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn library(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        add(g, "Forest", p, Library);
    }
}
fn kill(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, GY).unwrap();
}
fn ability(g: &mut GameState, x: ObjectId, n: usize, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(x, A, p)
            .with_ability_index(i)
            .with_targets(ts),
    );
}
fn dmg(g: &mut GameState, x: ObjectId, p: PlayerId, t: ChooseSpec, n: i32) {
    g.push_to_stack(StackEntry::ability(x, p, vec![Effect::deal_damage(n, t)]));
    resolve(g, &mut Plan::default());
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g
}
const C: PlayerId = PlayerId(2);
fn cast(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn blockers(g: &mut GameState, v: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut state = g.combat.take().unwrap();
    let ds = v
        .iter()
        .map(|&(blocker, blocking)| ironsmith::decision::BlockerDeclaration { blocker, blocking })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::apply_blocker_declarations(g, &mut state, &mut q, &ds, B).unwrap();
    g.combat = Some(state);
    q
}
fn permanent(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn cast_now(g: &mut GameState, x: ObjectId, dm: &mut Plan) {
    let a = cast(g, x).expect("cast available");
    act(g, A, a, dm).unwrap();
}
fn put_down(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (symbol, n) = match pip[0] {
            ironsmith::ManaSymbol::Generic(n) => (ironsmith::ManaSymbol::Colorless, n as u32),
            s => (s, 1),
        };
        g.player_mut(A).unwrap().mana_pool.add(symbol, n);
    }
    g.create_object_from_definition(d, A, Hand)
}
fn available(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
}
fn activate(g: &mut GameState, x: ObjectId, dm: &mut Plan) {
    let a = available(g, x).unwrap();
    act(g, A, a, dm).unwrap();
}
fn token(g: &GameState) -> ObjectId {
    *g.battlefield
        .iter()
        .find(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .unwrap()
}
fn attach(g: &mut GameState, a: ObjectId, h: ObjectId) {
    assert!(g.attach_object_to_target(a, ironsmith::object::AttachmentTarget::Object(h)));
    g.refresh_continuous_state().unwrap();
}
fn mainphase(g: &mut GameState) {
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
}
fn begin_main(g: &mut GameState, dm: &mut Plan, n: usize) {
    g.mark_main_phase_started();
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    put(g, dm, q, n);
}
fn linked(g: &mut GameState, route: &str, names: [&str; 2], p: PlayerId, z: Zone) -> ObjectId {
    let ds = subject(&json!({"route":route,"faces":names}));
    for d in &ds {
        g.register_linked_face_definition(d);
    }
    g.create_object_from_definition(&ds[0], p, z)
}
fn combat_hit(g: &mut GameState) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let events = ironsmith::execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::queue_combat_damage_triggers(g, &events, &mut q);
    q
}
fn early(c: &Case) {
    for alt in [false, true] {
        let (mut g, mut dm) = setup(c);
        match c.id {
            19405 => {
                let commander = add(&mut g, "Isamaru, Hound of Konda", A, Zone::Command);
                g.set_as_commander(commander, A);
                for _ in 0..2 {
                    g.record_commander_cast_from_command_zone_by(commander, A);
                }
                library(&mut g, A, 4);
                let y = add(&mut g, "Ichor Wellspring", A, BF);
                let x = put_down(&mut g, &c.def);
                dm.targets = vec![O(y)];
                cast_now(&mut g, x, &mut dm);
                let s = g.stack[0].object_id;
                dm.no = true;
                resolve(&mut g, &mut dm);
                assert_eq!(g.stack.len(), 3);
                for n in 1..=3 {
                    assert_eq!(g.stack.last().unwrap().object_id == s, n == 3);
                    resolve(&mut g, &mut dm);
                    assert_eq!(tokens(&g), n);
                    gather(&mut g, &mut dm, 1);
                    resolve(&mut g, &mut dm);
                    assert_eq!(hand(&g, A), n);
                }
            }
            19416 => {
                library(&mut g, A, 8);
                library(&mut g, B, 8);
                add(&mut g, "Forest", A, GY);
                let x = spell(&mut g, &c.def, A, vec![]);
                let k = g.object(x).unwrap().stable_id;
                resolve(&mut g, &mut dm);
                assert_eq!(
                    g.player(A).unwrap().graveyard,
                    vec![g.find_object_by_stable_id(k).unwrap()]
                );
                assert_eq!(hand(&g, A), 7);
                assert_eq!(g.player(A).unwrap().library.len(), 2);
            }
            19448 => {
                permanent(&mut g, c);
                let y = add(&mut g, "Grizzly Bears", B, BF);
                dm.ids = vec![y];
                let x = spell(&mut g, &named("Clone"), A, vec![]);
                let k = g.object(x).unwrap().stable_id;
                resolve(&mut g, &mut dm);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_name(z), g.current_name(y));
                dm.ids.clear();
                let q = attack(&mut g, &[z]);
                dm.targets = vec![O(z)];
                put(&mut g, &mut dm, q, 1);
                assert_eq!(g.stack.last().unwrap().targets, vec![O(z)]);
                dm.targets.clear();
                resolve(&mut g, &mut dm);
                assert_eq!(tokens(&g), 1);
                let t = token(&g);
                assert_eq!(g.current_name(t), g.current_name(y));
                assert_eq!(
                    (g.current_power(t), g.current_toughness(t)),
                    (Some(1), Some(1))
                );
            }
            19500 => {
                let x = g.create_object_from_definition(&c.def, A, Hand);
                assert!(available(&g, x).is_none());
                assert!(cast(&g, x).is_none());
                let y = add(&mut g, "Grizzly Bears", A, GY);
                fund(&mut g, "b");
                play(&mut g, Effect::discard(1));
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                dm.targets = vec![O(y)];
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
            }
            19503 => {
                use ironsmith::{
                    EffectContext, EffectExecutor, PlayerFilter, effects::FlipCoinEffect,
                    events::other::CoinFlippedEvent,
                };
                use ironsmith_core::CoinFace::{Heads, Tails};
                let x = permanent(&mut g, c);
                for first in [true, false] {
                    g.force_next_coin_flip(if first && alt { Heads } else { Tails });
                    let out = FlipCoinEffect::new(PlayerFilter::You)
                        .execute(&mut g, &mut EffectContext::new(x, A, &mut dm))
                        .unwrap();
                    let roll = out
                        .events
                        .iter()
                        .find_map(|e| e.downcast::<CoinFlippedEvent>())
                        .unwrap();
                    assert_eq!(roll.face, if first { Heads } else { Tails });
                    assert_eq!(roll.winner, first.then_some(A));
                }
            }
            19505 | 19508 => {
                let x = permanent(&mut g, c);
                let t = add(&mut g, "Bonesplitter", A, GY);
                assert!(cast(&g, t).is_none());
                fund(&mut g, "1");
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                assert!(cast(&g, t).is_none());
                mainphase(&mut g);
                let k = g.object(t).unwrap().stable_id;
                if alt {
                    kill(&mut g, x);
                    assert!(cast(&g, t).is_none());
                } else {
                    cast_now(&mut g, t, &mut dm);
                    kill(&mut g, x);
                    resolve(&mut g, &mut dm);
                    let z = g.find_object_by_stable_id(k).unwrap();
                    assert!(g.battlefield.contains(&z) && g.is_tapped(z));
                }
            }
            19518 => {
                let x = permanent(&mut g, c);
                let y = creature(&mut g, "Raider", 3, 3);
                let z = add(&mut g, "Grizzly Bears", B, BF);
                attack(&mut g, &[y]);
                if alt {
                    blockers(&mut g, &[(z, y)]);
                }
                ability(
                    &mut g,
                    x,
                    usize::from(alt),
                    vec![O(if alt { z } else { y })],
                );
                resolve(&mut g, &mut dm);
                let co = g.combat.as_ref().unwrap();
                assert!(ironsmith::combat_state::is_attacking(co, y));
                assert_eq!(ironsmith::combat_state::is_blocking(co, z), alt);
            }
            19564 => {
                let x = permanent(&mut g, c);
                library(&mut g, A, 2);
                if alt {
                    add(&mut g, "Forest", A, GY);
                }
                let q = part(&mut g, A, Step::Upkeep);
                put(&mut g, &mut dm, q, 1);
                kill(&mut g, x);
                resolve(&mut g, &mut dm);
                assert_eq!(g.exile.len(), if alt { 2 } else { 0 });
                assert_eq!(hand(&g, A), usize::from(!alt));
            }
            19585 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Hopeful Eidolon", A, Hand);
                fund(&mut g, "3w");
                let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==y&&matches!(casting_method.origin_method(),ironsmith::CastingMethod::Normal)!=alt)).unwrap();
                if alt {
                    dm.targets = vec![O(x)];
                }
                act(&mut g, A, a, &mut dm).unwrap();
                resolve(&mut g, &mut dm);
                let z = *g.battlefield.iter().find(|&&t| t != x).unwrap();
                assert_eq!(g.current_is_creature(z), !alt);
                assert_eq!(g.current_has_subtype(z, Subtype::Aura), alt);
                assert_eq!(g.calculated_power(x), Some(if alt { 3 } else { 2 }));
            }
            19596 => {
                if alt {
                    add(&mut g, "Glorious Anthem", B, BF);
                }
                let x = add(&mut g, "Steal Enchantment", A, GY);
                let k = g.object(x).unwrap().stable_id;
                let y = add(&mut g, "Glorious Anthem", A, GY);
                let j = g.object(y).unwrap().stable_id;
                spell(&mut g, &c.faces[1], A, vec![]);
                resolve(&mut g, &mut dm);
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(j).unwrap())
                );
                assert_eq!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(k).unwrap()),
                    alt
                );
            }
            19640 | 19642 => {
                permanent(&mut g, c);
                dm.no = true;
                begin_main(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(
                    g.player(A)
                        .unwrap()
                        .mana_pool
                        .amount(ironsmith::ManaSymbol::Green),
                    2
                );
                g.turn.phase = Phase::NextMain;
                for _ in 0..2 {
                    begin_main(&mut g, &mut dm, 0);
                }
            }
            19670 => {
                let mut g = three();
                let x = g.create_object_from_definition(&c.faces[1], A, BF);
                if alt {
                    g.player_mut(C).unwrap().life = 0;
                } else {
                    g.player_mut(C).unwrap().life = -1;
                }
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.counter_count(x, PLUS), 13);
            }
            19686 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Forest", B, BF);
                ability(&mut g, x, 0, vec![O(y)]);
                if alt {
                    g.tap(y);
                }
                dm.last = alt;
                resolve(&mut g, &mut dm);
                assert_eq!(g.is_tapped(y), !alt);
            }
            19687 | 19688 => {
                let x = permanent(&mut g, c);
                let q = attack(&mut g, &[x]);
                put(&mut g, &mut dm, q, 1);
                dm.mode = Some(0);
                resolve(&mut g, &mut dm);
                let y = token(&g);
                change(&mut g, y, Modification::AddAbility(StaticAbility::haste()));
                assert!(!ironsmith::combat_state::is_attacking(
                    g.combat.as_ref().unwrap(),
                    y
                ));
                assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
                let t = add(&mut g, "Giant Growth", A, Hand);
                fund(&mut g, "g");
                dm.mode = None;
                dm.targets = vec![O(y)];
                cast_now(&mut g, t, &mut dm);
                resolve(&mut g, &mut dm);
                assert_eq!(g.current_power(y), Some(6));
            }
            19689 => {
                let x = g.create_object_from_definition(&c.def, B, BF);
                let t = creature(&mut g, "Raider", 2, 2);
                for i in 0..2 {
                    if i == 1 {
                        change(
                            &mut g,
                            x,
                            Modification::AddAbility(StaticAbility::defender()),
                        );
                        g.untap(t);
                        g.combat = None;
                    }
                    assert!(g.object_has_ability(x, &StaticAbility::defender()));
                    attack(&mut g, &[t]);
                    let q = blockers(&mut g, &[(x, t)]);
                    put(&mut g, &mut dm, q, 1);
                    resolve(&mut g, &mut dm);
                    assert!(!g.object_has_ability(x, &StaticAbility::defender()));
                }
            }
            19702 => {
                let x = g.create_object_from_definition(&c.def, if alt { A } else { B }, BF);
                let y = add(&mut g, "Scepter of Dominance", A, BF);
                fund(&mut g, "w");
                dm.targets = vec![O(x)];
                activate(&mut g, y, &mut dm);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                resolve(&mut g, &mut dm);
                assert!(g.is_tapped(x));
            }
            19713 => {
                let x = permanent(&mut g, c);
                let t = add(&mut g, "Grizzly Bears", A, BF);
                attach(&mut g, x, t);
                assert!(g.current_has_subtype(x, Subtype::Eldrazi));
                assert!(!g.current_has_subtype(t, Subtype::Eldrazi));
                assert_eq!(g.calculated_power(t), Some(12));
            }
            19731 => {
                let t = add(&mut g, "Grizzly Bears", if alt { A } else { B }, BF);
                let x = put_down(&mut g, &c.def);
                fund(&mut g, "2");
                dm.targets = vec![O(t)];
                cast_now(&mut g, x, &mut dm);
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack[1].targets, vec![O(t)]);
                resolve(&mut g, &mut dm);
                assert_eq!(g.current_controller(t), Some(A));
                assert!(g.object_has_ability(t, &StaticAbility::haste()));
            }
            19751 | 19755 => {
                let y = if c.id == 19755 {
                    let t = linked(
                        &mut g,
                        "delver-of-secrets-insectile-aberration",
                        ["Delver of Secrets", "Insectile Aberration"],
                        A,
                        BF,
                    );
                    play(&mut g, Effect::transform(ChooseSpec::SpecificObject(t)));
                    assert_eq!(g.current_name(t).as_deref(), Some("Insectile Aberration"));
                    t
                } else if alt {
                    let t = add(&mut g, "Grizzly Bears", B, BF);
                    play(
                        &mut g,
                        Effect::create_token_copy(ChooseSpec::SpecificObject(t)),
                    );
                    token(&g)
                } else {
                    spell(&mut g, &named("Raise the Alarm"), A, vec![]);
                    resolve(&mut g, &mut dm);
                    token(&g)
                };
                let x = put_down(&mut g, &c.def);
                let mv = if c.id == 19755 {
                    1
                } else if alt {
                    2
                } else {
                    0
                };
                let z = add(
                    &mut g,
                    match mv {
                        0 => "Grizzly Bears",
                        1 => "Elvish Archdruid",
                        _ => "Hill Giant",
                    },
                    A,
                    Library,
                );
                let bad = add(&mut g, "Craw Wurm", A, Library);
                assert_eq!(
                    ironsmith::UnifiedObjectSnapshot::from_object(g.object(y).unwrap(), &g)
                        .mana_value(),
                    mv
                );
                dm.ids = vec![y, z];
                cast_now(&mut g, x, &mut dm);
                resolve(&mut g, &mut dm);
                assert!(dm.offered.contains(&z) && !dm.offered.contains(&bad));
            }
            _ => unreachable!(),
        }
    }
}
fn middle(c: &Case) {
    for alt in [false, true] {
        let (mut g, mut dm) = setup(c);
        match c.id {
            19772 => {
                let x = permanent(&mut g, c);
                kill(&mut g, x);
                gather(&mut g, &mut dm, 1);
                assert!(g.stack[0].targets.is_empty());
                fund(&mut g, "2");
                resolve(&mut g, &mut dm);
                dm.targets = vec![P(if alt { A } else { B })];
                gather(&mut g, &mut dm, 1);
                assert_eq!(g.stack[0].targets, dm.targets);
                assert_eq!(g.player(B).unwrap().life, 20);
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(if alt { A } else { B }).unwrap().life, 18);
            }
            19776 => {
                add(
                    &mut g,
                    if alt { "Grizzly Bears" } else { "Forest" },
                    A,
                    Hand,
                );
                let x = g.create_object_from_definition(&c.def, A, Stack);
                g.push_to_stack(StackEntry::new(x, A).with_x(2).with_targets(vec![P(B)]));
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(B).unwrap().life, 18);
                assert_eq!(hand(&g, A), usize::from(!alt));
            }
            19797 | 19798 => {
                permanent(&mut g, c);
                enter(&mut g, &named("Hill Giant"), A);
                dm.targets = vec![P(B)];
                gather(&mut g, &mut dm, 1);
                assert_eq!(g.stack[0].targets, vec![P(B)]);
                fund(&mut g, "2r");
                dm.no = alt;
                resolve(&mut g, &mut dm);
                assert!(g.stack.is_empty());
                assert_eq!(g.player(B).unwrap().life, if alt { 20 } else { 17 });
            }
            19852..=19854 => {
                permanent(&mut g, c);
                let t = if c.id == 19854 {
                    play(&mut g, Effect::create_tokens(named("Grizzly Bears"), 1));
                    token(&g)
                } else {
                    add(&mut g, "Grizzly Bears", A, BF)
                };
                dm.targets = vec![O(t)];
                let n = if c.id == 19853 { 2 } else { 1 };
                for _ in 0..n {
                    let x = put_down(&mut g, &named("Opt"));
                    cast_now(&mut g, x, &mut dm);
                    assert_eq!(g.stack.last().unwrap().targets, vec![O(t)]);
                    resolve(&mut g, &mut dm);
                }
                dm.targets.clear();
                let stable = g.object(t).unwrap().stable_id;
                spell(
                    &mut g,
                    &named(if alt {
                        "Unsummon"
                    } else {
                        "Swords to Plowshares"
                    }),
                    B,
                    vec![O(t)],
                );
                resolve(&mut g, &mut dm);
                assert!(
                    g.exile
                        .contains(&g.find_object_by_stable_id(stable).unwrap())
                );
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                put(&mut g, &mut dm, q, n);
                for _ in 0..n {
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(tokens(&g), n);
                assert_eq!(g.calculated_power(token(&g)), Some(4));
            }
            19860 => {
                use ironsmith::ManaSymbol::*;
                let x = permanent(&mut g, c);
                let y = add(
                    &mut g,
                    if alt {
                        "Mistcutter Hydra"
                    } else {
                        "Grand Arbiter Augustin IV"
                    },
                    A,
                    BF,
                );
                if alt {
                    g.add_counters(y, PLUS, 2);
                }
                attach(&mut g, x, y);
                mainphase(&mut g);
                begin_main(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                let pool = &g.player(A).unwrap().mana_pool;
                if alt {
                    assert_eq!(pool.amount(Green), 1);
                    assert_eq!(pool.total(), 1);
                } else {
                    assert_eq!(
                        (
                            pool.amount(Colorless),
                            pool.amount(White),
                            pool.amount(Blue)
                        ),
                        (2, 1, 1)
                    );
                }
            }
            19870 => {
                let x = permanent(&mut g, c);
                g.add_counters(x, CounterType::Charge, 3);
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .filter(
                        |a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x),
                    )
                    .max_by_key(|a| match a {
                        LegalAction::ActivateManaAbility { ability_index, .. } => *ability_index,
                        _ => unreachable!(),
                    })
                    .unwrap();
                act(&mut g, A, a, &mut dm).unwrap();
                assert!(g.is_tapped(x));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
                let y = add(
                    &mut g,
                    if alt {
                        "Stonecoil Serpent"
                    } else {
                        "Grizzly Bears"
                    },
                    A,
                    Hand,
                );
                if !alt {
                    fund(&mut g, "g");
                }
                assert_eq!(cast(&g, y).is_some(), alt);
                if alt {
                    cast_now(&mut g, y, &mut dm);
                    assert!(g.player(A).unwrap().mana_pool.total() < 3);
                }
            }
            19876 | 19877 => {
                library(&mut g, A, 6);
                let x = permanent(&mut g, c);
                let q = attack(&mut g, &[x]);
                put(&mut g, &mut dm, q, 1);
                fund(&mut g, "2wub");
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 2);
                let q = part(&mut g, A, Step::End);
                put(&mut g, &mut dm, q, 1);
                dm.no = alt;
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().life, if alt { 20 } else { 16 });
                assert_eq!(tokens(&g), if alt { 0 } else { 2 });
            }
            19913 => {
                library(&mut g, A, 5);
                for _ in 0..2 {
                    permanent(&mut g, c);
                }
                let q = part(&mut g, A, Step::Upkeep);
                put(&mut g, &mut dm, q, 2);
                for _ in 0..2 {
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(hand(&g, A), 2);
                for n in [2, 3] {
                    let mut runner = ironsmith::TurnRunner::from_state_for_sync(
                        ironsmith::TurnRunnerState::Draw,
                    );
                    runner.advance(&mut g, &mut TriggerQueue::new()).unwrap();
                    assert_eq!(hand(&g, A), n);
                    if n == 2 {
                        g.next_turn();
                        g.next_turn();
                        assert_eq!(g.turn.active_player, A);
                    }
                }
            }
            19973 | 19985 => {
                let b = c.id == 19973;
                let p = if b { B } else { A };
                let y = if b {
                    linked(
                        &mut g,
                        "akoum-warrior-akoum-teeth",
                        ["Akoum Warrior", "Akoum Teeth"],
                        B,
                        Hand,
                    )
                } else {
                    add(&mut g, "Forest", A, Hand)
                };
                let k = g.object(y).unwrap().stable_id;
                if b {
                    dm.targets = vec![P(B)];
                    dm.ids = vec![y];
                    enter(&mut g, &c.def, A);
                    gather(&mut g, &mut dm, 1);
                } else {
                    permanent(&mut g, c);
                    let q = part(&mut g, A, Step::Upkeep);
                    put(&mut g, &mut dm, q, 1);
                }
                resolve(&mut g, &mut dm);
                if b {
                    g.next_turn();
                }
                mainphase(&mut g);
                g.turn.priority_player = Some(p);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.object(y).unwrap().zone, Exile);
                let a = ironsmith::compute_legal_actions(&g, p).unwrap();
                assert!(
                    a.contains(&LegalAction::PlayLand { land_id: y })
                        || a.contains(&LegalAction::PlayLandBackFace { land_id: y })
                );
            }
            19999 => {
                permanent(&mut g, c);
                library(&mut g, A, 2);
                let y = enter(&mut g, &named("Cursed Courtier"), A);
                gather(&mut g, &mut dm, 1);
                change(
                    &mut g,
                    y,
                    Modification::AddAbility(if alt {
                        StaticAbility::shroud()
                    } else {
                        StaticAbility::hexproof()
                    }),
                );
                resolve(&mut g, &mut dm);
                assert_eq!(g.calculated_power(y), Some(1));
                attack(&mut g, &[y]);
                blockers(&mut g, &[]);
                let q = combat_hit(&mut g);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
            }
            20009 => {
                library(&mut g, A, 5);
                let x = permanent(&mut g, c);
                play(&mut g, Effect::create_tokens(named("Sol Ring"), 1));
                let t = token(&g);
                if alt {
                    kill(&mut g, t);
                }
                ability(&mut g, x, 0, vec![]);
                play(&mut g, Effect::create_tokens(named("Grizzly Bears"), 2));
                resolve(&mut g, &mut dm);
                assert_eq!(dm.offered.len(), 3);
                assert_eq!(hand(&g, A), 1);
            }
            20021 | 20025 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Grizzly Bears", A, BF);
                let d = c.id == 20021;
                if d {
                    g.record_completed_dungeon(A, "Lost Mine of Phandelver");
                    assert_eq!(g.completed_different_dungeon_names_count(A), 1);
                    g.refresh_continuous_state().unwrap();
                }
                ability(&mut g, x, 2, vec![]);
                resolve(&mut g, &mut dm);
                assert!(
                    g.object_has_ability(y, &StaticAbility::trample())
                        && g.object_has_ability(y, &StaticAbility::haste())
                );
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_power(y), Some(if d { 4 } else { 2 }));
                if d {
                    g.record_completed_dungeon(A, "Lost Mine of Phandelver");
                    g.refresh_continuous_state().unwrap();
                    assert_eq!(g.current_power(y), Some(4));
                    g.record_completed_dungeon(A, "Tomb of Annihilation");
                    g.refresh_continuous_state().unwrap();
                    assert_eq!(g.current_power(y), Some(6));
                }
            }
            20030 => {
                let x = permanent(&mut g, c);
                play(
                    &mut g,
                    Effect::create_token_copy(ChooseSpec::SpecificObject(x)),
                );
                let legends = ironsmith::rules::state_based::get_legend_rule_specs(&g);
                assert_eq!(legends.len(), 1);
                assert!(legends[0].1.legends.contains(&x));
                ironsmith::rules::state_based::apply_legend_rule_choice(&mut g, x).unwrap();
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert!(g.object(x).is_some());
                assert_eq!(tokens(&g), 0);
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(tokens(&g), 1);
            }
            20036 => {
                let y = add(&mut g, "Grizzly Bears", A, BF);
                let z = add(&mut g, "Hill Giant", B, BF);
                let x = enter(&mut g, &c.def, A);
                gather(&mut g, &mut dm, 1);
                dm.mode = Some(usize::from(alt));
                dm.ids = vec![y, z];
                resolve(&mut g, &mut dm);
                assert_eq!(g.counter_count(x, PLUS), if alt { 2 } else { 0 });
                assert_eq!(g.current_controller(z), Some(if alt { B } else { A }));
            }
            _ => unreachable!(),
        }
    }
}
fn late(c: &Case) {
    for alt in [false, true] {
        let (mut g, mut dm) = setup(c);
        match c.id {
            20051 => {
                permanent(&mut g, c);
                library(&mut g, A, 3);
                for i in 0..2 {
                    let x = add(&mut g, "Llanowar Elves", A, BF);
                    g.remove_summoning_sickness(x);
                    let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x)).unwrap();
                    act(&mut g, A, a, &mut dm).unwrap();
                    if g.stack.is_empty() {
                        gather(&mut g, &mut dm, 1 - i);
                    }
                    if i == 0 {
                        resolve(&mut g, &mut dm);
                    }
                    assert!(g.stack.is_empty());
                    assert_eq!(hand(&g, A), 1);
                }
            }
            20069 | 20070 | 20121 => {
                if c.id != 20121 {
                    let n = if c.id == 20069 { 2 } else { 3 };
                    let x = g.create_object_from_definition(&c.def, if n == 2 { B } else { A }, BF);
                    let y = add(&mut g, "Grizzly Bears", A, GY);
                    let k = g.object(y).unwrap().stable_id;
                    let mut q = TriggerQueue::new();
                    ironsmith::game_loop::add_lore_counters_and_check_chapters(
                        &mut g, x, n, &mut q,
                    )
                    .unwrap();
                    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                    q.entries.retain(|e| {
                        e.source == x
                            && e.ability
                                .trigger
                                .saga_chapters()
                                .is_some_and(|ns| ns.contains(&n))
                    });
                    dm.targets = vec![O(y)];
                    put(&mut g, &mut dm, q, 1);
                    dm.last = alt;
                    resolve(&mut g, &mut dm);
                    if n == 3 {
                        let z = g.find_object_by_stable_id(k).unwrap();
                        assert_eq!(g.object(z).unwrap().zone, BF);
                        assert_eq!(
                            g.counter_count(z, if alt { CounterType::Loyalty } else { PLUS }),
                            1
                        );
                        continue;
                    }
                    add(&mut g, "Goblin Electromancer", A, BF);
                    fund(&mut g, "2u");
                } else {
                    for _ in 0..2 {
                        let t = add(&mut g, "Island", A, BF);
                        g.add_counters(t, CounterType::Flood, 1).unwrap();
                        g.tap(t);
                    }
                    permanent(&mut g, c);
                    add(&mut g, "Sphere of Resistance", B, BF);
                    fund(&mut g, "1");
                }
                dm.targets.clear();
                let y = add(&mut g, "Divination", A, Hand);
                if let Some(a) = cast(&g, y) {
                    let mut h = g.clone();
                    assert!(
                        act(&mut h, A, a, &mut Plan::default()).is_err() || h.stack.is_empty(),
                        "Divination cast with one mana too little"
                    );
                }
                fund(&mut g, "1");
                // The chapter option selector can choose Cancel in a later
                // payment prompt. Use a fresh player for the actual cast.
                cast_now(&mut g, y, &mut Plan::default());
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                assert_eq!(
                    ironsmith::UnifiedObjectSnapshot::from_object(
                        g.object(g.stack[0].object_id).unwrap(),
                        &g
                    )
                    .mana_value(),
                    3
                );
            }
            20072 => {
                let x = permanent(&mut g, c);
                let t = add(&mut g, "Grizzly Bears", A, BF);
                ability(&mut g, x, 0, vec![O(t)]);
                dm.last = alt;
                resolve(&mut g, &mut dm);
                assert_eq!(g.counter_count(t, PLUS), 1);
                assert_eq!(
                    g.counter_count(
                        t,
                        if alt {
                            CounterType::Vigilance
                        } else {
                            CounterType::Flying
                        }
                    ),
                    1
                );
            }
            20078 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Sol Ring", A, BF);
                let z = add(&mut g, "Forest", B, BF);
                play(&mut g, Effect::create_tokens(named("Grizzly Bears"), 1));
                ability(&mut g, x, 2, vec![]);
                resolve(&mut g, &mut dm);
                assert!(
                    g.battlefield.contains(&x)
                        && g.battlefield.contains(&z)
                        && !g.battlefield.contains(&y)
                );
                assert_eq!(tokens(&g), 1);
            }
            20091 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Grizzly Bears", A, BF);
                ability(&mut g, x, 2, vec![]);
                resolve(&mut g, &mut dm);
                if alt {
                    dmg(&mut g, x, B, ChooseSpec::SpecificObject(y), 3);
                } else {
                    play(&mut g, Effect::destroy(ChooseSpec::SpecificObject(y)));
                }
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert!(g.battlefield.contains(&y));
                g.push_to_stack(StackEntry::ability(y, A, vec![Effect::sacrifice_source()]));
                resolve(&mut g, &mut dm);
                assert!(!g.battlefield.contains(&y));
            }
            20097 => {
                let x = enter(&mut g, &c.def, A);
                let k = g.object(x).unwrap().stable_id;
                activate(&mut g, x, &mut dm);
                resolve(&mut g, &mut dm);
                assert!(available(&g, x).is_none());
                kill(&mut g, x);
                for _ in 0..4 {
                    add(&mut g, "Forest", A, GY);
                }
                fund(&mut g, "4ww");
                let t = g.find_object_by_stable_id(k).unwrap();
                cast_now(&mut g, t, &mut dm);
                resolve(&mut g, &mut dm);
                let r = g.find_object_by_stable_id(k).unwrap();
                assert_ne!(x, r);
                activate(&mut g, r, &mut dm);
                assert_eq!(g.stack.len(), 1);
            }
            20146 => {
                let x = permanent(&mut g, c);
                attack(&mut g, &[x]);
                add(&mut g, "Forest", A, Hand);
                fund(&mut g, "1");
                activate(&mut g, x, &mut dm);
                resolve(&mut g, &mut dm);
                assert_eq!(g.current_name(x).as_deref(), Some("Insidious Mist"));
                let q = blockers(&mut g, &[]);
                put(&mut g, &mut dm, q, 1);
                fund(&mut g, "2b");
                dm.no = alt;
                resolve(&mut g, &mut dm);
                combat_hit(&mut g);
                assert_eq!(g.player(B).unwrap().life, if alt { 20 } else { 16 });
            }
            20148 => {
                add(&mut g, "Welcoming Vampire", A, BF);
                add(&mut g, "Glorious Anthem", A, BF);
                library(&mut g, A, 2);
                enter(&mut g, &c.def, A);
                gather(&mut g, &mut dm, 1);
                fund(&mut g, "2");
                resolve(&mut g, &mut dm);
                assert_eq!(g.calculated_power(token(&g)), Some(3));
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
            }
            20155 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Forest", A, Library);
                let k = g.object(y).unwrap().stable_id;
                dm.ids.push(y);
                let z = add(
                    &mut g,
                    if alt {
                        "Llanowar Elves"
                    } else {
                        "Grizzly Bears"
                    },
                    A,
                    BF,
                );
                dm.ids.push(z);
                activate(&mut g, x, &mut dm);
                resolve(&mut g, &mut dm);
                kill(&mut g, z);
                let land = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&land));
                assert_eq!(g.is_tapped(land), !alt);
            }
            20165 => {
                let x = permanent(&mut g, c);
                let t = add(&mut g, "Llanowar Elves", if alt { A } else { B }, BF);
                assert_eq!(g.calculated_power(x), Some(2));
                assert_eq!(g.calculated_power(t), Some(if alt { 2 } else { 1 }));
                ability(&mut g, x, 0, vec![]);
                resolve(&mut g, &mut dm);
                assert_eq!(
                    g.player(A)
                        .unwrap()
                        .mana_pool
                        .amount(ironsmith::ManaSymbol::Green),
                    if alt { 2 } else { 1 }
                );
            }
            20167 => {
                let x = permanent(&mut g, c);
                let t = add(&mut g, "Forest", A, BF);
                ability(&mut g, x, 0, vec![O(t)]);
                if alt {
                    kill(&mut g, x);
                }
                resolve(&mut g, &mut dm);
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert_eq!(g.battlefield.contains(&t), !alt);
                if !alt {
                    assert_eq!(g.calculated_power(t), Some(1));
                }
            }
            20181 => {
                let x = permanent(&mut g, c);
                if alt {
                    add(&mut g, "Llanowar Elves", A, GY);
                }
                activate(&mut g, x, &mut dm);
                assert!(!g.battlefield.contains(&x));
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().life, if alt { 22 } else { 21 });
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        ..=19755 => early(c),
        19772..=20036 => middle(c),
        _ => late(c),
    }
}
