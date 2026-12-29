//! Individual Stone through Summon rulings and paired controls.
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
    let route = name
        .to_ascii_lowercase()
        .replace(",", "")
        .replace([' ', '\''], "-");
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
    batch: Vec<Target>,
    parts2: Vec<(Target, u32)>,
    asked: Vec<PlayerId>,
    legal: Vec<Target>,
    prefer: String,
    reverse: bool,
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
        self.asked.push(c.player);
        self.prompt.push(c.player);
        assert!(self.prompt.len() < 20);
        !self.skip && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.asked.push(c.player);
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
        self.asked.push(c.player);
        self.legal.extend(
            c.requirements
                .iter()
                .flat_map(|r| r.legal_targets.iter().copied()),
        );
        if !self.batch.is_empty() {
            return self.batch.clone();
        }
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
        if !self.parts2.is_empty() {
            assert_eq!(c.total, 3);
            return self.parts2.clone();
        }
        assert_eq!(c.total, self.x);
        vec![(O(self.split.unwrap()), self.x)]
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.asked.push(c.player);
        self.choices += 1;
        if !self.prefer.is_empty()
            && let Some(o) = c.options.iter().find(|o| {
                o.legal
                    && o.description
                        .to_lowercase()
                        .contains(&self.prefer.to_lowercase())
            })
        {
            return vec![o.index];
        }
        if self.reverse && c.description.to_lowercase().contains("replacement") {
            return vec![c.options.iter().rev().find(|o| o.legal).unwrap().index];
        }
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
fn mismatch(c: &Case) {
    for early in [false, true] {
        let mut g = game();
        if c.id == 62143 {
            fill(&mut g, 12);
            for _ in 0..12 {
                card(&mut g, B, Lib);
            }
            g.turn_store.turns_taken.insert(A, 7);
            g.restart_game(A, &[]);
            assert!(g.turns_taken_by(A) <= 1);
        }
        let n = if early { 2 } else { 4 };
        g.turn_store.turns_taken.insert(A, n);
        g.turn_store.turns_taken.insert(B, 1);
        g.turn.turn_number = 5;
        let p = if c.id == 62141 { B } else { A };
        turn(&mut g, p);
        let x = enter(&mut g, A, &c.def);
        assert!(g.current_is_creature(x) && !g.is_tapped(x));
        let y = enter(&mut g, A, &named("Starting Town"));
        assert!(g.current_has_subtype(y, Subtype::Town));
        assert_eq!(g.is_tapped(y), p != A || n > 3);
    }
    assert!(c.scenario.starts_with("unsupported:"));
}
fn all(g: &mut GameState, mut q: TriggerQueue, dm: &mut Pick) {
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn stone(c: &Case) {
    let mut g = game();
    let mut d = Pick::default();
    match c.id {
        62845 => {
            let x = body(&mut g, B);
            cast(&mut g, &c.def, vec![O(x)]);
            resolve(&mut g, true);
            assert_eq!(g.exile.len(), 1);
            let t = last(&g);
            assert_eq!(g.current_controller(t), Some(A));
            g.remove_summoning_sickness(t);
            attack_one(&mut g, t);
            block(&mut g, &[]);
            let q = deal(&mut g);
            assert_eq!(q.entries.len(), 1);
            all(&mut g, q, &mut Pick::aim(O(x)));
            pop(&mut g, &mut Pick::aim(O(x)));
            assert_eq!(g.stack.len(), 1);
        }
        62862 => {
            let x = body(&mut g, A);
            let y = place(&mut g, B, &named("Bonesplitter"));
            d.ts = vec![O(x), O(y)];
            announce(&mut g, &c.def, "u", &mut d);
            resolve(&mut g, true);
            assert_eq!(g.current_controller(y), Some(A));
            assert_eq!(
                g.object(y).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
            assert_eq!(pow(&g, x), 5);
            own(&mut g, y, B);
            let q = drain(&mut g);
            assert_eq!(q.entries.len(), 1);
            all(&mut g, q, &mut d);
            resolve(&mut g, true);
            assert_eq!(g.object(y).unwrap().attached_to, None);
        }
        62876 => {
            // The optional ruling predates the current unconditional
            // wording. Check the exact discount with and without the source.
            for calendar in [false, true] {
                let mut g = game();
                if calendar {
                    real(&mut g, c);
                }
                d.skip = true;
                announce(&mut g, &named("Grizzly Bears"), "1g", &mut d);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), u32::from(calendar));
            }
        }
        62885 | 62886 => {
            let s = real(&mut g, c);
            let n = pow(&g, s);
            if c.id == 62886 {
                for _ in 0..3 {
                    resource(&mut g, A, BF, 2);
                }
            }
            let q = attack_one(&mut g, s);
            resource(&mut g, A, BF, 1);
            let yes = c.id == 62886;
            check(&mut g, q, s, usize::from(yes));
            if yes {
                resolve(&mut g, true);
            }
            assert_eq!(pow(&g, s), n + i32::from(yes));
            assert_eq!(g.object_has_ability(s, &SA::lifelink()), yes);
        }
        62897 => {
            turn(&mut g, B);
            let y = body(&mut g, B);
            attack(&mut g, &[(y, At::Player(A))]).unwrap();
            announce(&mut g, &c.def, "4r", &mut d);
            resolve(&mut g, true);
            let s = last(&g);
            assert!(g.current_has_subtype(s, Subtype::Construct) && can(&g, y, s));
            block(&mut g, &[(s, y)]);
            deal(&mut g);
            assert_eq!(life(&g, A), 20);
        }
        62906 => {
            let s = real(&mut g, c);
            fill(&mut g, 2);
            let y = card(&mut g, B, GY);
            fund(&mut g, "2");
            play(&mut g, A, s, &mut Pick::aim(P(B)));
            place(&mut g, B, &named("Leyline of Sanctity"));
            refresh(&mut g);
            resolve(&mut g, true);
            assert!(g.player(B).unwrap().graveyard.contains(&y));
            assert_eq!(hand(&g, A), 0);
        }
        62910 => {
            let s = real(&mut g, c);
            let x = resource(&mut g, B, BF, 1);
            let y = resource(&mut g, A, BF, 1);
            cast(&mut g, &named("Farewell"), vec![]);
            g.stack[0].chosen_modes = Some(vec![0]);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
            triggered(&mut g, s, 1);
            resolve(&mut g, true);
            assert_eq!(g.counter_count(s, PLUS), 1);
        }
        62923 | 62924 => {
            let mid = c.id == 62924;
            let n = if mid { 1 } else { 2 };
            turn(&mut g, B);
            if mid {
                let x = body(&mut g, B);
                attack(&mut g, &[(x, At::Player(A))]).unwrap();
            }
            for _ in 0..n {
                let s = enter(&mut g, A, &c.def);
                let q = drain(&mut g);
                watch(&mut g, q, s, 1, &mut Pick::aim(P(B)));
                resolve(&mut g, true);
            }
            if mid {
                block(&mut g, &[]);
                deal(&mut g);
                assert_eq!(life(&g, A), 17);
            }
            for _ in 0..n {
                assert!(g.turn_store.pending_combat_phase_skips.remove(&B));
            }
            assert!(!g.turn_store.pending_combat_phase_skips.remove(&B));
        }
        62930 => {
            let s = real(&mut g, c);
            let x = body(&mut g, A);
            let y = place(&mut g, B, &named("Ornithopter"));
            stage(&mut g, s, true, 0, vec![]);
            triggered(&mut g, s, 1);
            resolve(&mut g, true);
            let z = body(&mut g, B);
            attack_one(&mut g, x);
            assert!(can(&g, x, y));
            change(&mut g, y, Modification::RemoveAllAbilities);
            assert!(!can(&g, x, y) && !can(&g, x, z));
        }
        62931 => {
            let mut g = multi();
            let s = real(&mut g, c);
            for p in [A, B, C] {
                card(&mut g, p, GY);
            }
            fill(&mut g, 1);
            fund(&mut g, "2");
            d.batch = vec![P(B), P(C)];
            play(&mut g, A, s, &mut d);
            assert_eq!(g.stack[0].targets, d.batch);
            resolve(&mut g, true);
            assert_eq!(g.exile.len(), 2);
            assert_eq!(hand(&g, A), 1);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
        }
        _ => unreachable!(),
    }
}
fn stats(g: &mut GameState, x: ObjectId, p: i32, t: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: p.into(),
            toughness: t.into(),
            sublayer: ironsmith::continuous::PtSublayer::Setting,
        },
    )
}
fn storm(c: &Case) {
    let mut g = game();
    let mut d = Pick::default();
    match c.id {
        63011 => {
            for _ in 0..2 {
                announce(&mut g, &named("Ornithopter"), "", &mut d);
                resolve(&mut g, true);
            }
            for _ in 0..3 {
                g.create_object_from_definition(&named("Chaplain's Blessing"), A, GY);
            }
            let x = announce(&mut g, &c.def, "2rrr", &mut d);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 3);
            for i in (1..=3).rev() {
                let before = life(&g, A);
                let mut sel = Pick::default();
                pop(&mut g, &mut sel);
                assert_eq!(g.stack.len(), i);
                let t = g.stack.last().unwrap().object_id;
                assert_ne!(t, x);
                assert_eq!(g.current_name(t).unwrap(), "Chaplain's Blessing");
                resolve(&mut g, true);
                assert_eq!(life(&g, A), before + 5);
                assert_eq!(g.stack.len(), i - 1);
            }
        }
        63015 => {
            let x = body(&mut g, B);
            let y = body(&mut g, B);
            real(&mut g, c);
            announce(&mut g, &named("Ornithopter"), "", &mut d);
            resolve(&mut g, true);
            d.batch = vec![O(x), O(y)];
            d.parts2 = vec![(O(x), 1), (O(y), 2)];
            announce(&mut g, &named("Arc Lightning"), "2r", &mut d);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, false);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!((g.damage_on(x), g.damage_on(y)), (1, 2));
            resolve(&mut g, true);
            assert_eq!((g.damage_on(x), g.damage_on(y)), (2, 4));
        }
        63023 => {
            let mut g = multi();
            let x = body(&mut g, A);
            let z = place(&mut g, B, &named("Ajani Goldmane"));
            let y = resource(&mut g, B, BF, 2);
            let w = resource(&mut g, C, BF, 2);
            cast(&mut g, &c.def, vec![]);
            resolve(&mut g, true);
            attack(&mut g, &[(x, At::Planeswalker(z))]).unwrap();
            block(&mut g, &[]);
            let q = deal(&mut g);
            let mut d = Pick::aim(O(y));
            watch(&mut g, q, x, 1, &mut d);
            assert!(!d.legal.contains(&O(w)));
            resolve(&mut g, true);
            assert!(g.battlefield.contains(&w) && !g.battlefield.contains(&y));
        }
        63041 => {
            for lost in [true, false] {
                let mut g = game();
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                let z = body(&mut g, A);
                let s = real(&mut g, c);
                attach(&mut g, s, x);
                fill(&mut g, 2);
                let q = attack(&mut g, &[x, y, z].map(|a| (a, At::Player(B)))).unwrap();
                check(&mut g, q, s, 1);
                if lost {
                    kill(&mut g, y);
                }
                resolve(&mut g, true);
                assert_eq!(hand(&g, A), usize::from(!lost));
            }
        }
        63066 => {
            let s = real(&mut g, c);
            assert!(g.set_class_level(s, 3));
            refresh(&mut g);
            let t = announce(&mut g, &named("Opt"), "u", &mut d);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, s);
            extra(&mut g, s, Effect::counter(ChooseSpec::SpecificObject(t)));
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(count(&g, A, Subtype::Otter), 1);
        }
        63073 | 63075 => {
            body(&mut g, A);
            let s = enter(&mut g, A, &c.def);
            triggered(&mut g, s, 1);
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 2);
            triggered(&mut g, s, 2);
            for _ in 0..2 {
                resolve(&mut g, true);
                let x = last(&g);
                assert_eq!(g.object(x).unwrap().owner, A);
                if c.id == 63073 {
                    own(&mut g, x, B);
                    assert_eq!(g.object(x).unwrap().owner, A);
                }
            }
            assert_eq!(g.battlefield.len(), 2);
        }
        63139 => {
            use ironsmith::{EffectContext, EffectExecutor, effects::DealDamageEffect};
            let s = real(&mut g, c);
            let x = body(&mut g, B);
            let n = g.current_toughness(s).unwrap();
            for hard in [true, false] {
                DealDamageEffect::new(n, ChooseSpec::SpecificObject(s))
                    .with_unpreventable(hard)
                    .execute(
                        &mut g,
                        &mut EffectContext::new_default(x, B).with_decision_maker(&mut d),
                    )
                    .unwrap();
            }
            sba(&mut g);
            assert_eq!(g.damage_on(s) as i32, n);
            assert_eq!(g.counter_count(s, PLUS), n as u32);
            assert!(g.battlefield.contains(&s));
        }
        63141 => {
            let mut ns = vec![];
            for rev in [true, false] {
                let mut g = game();
                let s = place(&mut g, B, &c.def);
                place(&mut g, A, &named("Furnace of Rath"));
                cast(&mut g, &named("Shock"), vec![O(s)]);
                let mut d = Pick {
                    reverse: rev,
                    ..Default::default()
                };
                pop(&mut g, &mut d);
                assert!(d.asked.contains(&B));
                ns.push(g.counter_count(s, PLUS));
            }
            ns.sort();
            assert_eq!(ns, vec![2, 4]);
        }
        63148 | 63149 => {
            let old = card(&mut g, A, GY);
            let s = real(&mut g, c);
            let y = body(&mut g, B);
            stats(&mut g, y, 6, 1);
            let marker = ironsmith::TriggerEvent::new_with_provenance(
                ironsmith::events::BeginningOfCombatEvent::new(A),
                Default::default(),
            );
            g.turn_store.turn_history.record_event(&marker, None, None);
            attack_one(&mut g, s);
            let from_hand = card(&mut g, A, Hand);
            let late = g.move_object_by_effect(from_hand, GY).unwrap();
            if c.id == 63148 {
                block(&mut g, &[(y, s)]);
            } else {
                block(&mut g, &[]);
            }
            let q = deal(&mut g);
            sba(&mut g);
            assert_eq!(g.battlefield.contains(&s), c.id != 63148);
            assert!(
                g.turn_store
                    .turn_history
                    .graveyard_incarnation_entered_this_combat(late)
            );
            d = Pick::aim(O(old));
            watch(&mut g, q, s, 1, &mut d);
            assert_eq!(g.stack[0].targets, vec![O(old)]);
            assert!(!d.legal.contains(&O(late)));
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 1);
            assert!(g.player(A).unwrap().graveyard.contains(&late));
        }
        63151 | 63152 => {
            let s = real(&mut g, c);
            let x = body(&mut g, A);
            stats(&mut g, x, 5, 5);
            g.add_counters(x, PLUS, 2).unwrap();
            let both = c.id == 63151;
            let mut e = entry(
                &g,
                s,
                false,
                0,
                if both { vec![O(x), O(x)] } else { vec![O(x)] },
            );
            e.chosen_modes = Some(if both { vec![0, 1] } else { vec![0] });
            g.push_to_stack(e);
            resolve(&mut g, true);
            assert_eq!(pow(&g, x), if both { 3 } else { 9 });
        }
        _ => unreachable!(),
    }
}
fn kick(c: &Case, arena: bool) {
    use ironsmith::{
        PriorityLoopState, PriorityResponse as R,
        decision::GameProgress,
        game_loop::{
            CastStage, apply_decision_context_with_dm as answer,
            apply_priority_response_with_dm as respond,
        },
    };
    for invalid in [false, true] {
        let mut g = game();
        let ids = [body(&mut g, A), body(&mut g, B), body(&mut g, A)];
        fund(
            &mut g,
            if arena {
                if invalid { "1bgg" } else { "1bgw" }
            } else {
                "6gg"
            },
        );
        let x = g.create_object_from_definition(&c.def, A, Hand);
        let mut q = TriggerQueue::new();
        let mut state = PriorityLoopState::new(g.players_in_game());
        let a = at(&g, A, x).unwrap();
        let mut dm = First;
        let mut progress =
            respond(&mut g, &mut q, &mut state, &R::PriorityAction(a), &mut dm).unwrap();
        let mut rejected = false;
        for _ in 0..24 {
            let Some(p) = state.pending_cast.as_ref() else {
                break;
            };
            let response = match p.stage {
                CastStage::ChoosingOptionalCosts => R::OptionalCosts(if arena && !invalid {
                    vec![(0, 1), (1, 1)]
                } else {
                    vec![(0, 2)]
                }),
                CastStage::ChoosingX => R::XValue(4),
                CastStage::ChoosingTargets => {
                    assert!(!arena);
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 8);
                    R::Targets(if invalid {
                        vec![O(ids[0]), O(ids[1]), O(ids[0])]
                    } else {
                        ids.map(O).to_vec()
                    })
                }
                _ => {
                    let GameProgress::NeedsDecisionCtx(ctx) = progress else {
                        panic!("missing decision")
                    };
                    progress = answer(&mut g, &mut q, &mut state, &ctx, &mut dm).unwrap();
                    continue;
                }
            };
            match respond(&mut g, &mut q, &mut state, &response, &mut dm) {
                Ok(v) => progress = v,
                Err(e) => {
                    assert!(invalid, "{e:?}");
                    rejected = true;
                    break;
                }
            }
        }
        if invalid {
            assert!(rejected || (g.stack.is_empty() && state.pending_cast.is_none()));
        } else {
            assert!(state.pending_cast.is_none());
            assert_eq!(
                g.stack[0].optional_costs_paid.times_paid(0),
                if arena { 1 } else { 2 }
            );
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            resolve(&mut g, true);
            if arena {
                let s = last(&g);
                triggered(&mut g, s, 1);
                resolve(&mut g, true);
                assert_eq!(life(&g, A), 26);
            } else {
                for id in ids {
                    assert_eq!(g.counter_count(id, PLUS), 4);
                }
            }
        }
    }
}
fn stream(c: &Case) {
    let mut g = game();
    let mut d = Pick::default();
    match c.id {
        63201 | 63202 => {
            let p = if c.id == 63201 { A } else { B };
            let x = card(&mut g, p, GY);
            let z = card(&mut g, p, GY);
            d.batch = vec![P(p), O(x)];
            let id = announce(&mut g, &c.def, "1u", &mut d);
            assert!(d.asked.contains(&A) && !d.asked.contains(&B));
            assert!(!d.legal.contains(&O(id)));
            resolve(&mut g, true);
            assert!(g.player(p).unwrap().graveyard.contains(&z));
            assert_eq!(g.player(p).unwrap().library.len(), 1);
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .iter()
                    .any(|&i| g.current_name(i).unwrap() == c.name)
            );
        }
        63204 | 63205 | 63207 => {
            let s = body(&mut g, A);
            let p = if c.id == 63207 { A } else { B };
            for _ in 0..8 {
                card(&mut g, p, Lib);
            }
            if p == B {
                card(&mut g, A, GY);
            }
            cast(&mut g, &c.def, vec![P(p)]);
            let t = g.stack[0].object_id;
            if c.id == 63204 {
                extra(
                    &mut g,
                    s,
                    Effect::copy_spell_n(ChooseSpec::SpecificObject(t), 1),
                );
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, true);
                assert_eq!(g.stack[0].object_id, t);
                sba(&mut g);
                assert_eq!(g.player(A).unwrap().library.len(), 1);
            }
            resolve(&mut g, true);
            assert_eq!(
                g.player(A).unwrap().library.len(),
                if p == A { 8 } else { 1 }
            );
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert_eq!(
                g.current_name(g.player(A).unwrap().graveyard[0]).unwrap(),
                c.name
            );
        }
        63212 => {
            let x = place(&mut g, A, &named("River Boa"));
            let y = body(&mut g, B);
            place(&mut g, B, &named("Island"));
            attack_one(&mut g, x);
            assert!(!can(&g, x, y));
            let s = place(&mut g, B, &c.def);
            attach(&mut g, s, y);
            assert!(can(&g, x, y));
            assert!(g.object_has_ability(x, &SA::landwalk(Subtype::Island)));
        }
        63226 | 63228 => {
            let x = place(&mut g, A, &named("Ornithopter"));
            g.set_commander(x);
            g.player_mut(A).unwrap().add_commander(x);
            real(&mut g, c);
            let y = if c.id == 63226 { x } else { body(&mut g, A) };
            fund(&mut g, "1");
            d = Pick::aim(P(B));
            d.chosen.push(y);
            play(&mut g, A, x, &mut d);
            assert!(!g.battlefield.contains(&y));
            if x != y {
                change(
                    &mut g,
                    x,
                    Modification::SetCardTypes(vec![CardType::Artifact]),
                );
            }
            resolve(&mut g, true);
            assert_eq!(life(&g, B), 19);
        }
        63244 => {
            place(&mut g, A, &named("Bonesplitter"));
            let id = g.create_object_from_definition(&c.def, A, Hand);
            fund(&mut g, "w");
            assert!(at(&g, A, id).is_none());
            let x = body(&mut g, B);
            play(&mut g, A, id, &mut Pick::aim(O(x)));
            resolve(&mut g, true);
            assert_eq!(pow(&g, x), 5);
            let y = last(&g);
            assert_eq!(pow(&g, y), 1);
            assert!(g.current_has_subtype(y, Subtype::Soldier));
        }
        63291 | 63293 | 63409 => kick(c, c.id == 63409),
        63308 => {
            let s = real(&mut g, c);
            fill(&mut g, 1);
            let x = enter(&mut g, A, &named("Elvish Visionary"));
            let q = drain(&mut g);
            all(&mut g, q, &mut d);
            let q = drain(&mut g);
            all(&mut g, q, &mut d);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[0].object_id, x);
            assert_eq!(g.stack[1].object_id, s);
            resolve(&mut g, false);
            assert!(g.stack.is_empty());
            assert_eq!(hand(&g, A), 0);
        }
        63392 => {
            let x = body(&mut g, A);
            let id = g.create_object_from_definition(&c.def, A, Hand);
            fund(&mut g, "g");
            assert!(at(&g, A, id).is_none());
            fund(&mut g, "2");
            play(&mut g, A, id, &mut Pick::aim(O(x)));
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            announce(&mut g, &named("Pacifism"), "w", &mut Pick::aim(O(x)));
            assert_eq!(g.stack.len(), 1);
        }
        63407 => {
            let s = real(&mut g, c);
            let x = body(&mut g, A);
            resource(&mut g, A, Lib, 3);
            attack_one(&mut g, x);
            block(&mut g, &[]);
            let q = deal(&mut g);
            check(&mut g, q, s, 1);
            for yes in [false, true] {
                let mut h = g.clone();
                let mut d = Pick {
                    skip: !yes,
                    ..Default::default()
                };
                pop(&mut h, &mut d);
                assert_eq!(hand(&h, A), usize::from(yes));
                assert_eq!(life(&h, A), if yes { 17 } else { 20 });
                if !yes {
                    assert!(d.views.is_empty());
                }
            }
        }
        63423 => {
            resource(&mut g, A, Hand, 1);
            card(&mut g, B, Hand);
            cast(&mut g, &c.def, vec![]);
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 1);
            assert_eq!(hand(&g, B), 0);
            assert_eq!(g.current_controller(last(&g)), Some(B));
        }
        63435 => {
            cast(&mut g, &c.def, vec![P(B)]);
            resolve(&mut g, true);
            assert_eq!(life(&g, B), 18);
        }
        63455 => {
            let x = body(&mut g, B);
            let y = body(&mut g, B);
            cast(&mut g, &c.def, vec![]);
            d.prefer = "Enclave".into();
            pop(&mut g, &mut d);
            let s = last(&g);
            turn(&mut g, B);
            let q = attack(&mut g, &[(x, At::Player(A)), (y, At::Player(A))]).unwrap();
            check(&mut g, q, s, 1);
            kill(&mut g, x);
            resolve(&mut g, true);
            assert_eq!(g.player(B).unwrap().counter_count(CounterType::Rad), 4);
        }
        _ => unreachable!(),
    }
}
fn chapter(g: &mut GameState, s: ObjectId, n: u32, d: &mut Pick) {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::add_lore_counters_and_check_chapters(g, s, n, &mut q).unwrap();
    q.entries.retain(|e| {
        e.ability
            .trigger
            .saga_chapters()
            .is_some_and(|ns| ns.contains(&n))
    });
    watch(g, q, s, 1, d);
}
fn summon(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let mut d = Pick::default();
        match c.id {
            63503 => {
                cast(&mut g, &c.def, vec![]);
                d.seat = Some(B);
                pop(&mut g, &mut d);
                let s = last(&g);
                let n = if yes { 3 } else { 5 };
                let x = body(&mut g, A);
                extra(
                    &mut g,
                    x,
                    Effect::deal_damage(n, ChooseSpec::SpecificObject(s)),
                );
                sba(&mut g);
                assert!(g.battlefield.contains(&s));
                triggered(&mut g, s, 1);
                resolve(&mut g, true);
                assert_eq!(life(&g, B), 20 - n);
            }
            63535 => {
                let x = place(
                    &mut g,
                    A,
                    &named(if yes {
                        "Llanowar Elves"
                    } else {
                        "Birds of Paradise"
                    }),
                );
                let can = |g: &GameState| {
                    ironsmith::compute_legal_actions(g, A).unwrap().iter().any(
                        |a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x),
                    )
                };
                assert!(can(&g));
                let s = real(&mut g, c);
                attach(&mut g, s, x);
                assert!(!can(&g));
                exile(&mut g, s);
                assert!(can(&g));
            }
            63548 => {
                let s = real(&mut g, c);
                let x = body(&mut g, A);
                fill(&mut g, 1);
                if !yes {
                    stats(&mut g, x, 2, 2);
                }
                stage(&mut g, s, true, 1, vec![]);
                stats(&mut g, x, if yes { 2 } else { 3 }, 3);
                attack_one(&mut g, x);
                block(&mut g, &[]);
                let q = deal(&mut g);
                assert_eq!(q.entries.len(), usize::from(yes));
                all(&mut g, q, &mut d);
                if yes {
                    resolve(&mut g, true);
                }
                assert_eq!(hand(&g, A), usize::from(yes));
            }
            63587 => {
                card(&mut g, B, Lib);
                let t = card(&mut g, B, Zone::Stack);
                let k = g.object(t).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(t, B));
                let s = enter(&mut g, A, &c.def);
                let q = drain(&mut g);
                watch(&mut g, q, s, 1, &mut Pick::aim(O(t)));
                d.prefer = if yes { "top" } else { "bottom" }.into();
                d.skip = !yes;
                pop(&mut g, &mut d);
                assert_eq!(d.asked, vec![B]);
                let x = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.player(B).unwrap().library[usize::from(yes)], x);
            }
            63638 => {
                let mut g = multi();
                let x = body(&mut g, C);
                let t = g.create_object_from_definition(
                    &named(if yes { "Shock" } else { "Lightning Bolt" }),
                    B,
                    Zone::Stack,
                );
                g.push_to_stack(StackEntry::new(t, B).with_targets(vec![P(A)]));
                cast(&mut g, &c.def, vec![O(t), O(x)]);
                resolve(&mut g, false);
                assert_eq!(g.stack[0].controller, C);
                assert_eq!(g.current_controller(x), Some(B));
                assert!(g.leave_game(C).unwrap());
                assert_eq!(g.stack[0].controller, B);
                assert_eq!(g.stack[0].targets, vec![P(A)]);
                resolve(&mut g, true);
                assert_eq!(life(&g, A), if yes { 18 } else { 17 });
            }
            63648 | 63649 => {
                let s = place(&mut g, A, &named("Ajani's Pridemate"));
                let xs = [
                    card(&mut g, B, GY),
                    card(&mut g, B, GY),
                    card(&mut g, B, GY),
                ];
                d.x = 3;
                d.batch = vec![P(B), O(xs[0]), O(xs[1]), O(xs[2])];
                announce(&mut g, &c.def, "3b", &mut d);
                assert_eq!(g.stack[0].x_value, Some(3));
                assert_eq!(g.stack[0].targets.len(), 4);
                if yes {
                    exile(&mut g, xs[0]);
                }
                let n = if yes { 2 } else { 3 };
                resolve(&mut g, true);
                assert_eq!(g.exile.len(), 3);
                assert_eq!((life(&g, A), life(&g, B)), (20 + n, 20 - n));
                triggered(&mut g, s, 1);
                resolve(&mut g, true);
                assert_eq!(g.counter_count(s, PLUS), 1);
            }
            63651 => {
                let x = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "1u");
                let t = g.create_object_from_definition(
                    &named(if yes { "Shock" } else { "Bee Sting" }),
                    B,
                    Zone::Stack,
                );
                g.push_to_stack(StackEntry::new(t, B).with_targets(vec![P(A)]));
                resolve(&mut g, true);
                assert_eq!(life(&g, A), 18);
                assert_eq!(at(&g, A, x).is_some(), yes);
                if yes {
                    play(&mut g, A, x, &mut d);
                    resolve(&mut g, true);
                    assert_eq!(life(&g, B), 16);
                }
            }
            63668 => {
                let x = place(
                    &mut g,
                    B,
                    &named(if yes {
                        "Savannah Lions"
                    } else {
                        "Grizzly Bears"
                    }),
                );
                cast(&mut g, &c.def, vec![]);
                resolve(&mut g, true);
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&x), !yes);
            }
            63672 | 63673 => {
                let x = body(&mut g, A);
                let y = body(&mut g, B);
                if yes {
                    real(&mut g, c);
                }
                cast(&mut g, &named("Pyroclasm"), vec![]);
                if c.id == 63673 && !yes {
                    real(&mut g, c);
                }
                let n = if c.id == 63673 || yes { 3 } else { 2 };
                resolve(&mut g, true);
                assert_eq!((g.damage_on(x), g.damage_on(y)), (n, n));
                assert!(drain(&mut g).entries.is_empty());
            }
            63709 => {
                let x = place(&mut g, A, &named("Prodigal Sorcerer"));
                let e = entry(&g, x, true, 0, vec![P(B)]);
                let z = place(&mut g, A, &named("Ornithopter"));
                let t = card(&mut g, B, Zone::Stack);
                g.push_to_stack(StackEntry::new(t, B));
                g.push_to_stack(e);
                cast(&mut g, &c.def, vec![]);
                resolve(&mut g, true);
                assert_eq!(g.exile.len(), 1);
                assert!(g.stack.is_empty());
                assert!(g.object_has_ability(z, &SA::flying()));
                let p = if yes { B } else { A };
                play(&mut g, A, x, &mut Pick::aim(P(p)));
                resolve(&mut g, true);
                assert_eq!(life(&g, p), 19);
            }
            63740 | 63741 => {
                let s = real(&mut g, c);
                let n = if c.id == 63740 {
                    let faces = subject(
                        &json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
                    );
                    for f in &faces {
                        g.register_linked_face_definition(f);
                    }
                    let x = place(&mut g, A, &faces[0]);
                    if yes {
                        assert!(g.transform_permanent(x).unwrap());
                    }
                    chapter(&mut g, s, 4, &mut d);
                    1
                } else {
                    let x = resource(&mut g, A, BF, 3);
                    chapter(&mut g, s, 4, &mut d);
                    if yes {
                        resource(&mut g, A, BF, 2);
                        5
                    } else {
                        exile(&mut g, x);
                        0
                    }
                };
                resolve(&mut g, true);
                assert_eq!(life(&g, B), 20 - n);
            }
            63770 => {
                let x = body(&mut g, B);
                let s = real(&mut g, c);
                let t = resource(&mut g, A, GY, 2);
                card(&mut g, A, GY);
                chapter(&mut g, s, 1, &mut Pick::aim(O(x)));
                if yes {
                    resource(&mut g, A, GY, 4);
                } else {
                    exile(&mut g, t);
                }
                resolve(&mut g, true);
                assert_eq!(g.damage_on(x), if yes { 2 } else { 0 });
            }
            63781 => {
                let s = real(&mut g, c);
                let t = g.create_object_from_definition(&named("Opt"), A, GY);
                let k = g.object(t).unwrap().stable_id;
                chapter(&mut g, s, 1, &mut d);
                resolve(&mut g, true);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&z));
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::add_lore_counters_and_check_chapters(&mut g, s, 1, &mut q)
                    .unwrap();
                watch(&mut g, q, s, 1, &mut d);
                resolve(&mut g, yes);
                assert_eq!(g.stack.len(), usize::from(yes));
                if yes {
                    assert_eq!(g.object(g.stack[0].object_id).unwrap().stable_id, k);
                } else {
                    assert!(at(&g, A, z).is_none());
                }
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "unsupported:subject-mismatch" => mismatch(c),
        "historical:stone" | "stone" => stone(c),
        "storm" => storm(c),
        "stream" => stream(c),
        "summon" => summon(c),
        _ => unreachable!(),
    }
}
