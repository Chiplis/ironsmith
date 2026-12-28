//! Individual Squall through Stolen Goods rulings and paired controls.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library as Lib};
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker,
    Effect, LegalAction, ManaCost, StackEntry, StaticAbility as SA, Step, Subtype, Target,
    TriggerQueue, Until,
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
use ironsmith::{decision::BlockerDeclaration, game_loop::apply_multiplayer_blocker_declarations};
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
fn deal(g: &mut GameState) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let ev = ironsmith::execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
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
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    refresh(g)
}
fn attack_one(g: &mut GameState, x: ObjectId) -> TriggerQueue {
    attack(g, &[(x, At::Player(B))]).unwrap()
}
fn hits(q: &TriggerQueue, s: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == s).count()
}
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut co = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|&(blocker, blocking)| BlockerDeclaration { blocker, blocking })
        .collect::<Vec<_>>();
    apply_multiplayer_blocker_declarations(g, &mut co, &mut q, &ds).unwrap();
    g.combat = Some(co);
    g.refresh_continuous_state().unwrap();
    q
}
use ironsmith::decisions::context::{DistributeContext, PartitionContext, ViewCardsContext};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    ts: Vec<Target>,
    skip: bool,
    seat: Option<PlayerId>,
    chosen: Vec<ObjectId>,
    prompt: Vec<PlayerId>,
    views: Vec<ObjectId>,
    parts: Vec<Vec<ObjectId>>,
    x: u32,
    split: Option<ObjectId>,
    private: bool,
    token: bool,
    key: Option<ironsmith::ids::StableId>,
    name: Option<String>,
    choices: usize,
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
    fn decide_text(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::TextInputContext,
    ) -> String {
        self.name.clone().unwrap_or_else(|| "Elf".to_owned())
    }

    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.prompt.push(c.player);
        assert!(self.prompt.len() < 20);
        !self.skip && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.prompt.push(c.player);
        assert!(self.prompt.len() < 20);
        let mut v = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect::<Vec<_>>();
        if self.skip && !c.alternatives.is_empty() {
            let a = c
                .alternatives
                .iter()
                .find(|a| a.min == 1 && !a.candidates.is_empty())
                .unwrap();
            return vec![a.candidates[0]];
        }
        if self.token {
            self.chosen = v
                .iter()
                .copied()
                .filter(|&x| {
                    g.current_has_subtype(x, Subtype::Homunculus)
                        && g.object(x).unwrap().kind == ironsmith::ObjectKind::Token
                })
                .collect();
        }
        if let Some(k) = self.key {
            self.chosen = vec![g.find_object_by_stable_id(k).unwrap()];
        }
        v.sort_by_key(|x| {
            self.chosen
                .iter()
                .position(|z| z == x)
                .unwrap_or(usize::MAX)
        });
        v.truncate(if self.skip {
            c.min
        } else {
            c.max.unwrap_or(v.len())
        });
        v
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.ts.is_empty() {
            return First.decide_targets(g, c);
        }
        c.requirements
            .iter()
            .map(|r| {
                let t = self.ts.remove(0);
                assert!(r.legal_targets.contains(&t));
                t
            })
            .collect()
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_distribute(&mut self, _: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        assert_eq!(c.total, self.x);
        vec![(O(self.split.unwrap()), self.x)]
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.choices += 1;
        assert!(self.choices < 20);
        if let Some(p) = self.seat {
            if !c.player_choices.is_empty() {
                return vec![c.player_choices.iter().position(|&y| y == p).unwrap()];
            }
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == g.player(p).unwrap().name.to_string())
            {
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        self.parts.push(c.cards.iter().map(|x| x.0).collect());
        vec![]
    }
    fn view_cards(&mut self, _: &GameState, p: PlayerId, ids: &[ObjectId], c: &ViewCardsContext) {
        if self.private && !ids.is_empty() {
            assert_eq!(p, A);
            assert!(!c.public);
        }
        self.views.extend(ids);
    }
}
fn turn(g: &mut GameState, p: PlayerId) {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p)
}
fn sba(g: &mut GameState) {
    ironsmith::apply_state_based_actions(g).unwrap();
    refresh(g)
}
fn own(g: &mut GameState, x: ObjectId, p: PlayerId) {
    change(g, x, Modification::ChangeController(p));
    assert_eq!(g.current_controller(x), Some(p))
}
fn triggered(g: &mut GameState, s: ObjectId, n: usize) {
    let q = drain(g);
    check(g, q, s, n)
}
fn pow(g: &GameState, x: ObjectId) -> i32 {
    g.current_power(x).unwrap()
}
fn can(g: &GameState, x: ObjectId, y: ObjectId) -> bool {
    ironsmith::can_block(g.object(x).unwrap(), g.object(y).unwrap(), g)
}
fn last(g: &GameState) -> ObjectId {
    *g.battlefield.last().unwrap()
}
fn alt(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a, LegalAction::CastSpell{spell_id,casting_method:ironsmith::CastingMethod::Alternative(_),..}if *spell_id==id))
}
fn squad(c: &Case) {
    let mut dm = Pick::default();
    let mut g = game();
    match c.id {
        62138 => {
            let x = body(&mut g, A);
            cast(&mut g, &c.def, vec![]);
            dm.x = 3;
            pop(&mut g, &mut dm);
            let s = *g.battlefield.iter().find(|&&i| i != x).unwrap();
            let choices = g.numeric_choice_memory(s);
            assert_eq!(choices.len(), 1);
            assert_eq!(choices.values().next().unwrap().number, 3);
            let q = attack_one(&mut g, x);
            check(&mut g, q, s, 1);
            g.add_counters(s, PLUS, 2).unwrap();
            let n = pow(&g, s);
            kill(&mut g, s);
            resolve(&mut g, true);
            assert_eq!(life(&g, B), 20 - n);
        }
        62159 | 62161 => {
            for black in [false, true] {
                let mut g = game();
                let x = body(&mut g, A);
                announce(&mut g, &c.def, if black { "br" } else { "1r" }, &mut dm);
                resolve(&mut g, true);
                let s = last(&g);
                let q = drain(&mut g);
                dm = Pick::aim(O(x));
                dm.x = if c.id == 62161 { 0 } else { 1 };
                fund(&mut g, "b");
                let n = hits(&q, s);
                assert!(n >= 1);
                watch(&mut g, q, s, n, &mut dm);
                while !g.stack.is_empty() {
                    pop(&mut g, &mut dm)
                }
                assert_eq!(pow(&g, x), 3 + dm.x as i32);
                assert_eq!(g.battlefield.contains(&s), black);
            }
        }
        62164 => {
            let mut g = multi();
            let s = real(&mut g, c);
            let q = attack_one(&mut g, s);
            check(&mut g, q, s, 1);
            dm.seat = Some(C);
            pop(&mut g, &mut dm);
            let x = last(&g);
            assert!(g.is_tapped(x) && g.current_has_subtype(x, Subtype::Goblin));
            assert!(
                g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|a| a.creature == x && a.target == At::Player(C))
            );
        }
        62174 => {
            let id = g.create_object_from_definition(&c.def, A, Hand);
            fund(&mut g, "2w");
            assert!(at(&g, A, id).is_none());
            let x = body(&mut g, B);
            play(&mut g, A, id, &mut Pick::aim(O(x)));
            resolve(&mut g, true);
            let s = last(&g);
            triggered(&mut g, s, 1);
            resolve(&mut g, true);
            assert_eq!(count(&g, A, Subtype::Vampire), 1);
            assert_eq!(pow(&g, x), 4);
        }
        62180 => {
            for gone in [true, false] {
                let mut g = game();
                let s = real(&mut g, c);
                let x = body(&mut g, A);
                if gone {
                    kill(&mut g, s)
                }
                fund(&mut g, "1");
                kill(&mut g, x);
                triggered(&mut g, s, usize::from(!gone));
                if !gone {
                    resolve(&mut g, true)
                }
                assert_eq!(hand(&g, A), usize::from(!gone))
            }
        }
        62181 => {
            let s = real(&mut g, c);
            let x = typed(&mut g, B, Subtype::Squirrel);
            stage(&mut g, s, true, 1, vec![]);
            let y = typed(&mut g, A, Subtype::Squirrel);
            assert_eq!((pow(&g, x), pow(&g, y)), (4, 3));
        }
        62194 => {
            let s = real(&mut g, c);
            let x = body(&mut g, B);
            let y = body(&mut g, A);
            body(&mut g, A);
            fund(&mut g, "1r");
            play(&mut g, A, s, &mut Pick::aim(O(x)));
            assert!(!g.battlefield.contains(&s));
            kill(&mut g, y);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(x), 1);
        }
        62197 => {
            let s = real(&mut g, c);
            let x = body(&mut g, A);
            attach(&mut g, s, x);
            let q = attack_one(&mut g, x);
            check(&mut g, q, s, 1);
            resolve(&mut g, true);
            let y = last(&g);
            assert!(g.current_has_subtype(y, Subtype::Forest));
            cast(&mut g, &named("Spreading Seas"), vec![O(y)]);
            resolve(&mut g, true);
            assert!(
                g.current_has_subtype(y, Subtype::Island)
                    && g.current_has_subtype(y, Subtype::Dryad)
                    && !g.current_has_subtype(y, Subtype::Forest)
            );
        }
        62198 => {
            let x = place(&mut g, A, &named("River Boa"));
            let y = body(&mut g, B);
            place(&mut g, B, &named("Island"));
            attack_one(&mut g, x);
            assert!(!can(&g, x, y));
            real(&mut g, c);
            refresh(&mut g);
            assert!(can(&g, x, y));
            assert!(g.object_has_ability(x, &SA::landwalk(Subtype::Island)));
        }
        62230 => {
            for leave in [false, true] {
                let mut g = game();
                for z in [Lib, Hand, GY] {
                    g.create_object_from_definition(&named("Grizzly Bears"), B, z);
                }
                cast(&mut g, &c.def, vec![P(B)]);
                let mut d = Pick {
                    skip: leave,
                    name: Some("Grizzly Bears".into()),
                    ..Default::default()
                };
                pop(&mut g, &mut d);
                assert_eq!(g.exile.len(), if leave { 0 } else { 3 });
            }
        }
        62282 => {
            let x = g.create_object_from_definition(&c.def, A, Hand);
            card(&mut g, A, GY);
            fund(&mut g, "1w");
            assert!(alt(&g, x).is_some());
            turn(&mut g, B);
            g.turn.priority_player = Some(A);
            assert!(alt(&g, x).is_none());
        }
        62316 => {
            let x = typed(&mut g, A, Subtype::Human);
            let z = typed(&mut g, B, Subtype::Goblin);
            cast(&mut g, &c.def, vec![]);
            resolve(&mut g, true);
            let y = typed(&mut g, A, Subtype::Human);
            assert_eq!(g.current_subtypes(x), g.current_subtypes(z));
            assert_ne!(g.current_subtypes(x), g.current_subtypes(y));
        }
        62319..=62321 => {
            let s = real(&mut g, c);
            if c.id == 62319 {
                place(&mut g, A, &named("Parallel Lives"));
            }
            if c.id == 62321 {
                let a = place(&mut g, A, &named("Domineer"));
                let e = place(&mut g, A, &named("Bonesplitter"));
                attach(&mut g, e, s);
                change(
                    &mut g,
                    s,
                    Modification::SetCardTypes(vec![CardType::Artifact, CardType::Creature]),
                );
                attach(&mut g, a, s);
                let q = attack_one(&mut g, s);
                check(&mut g, q, s, 1);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.len(), 5);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&x| g.object(x).unwrap().name == "Domineer")
                        .count(),
                    1
                );
            } else {
                let q = attack_one(&mut g, s);
                check(&mut g, q, s, 1);
                resolve(&mut g, true);
                let y = last(&g);
                assert_eq!(g.battlefield.len(), if c.id == 62319 { 4 } else { 2 });
                if c.id == 62320 {
                    own(&mut g, y, B);
                }
                sba(&mut g);
                let q = step(&mut g, A, Step::End);
                assert!(!q.entries.is_empty());
                let mut q = q;
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                while !g.stack.is_empty() {
                    resolve(&mut g, true)
                }
                assert_eq!(g.battlefield.len(), 2);
                assert_eq!(g.battlefield.contains(&y), c.id == 62320);
            }
        }
        62322 | 62323 => {
            fill(&mut g, 3);
            let x = g.create_object_from_definition(&c.def, A, Hand);
            fund(&mut g, "3r");
            let a = alt(&g, x).unwrap();
            act(&mut g, A, a, &mut dm).unwrap();
            resolve(&mut g, true);
            let s = last(&g);
            assert!(g.object_has_ability(s, &SA::haste()));
            if c.id == 62322 {
                extra(
                    &mut g,
                    s,
                    Effect::create_token_copy(ChooseSpec::SpecificObject(s)),
                );
                let y = last(&g);
                assert_ne!(s, y);
                assert!(!g.object_has_ability(y, &SA::haste()));
                let mut h = g.clone();
                kill(&mut h, y);
                triggered(&mut h, y, 0);
                let mut q = step(&mut g, A, Step::End);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                resolve(&mut g, true);
                assert!(g.battlefield.contains(&y) && !g.battlefield.contains(&s));
            } else {
                kill(&mut g, s);
            }
            triggered(&mut g, s, 1);
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 1);
        }
        _ => unreachable!(),
    }
}
fn combat(g: &mut GameState) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    g.mark_combat_phase_started();
    refresh(g);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn opponent_spell(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let z = g.create_object_from_definition(d, B, Zone::Stack);
    g.push_to_stack(StackEntry::new(z, B));
    z
}
fn stars(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            62353 => {
                card(&mut g, B, Lib);
                let x = body(&mut g, A);
                let y = place(&mut g, A, &named("Ornithopter"));
                body(&mut g, B);
                let key = g.object(if yes { y } else { x }).unwrap().stable_id;
                let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
                paid.pay_times(
                    c.def
                        .optional_costs
                        .iter()
                        .position(|o| o.kind == ironsmith_core::OptionalCostKind::Gift)
                        .unwrap(),
                    1,
                );
                g.set_chosen_player(id, B);
                g.object_mut(id).unwrap().optional_costs_paid = paid;
                g.push_to_stack(StackEntry::new(id, A).with_chosen_player(Some(B)));
                assert!(g.stack[0].targets.is_empty());
                dm.chosen = vec![if yes { y } else { x }];
                dm.key = Some(key);
                pop(&mut g, &mut dm);
                assert_eq!(hand(&g, B), 1);
                assert_eq!(g.battlefield.len(), 1);
                assert_eq!(g.object(last(&g)).unwrap().stable_id, key);
            }
            62358 => {
                let s = real(&mut g, c);
                let x = body(&mut g, if yes { B } else { A });
                announce(&mut g, &named("Pacifism"), "w", &mut Pick::aim(O(x)));
                resolve(&mut g, true);
                let y = last(&g);
                assert_eq!(g.current_controller(y), Some(A));
                kill(&mut g, y);
                triggered(&mut g, s, 1);
                resolve(&mut g, true);
                assert_eq!(g.counter_count(s, PLUS), 1);
            }
            62370 => {
                let s = real(&mut g, c);
                let y = g.create_object_from_definition(&named("Pacifism"), A, GY);
                let x = body(&mut g, B);
                if yes {
                    change(&mut g, x, Modification::AddAbility(SA::shroud()));
                }
                let q = step(&mut g, A, Step::Upkeep);
                watch(&mut g, q, s, 1, &mut Pick::aim(O(y)));
                assert_eq!(g.stack[0].targets.len(), 1);
                dm.chosen = vec![x];
                pop(&mut g, &mut dm);
                assert_eq!(g.battlefield.len(), 3);
                assert!(!g.can_attack(x));
            }
            62373 => {
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                let s = real(&mut g, c);
                attach(&mut g, s, x);
                let t = real(&mut g, c);
                attach(&mut g, t, y);
                fill(&mut g, 4);
                g.create_object_from_definition(&named("Forest"), A, Hand);
                let q = attack_one(&mut g, x);
                check(&mut g, q, x, 1);
                if !yes {
                    exile(&mut g, t);
                }
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().library.len(), 4 - usize::from(yes));
                if yes {
                    exile(&mut g, t);
                }
                assert_eq!(count(&g, A, Subtype::Forest), usize::from(yes));
            }
            62387 | 62388 => {
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                let z = body(&mut g, A);
                let s = real(&mut g, c);
                let n = if c.id == 62387 {
                    real(&mut g, c);
                    2
                } else {
                    1
                };
                let mut q = combat(&mut g);
                assert_eq!(hits(&q, s), 1);
                assert_eq!(q.entries.len(), n);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                for _ in 0..n {
                    dm.chosen = if yes { vec![x, y, z] } else { vec![z, y, x] };
                    pop(&mut g, &mut dm);
                }
                let mut ps = [pow(&g, x), pow(&g, y), pow(&g, z)];
                ps.sort();
                assert_eq!(ps, [3, 3 + n as i32, 3 + 2 * n as i32]);
            }
            62401 => {
                let s = real(&mut g, c);
                let y = body(&mut g, B);
                let x = body(&mut g, A);
                extra(
                    &mut g,
                    x,
                    Effect::create_token_copy(ChooseSpec::SpecificObject(x)),
                );
                let z = last(&g);
                g.remove_summoning_sickness(z);
                assert!(!g.object_has_ability(z, &SA::flying()));
                attack_one(&mut g, z);
                assert!(!can(&g, z, y));
                if yes {
                    exile(&mut g, s);
                }
                assert_eq!(can(&g, z, y), yes);
            }
            62468 => {
                fill(&mut g, 4);
                cast(&mut g, &c.def, vec![]);
                resolve(&mut g, yes);
                assert_eq!(hand(&g, A), 1);
                assert!(g.stack.is_empty() && g.battlefield.is_empty());
                assert_eq!(
                    g.player(A).unwrap().library.len() + g.player(A).unwrap().graveyard.len(),
                    4
                );
            }
            62483 => {
                let x = place(&mut g, A, c.faces.last().unwrap());
                let y = body(&mut g, B);
                let n = pow(&g, x);
                change(
                    &mut g,
                    x,
                    Modification::ModifyPowerToughness {
                        power: -1 - n,
                        toughness: 0,
                    },
                );
                change(
                    &mut g,
                    y,
                    Modification::ModifyPowerToughness {
                        power: if yes { -4 } else { -3 },
                        toughness: 0,
                    },
                );
                attack_one(&mut g, x);
                assert_eq!(pow(&g, x), -1);
                assert_eq!(can(&g, x, y), yes);
            }
            62533 => {
                let t = opponent_spell(&mut g, &unit());
                let x = place(&mut g, A, &named("Merfolk of the Pearl Trident"));
                fill(&mut g, 2);
                cast(&mut g, &c.def, vec![O(t)]);
                if !yes {
                    kill(&mut g, x);
                }
                resolve(&mut g, true);
                assert!(g.stack.is_empty());
                assert_eq!(hand(&g, A), 0);
                assert_eq!(g.player(A).unwrap().library.len(), if yes { 1 } else { 2 });
            }
            62560 => {
                let s = real(&mut g, c);
                let x = body(&mut g, B);
                attack_one(&mut g, s);
                block(&mut g, &[(x, s)]);
                let e = entry(&g, s, true, 0, vec![O(x)]);
                g.push_to_stack(e);
                if yes {
                    g.add_counters(s, PLUS, 2).unwrap();
                }
                let n = g.current_toughness(s).unwrap();
                kill(&mut g, s);
                resolve(&mut g, true);
                assert_eq!(g.damage_on(x) as i32, n);
            }
            62576 => {
                let x = if yes {
                    place(&mut g, B, &named("Ornithopter"))
                } else {
                    resource(&mut g, B, BF, 2)
                };
                announce(&mut g, &c.def, "2uu", &mut Pick::aim(O(x)));
                resolve(&mut g, true);
                assert_eq!(g.current_controller(x), Some(A));
            }
            62590 => {
                g.create_object_from_definition(
                    &named(if yes { "Opt" } else { "Ornithopter" }),
                    A,
                    Lib,
                );
                card(&mut g, A, Lib);
                let s = enter(&mut g, A, &c.def);
                triggered(&mut g, s, 1);
                dm.skip = true;
                pop(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            }
            _ => unreachable!(),
        }
    }
}
fn steel(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            62607 => {
                let x = g.create_object_from_definition(&named("Stalwart Valkyrie"), A, Hand);
                card(&mut g, A, GY);
                fund(&mut g, "1w");
                let a = alt(&g, x).unwrap();
                act(&mut g, A, a, &mut dm).unwrap();
                resolve(&mut g, true);
                let y = last(&g);
                own(&mut g, y, B);
                let s = real(&mut g, c);
                attack_one(&mut g, s);
                block(&mut g, &[]);
                deal(&mut g);
                assert!(life(&g, B) < 20);
                let e = entry(&g, s, true, 1, vec![]).with_x(if yes { 4 } else { 2 });
                g.push_to_stack(e);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&y), !yes);
            }
            62615 => {
                let d = named("Ornithopter");
                let x = place(&mut g, B, &d);
                let z = opponent_spell(&mut g, &d);
                cast(&mut g, &c.def, vec![O(if yes { x } else { z })]);
                g.stack.last_mut().unwrap().chosen_modes = Some(vec![usize::from(yes)]);
                resolve(&mut g, true);
                assert_eq!(g.stack.len(), usize::from(yes));
                assert_eq!(g.battlefield.contains(&x), !yes);
                assert_eq!(hand(&g, B), usize::from(yes));
            }
            62623 => {
                let s = real(&mut g, c);
                let x = body(&mut g, A);
                let q = combat(&mut g);
                dm = Pick::aim(O(x));
                watch(&mut g, q, s, 1, &mut dm);
                assert_eq!(dm.choices, 0);
                assert_eq!(g.stack[0].targets.len(), 1);
                if !yes {
                    kill(&mut g, x);
                }
                pop(&mut g, &mut dm);
                assert_eq!(dm.choices > 0, yes);
                if yes {
                    assert!(
                        [SA::flying(), SA::vigilance(), SA::lifelink()]
                            .iter()
                            .any(|a| g.object_has_ability(x, a))
                    );
                }
            }
            62635 => {
                let s = real(&mut g, c);
                if yes {
                    let y = real(&mut g, c);
                    attack(&mut g, &[(s, At::Player(B)), (y, At::Player(B))]).unwrap();
                    assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 2);
                } else {
                    assert!(attack(&mut g, &[(s, At::Player(B))]).is_err());
                }
            }
            62644 => {
                let x = body(&mut g, A);
                let y = typed(&mut g, A, if yes { Subtype::Mount } else { Subtype::Elf });
                attack_one(&mut g, x);
                announce(&mut g, &c.def, "w", &mut Pick::aim(O(x)));
                kill(&mut g, y);
                resolve(&mut g, true);
                assert_eq!(g.damage_on(x), if yes { 4 } else { 2 });
            }
            62650 => {
                for _ in 0..2 {
                    announce(&mut g, &named("Ornithopter"), "", &mut dm);
                    resolve(&mut g, true);
                }
                let s = real(&mut g, c);
                let t = announce(
                    &mut g,
                    &named(if yes { "Opt" } else { "Consider" }),
                    "u",
                    &mut dm,
                );
                let n = g.turn_store.turn_history.total_spells_cast_this_turn();
                assert_eq!(n, 3);
                play(&mut g, A, s, &mut Pick::aim(O(t)));
                resolve(&mut g, false);
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.turn_store.turn_history.total_spells_cast_this_turn(), n);
                triggered(&mut g, s, 0);
            }
            62657 => {
                fill(&mut g, 1);
                let x = typed(&mut g, A, Subtype::Vampire);
                cast(&mut g, &c.def, vec![P(B)]);
                if yes {
                    typed(&mut g, A, Subtype::Vampire);
                } else {
                    kill(&mut g, x);
                }
                resolve(&mut g, true);
                assert_eq!(life(&g, B), if yes { 18 } else { 20 });
                assert_eq!(hand(&g, A), 1);
            }
            62659 => {
                let s = real(&mut g, c);
                assert_eq!(g.current_colors(s), Some(ironsmith::ColorSet::COLORLESS));
                fund(&mut g, "3br");
                let p = if yes { B } else { A };
                play(&mut g, A, s, &mut Pick::aim(P(p)));
                resolve(&mut g, true);
                assert_eq!(life(&g, p), 18);
                assert!(g.is_tapped(s));
            }
            62703 | 62704 => {
                let t = if c.id == 62703 {
                    Some(resource(&mut g, if yes { A } else { B }, BF, 2))
                } else {
                    None
                };
                announce(&mut g, &c.def, "uu", &mut dm);
                resolve(&mut g, true);
                let s = last(&g);
                let mut q = drain(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                if let Some(x) = t {
                    resolve(&mut g, false);
                    assert!(!g.battlefield.contains(&x));
                    assert_eq!(hand(&g, if yes { A } else { B }), 1);
                }
                assert!(g.stack.is_empty() && g.battlefield.contains(&s));
            }
            62716 | 62718 => {
                let x = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "u");
                let y = body(&mut g, A);
                if c.id == 62718 {
                    if yes {
                        attack_one(&mut g, y);
                        block(&mut g, &[]);
                        deal(&mut g);
                        assert_eq!(life(&g, B), 17);
                    } else {
                        fill(&mut g, 1);
                        g.turn.phase = Phase::Beginning;
                        g.turn.step = Some(Step::Draw);
                        ironsmith::turn::execute_draw_step(&mut g).unwrap();
                        assert_eq!(hand(&g, A), 2);
                    }
                    assert!(at(&g, A, x).is_none());
                }
                if yes {
                    let z = place(&mut g, B, &named("Prodigal Sorcerer"));
                    let e = entry(&g, z, true, 0, vec![P(A)]);
                    g.push_to_stack(e);
                } else {
                    let z = enter(&mut g, B, &named("Elvish Visionary"));
                    triggered(&mut g, z, 1);
                }
                play(&mut g, A, x, &mut dm);
                resolve(&mut g, true);
                assert!(g.stack.is_empty());
                assert_eq!(life(&g, A), 20);
            }
            62740 => {
                let s = real(&mut g, c);
                let n = g.current_toughness(s).unwrap();
                for _ in 0..n - 1 {
                    card(&mut g, A, Hand);
                }
                fill(&mut g, 2);
                assert_eq!(g.current_toughness(s), Some(1));
                cast(
                    &mut g,
                    &named(if yes {
                        "Faithless Looting"
                    } else {
                        "Careful Study"
                    }),
                    vec![],
                );
                resolve(&mut g, true);
                sba(&mut g);
                assert_eq!(g.current_toughness(s), Some(1));
                assert!(g.battlefield.contains(&s));
            }
            62744 => {
                let x = place(&mut g, B, &named("Ornithopter"));
                let s = enter(&mut g, A, &c.def);
                let q = drain(&mut g);
                dm = Pick::aim(O(x));
                watch(&mut g, q, s, 1, &mut dm);
                assert_eq!(g.stack[0].targets.len(), 1);
                assert!(dm.prompt.is_empty());
                resolve(&mut g, yes);
                assert_eq!(g.battlefield.contains(&x), !yes);
            }
            _ => unreachable!(),
        }
    }
}
fn stitch(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            62787 => {
                let x = body(&mut g, A);
                if yes {
                    g.add_counters(x, PLUS, 1).unwrap();
                }
                cast(&mut g, &c.def, vec![]);
                g.stack[0].chosen_modes = Some(vec![1]);
                resolve(&mut g, true);
                assert!(!g.object_has_ability(x, &SA::lifelink()));
                attack_one(&mut g, x);
                block(&mut g, &[]);
                let n = pow(&g, x);
                let q = deal(&mut g);
                assert_eq!(life(&g, A), 20);
                assert_eq!(life(&g, B), 20 - n);
                check(&mut g, q, x, 1);
                resolve(&mut g, true);
                assert_eq!(life(&g, A), 20 + n);
            }
            62805 => {
                fill(&mut g, 6);
                let y = body(&mut g, A);
                let s = enter(&mut g, A, &c.def);
                triggered(&mut g, s, 1);
                if yes {
                    body(&mut g, A);
                } else {
                    exile(&mut g, y);
                }
                resolve(&mut g, true);
                assert_eq!(hand(&g, A), 1);
                assert_eq!(g.player(A).unwrap().library.len(), if yes { 3 } else { 5 });
                assert_eq!(
                    g.player(A).unwrap().graveyard.len(),
                    if yes { 2 } else { 0 }
                );
            }
            62810 => {
                let x = card(&mut g, A, GY);
                for _ in 0..5 {
                    card(&mut g, A, GY);
                }
                cast(&mut g, &c.def, vec![O(x)]);
                if yes {
                    card(&mut g, A, GY);
                }
                resolve(&mut g, true);
                assert_eq!(g.battlefield.len(), usize::from(yes));
                assert_eq!(hand(&g, A), usize::from(!yes));
            }
            62813 => {
                if yes {
                    place(&mut g, A, &named("Rest in Peace"));
                }
                let s = real(&mut g, c);
                for p in [A, B] {
                    for _ in 0..3 {
                        card(&mut g, p, Lib);
                    }
                }
                stage(&mut g, s, true, 0, vec![]);
                let t = last(&g);
                assert!(g.current_has_subtype(t, Subtype::Zombie));
                assert_eq!(pow(&g, t), if yes { 0 } else { 6 });
                assert_eq!(g.exile.len(), if yes { 6 } else { 2 });
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&t), !yes);
            }
            62814 | 62815 => {
                let s = real(&mut g, c);
                let w = place(&mut g, A, &named("Soul Warden"));
                let x = body(&mut g, A);
                let e = entry(&g, s, true, 0, vec![]);
                g.push_to_stack(e);
                dm.token = yes;
                dm.chosen = vec![x];
                pop(&mut g, &mut dm);
                assert_eq!(g.battlefield.contains(&x), yes);
                assert!(g.battlefield.contains(&s));
                assert_eq!(count(&g, A, Subtype::Homunculus), 1 + usize::from(!yes));
                assert_eq!(life(&g, A), 20);
                triggered(&mut g, w, 1);
                resolve(&mut g, true);
                assert_eq!(life(&g, A), 21);
            }
            62827 => {
                for _ in 0..if yes { 3 } else { 2 } {
                    resource(&mut g, A, BF, 1);
                }
                let t = opponent_spell(&mut g, &unit());
                let x = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "uu");
                assert_eq!(at(&g, A, x).is_some(), yes);
                if !yes {
                    fund(&mut g, "1");
                }
                play(&mut g, A, x, &mut Pick::aim(O(t)));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                resolve(&mut g, true);
                assert!(g.stack.is_empty());
            }
            62835 | 62836 | 62838 | 62839 => {
                let z = if c.id == 62835 {
                    None
                } else {
                    let x = g.create_object_from_definition(
                        &named(if c.id == 62836 && yes {
                            "Terror"
                        } else {
                            "Grizzly Bears"
                        }),
                        B,
                        Lib,
                    );
                    Some(g.object(x).unwrap().stable_id)
                };
                let n = if yes { 2 } else { 1 };
                for _ in 0..n {
                    g.create_object_from_definition(&named("Island"), B, Lib);
                }
                cast(&mut g, &c.def, vec![P(B)]);
                resolve(&mut g, true);
                assert!(g.player(B).unwrap().library.is_empty());
                assert_eq!(g.exile.len(), n + usize::from(z.is_some()));
                if let Some(k) = z {
                    let x = g.find_object_by_stable_id(k).unwrap();
                    assert!(g.exile.contains(&x));
                    if c.id == 62836 {
                        assert_eq!(at(&g, A, x).is_none(), yes);
                        g.next_turn();
                        assert!(g.exile.contains(&x));
                    } else {
                        if c.id == 62839 {
                            g.turn.phase = Phase::Combat;
                            g.turn.step = Some(Step::DeclareAttackers);
                            assert!(at(&g, A, x).is_none());
                            g.turn.phase = Phase::NextMain;
                            g.turn.step = None;
                        }
                        play(&mut g, A, x, &mut dm);
                        assert_eq!(g.exile.len(), n);
                        resolve(&mut g, true);
                        assert_eq!(g.current_controller(last(&g)), Some(A));
                    }
                } else {
                    assert!(g.stack.is_empty());
                    assert!(g.exile.iter().all(|&x| at(&g, A, x).is_none()));
                }
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "squad" => squad(c),
        "stars" => stars(c),
        "steel" => steel(c),
        "stitch" => stitch(c),
        _ => unreachable!(),
    }
}
