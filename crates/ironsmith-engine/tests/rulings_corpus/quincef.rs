//! Individual Summon through Sword rulings and paired controls.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library as Lib};
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker,
    Effect, LegalAction, StackEntry, StaticAbility as SA, Step, Subtype, Target, TriggerQueue,
    Until,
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
    match_groups: bool,
    reject_self: Option<ObjectId>,
    parts2: Vec<(Target, u32)>,
    asked: Vec<PlayerId>,
    legal: Vec<Target>,
    prefer: String,
    reverse: bool,
    public_check: bool,
    library_order: Vec<ObjectId>,
    order_checked: bool,
    mill: bool,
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
        if let Some(s) = self.reject_self {
            assert!(!v.contains(&s), "Sutured Ghoul may not exile itself")
        }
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
    fn decide_colors(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::ColorsContext,
    ) -> Vec<ironsmith::Color> {
        vec![ironsmith::Color::Red; c.count as usize]
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if !self.library_order.is_empty() {
            assert_eq!(
                g.player(A)
                    .unwrap()
                    .library
                    .iter()
                    .filter(|x| self.library_order.contains(x))
                    .copied()
                    .collect::<Vec<_>>(),
                self.library_order
            );
            self.order_checked = true;
        }
        self.asked.push(c.player);
        self.legal.extend(
            c.requirements
                .iter()
                .flat_map(|r| r.legal_targets.iter().copied()),
        );
        if self.match_groups {
            return c
                .requirements
                .iter()
                .map(|r| {
                    self.batch
                        .iter()
                        .copied()
                        .find(|t| r.legal_targets.contains(t))
                        .expect("requested distinct player and creature")
                })
                .collect();
        }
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
            assert_eq!(c.total, self.parts2.iter().map(|p| p.1).sum::<u32>());
            assert_eq!(c.min_per_target, 1);
            return self.parts2.clone();
        }
        assert_eq!(c.total, self.x);
        vec![(O(self.split.unwrap()), self.x)]
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.asked.push(c.player);
        self.choices += 1;
        assert!(self.choices < 20);
        if let Some(x) = self.chosen.first()
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.object_id == Some(*x))
        {
            return vec![o.index];
        }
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
        if self.mill {
            return self.parts.last().unwrap().clone();
        }
        vec![]
    }
    fn view_cards(&mut self, _: &GameState, p: PlayerId, ids: &[ObjectId], c: &ViewCardsContext) {
        if self.private && !ids.is_empty() {
            assert_eq!(p, A);
            assert!(!c.public);
        }
        if self.public_check {
            assert!(c.public);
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
fn all(g: &mut GameState, mut q: TriggerQueue, d: &mut Pick) {
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap();
}
fn timing(g: &mut GameState, p: PlayerId, t: Step) -> TriggerQueue {
    turn(g, p);
    g.turn.step = Some(t);
    g.turn.phase = match t {
        Step::Upkeep | Step::Draw => Phase::Beginning,
        Step::End => Phase::Ending,
        _ => Phase::Combat,
    };
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
fn before(g: &mut GameState, p: PlayerId, d: &CardDefinition, targets: Vec<Target>) -> ObjectId {
    let t = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(t, p).with_targets(targets));
    t
}
fn mana(g: &mut GameState, x: ObjectId) {
    refresh(g);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x))
        .last()
        .unwrap();
    let LegalAction::ActivateManaAbility { ability_index, .. } = a else {
        unreachable!()
    };
    ironsmith::special_actions::perform_activate_mana_ability(
        g,
        A,
        x,
        ability_index,
        &mut Pick::default(),
    )
    .unwrap();
}
fn summon(c: &Case) {
    let mut g = game();
    let mut d = Pick::default();
    match c.id {
        63827 | 63836 | 63837 => {
            let s = real(&mut g, c);
            // A Worker placed directly is a 0/0. Give it its actual
            // modular entry so it survives the cast's state-based checks.
            let x = if c.id == 63827 {
                enter(&mut g, A, &named("Arcbound Worker"))
            } else {
                place(&mut g, A, &named("Grizzly Bears"))
            };
            extra(
                &mut g,
                s,
                Effect::create_token_copy(ChooseSpec::SpecificObject(x)),
            );
            let t = last(&g);
            assert_eq!(tokens(&g), [t]);
            assert_eq!(g.current_controller(t), Some(A));
            assert!(!g.current_has_subtype(t, Subtype::Saga));
            g.add_counters(t, PLUS, 3).unwrap();
            chapter(&mut g, s, 2, &mut d);
            resolve(&mut g, true);
            let z = announce(&mut g, &named("Opt"), "u", &mut d);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[0].object_id, z);
            if c.id == 63836 {
                extra(&mut g, s, Effect::counter(ChooseSpec::SpecificObject(z)));
                assert_eq!(g.stack.len(), 1);
            }
            d.chosen = vec![t];
            pop(&mut g, &mut d);
            assert_eq!(
                tokens(&g).len(),
                2,
                "trigger resolved, choice prompts {:?}",
                d.prompt
            );
            let y = last(&g);
            assert_eq!(g.counter_count(y, PLUS), u32::from(c.id == 63827));
            assert_eq!(pow(&g, y), if c.id == 63827 { 1 } else { 2 });
        }
        63846 => {
            let x = body(&mut g, A);
            // A manifested Aura is a legal creature for the chapter,
            // then reverts to its face-up card as it enters exile.
            let card = g.create_object_from_definition(&named("Pacifism"), B, Lib);
            let k = g.object(card).unwrap().stable_id;
            let source = g.new_object_id();
            g.push_to_stack(StackEntry::ability(source, B, vec![
                Effect::manifest_top_card_of_library(ironsmith::PlayerFilter::You),
            ]));
            pop(&mut g, &mut d);
            let y = g.find_object_by_stable_id(k).unwrap();
            let s = real(&mut g, c);
            assert!(g.current_is_creature(y));
            assert_eq!(g.current_controller(y), Some(B));
            chapter(&mut g, s, 1, &mut Pick::aim(O(y)));
            assert_eq!(g.stack[0].targets, [O(y)]);
            assert!(!g.current_has_subtype(y, Subtype::Aura));
            assert!(g.current_is_creature(y) && g.battlefield.contains(&s));
            resolve(&mut g, true);
            assert!(g.battlefield.contains(&s), "chapter source must remain in play");
            assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
            change(&mut g, x, Modification::AddAbility(SA::shroud()));
            d.chosen.push(x);
            g.push_to_stack(StackEntry::ability(
                s,
                A,
                vec![Effect::exile(ChooseSpec::SpecificObject(s))],
            ));
            pop(&mut g, &mut d);
            let z = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(
                g.object(z).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
            assert_eq!(g.current_controller(z), Some(B));
        }
        63885 | 63891 | 63898 => {
            let s = real(&mut g, c);
            let empty = c.id == 63891;
            if empty {
                change(&mut g, s, Modification::AddAbility(SA::shroud()));
            } else {
                body(&mut g, B);
            }
            chapter(&mut g, s, 1, &mut d);
            let e = &g.stack[0];
            let ms = e.chosen_modes.as_ref().unwrap();
            assert_eq!(ms.len(), 1);
            let m = ms[0];
            assert!(m <= 2);
            if empty {
                assert_eq!(m, 2);
                assert!(e.targets.is_empty());
            } else if m < 2 {
                assert_eq!(e.targets.len(), 1);
            } else {
                assert!(e.targets.len() <= 1);
                if let Some(O(x)) = e.targets.first() {
                    assert_eq!(g.current_controller(*x), Some(B));
                }
            }
        }
        63913 => {
            let s = real(&mut g, c);
            chapter(&mut g, s, 2, &mut d);
            resolve(&mut g, true);
            attack_one(&mut g, s);
            block(&mut g, &[]);
            let q = deal(&mut g);
            check(&mut g, q, s, 1);
            kill(&mut g, s);
            resolve(&mut g, true);
            assert!(g.player(B).unwrap().has_lost);
        }
        63953 => {
            let s = real(&mut g, c);
            let x = body(&mut g, B);
            change(&mut g, x, Modification::AddAbility(SA::must_attack()));
            let mut h = g.clone();
            turn(&mut h, B);
            assert!(attack(&mut h, &[]).is_err());
            chapter(&mut g, s, 2, &mut d);
            resolve(&mut g, true);
            turn(&mut g, B);
            attack(&mut g, &[]).unwrap();
            assert!(g.combat.as_ref().unwrap().attackers.is_empty());
        }
        63958 => {
            let mut g = multi();
            let s = real(&mut g, c);
            let x = body(&mut g, B);
            let y = body(&mut g, C);
            stats(&mut g, x, 5, 5);
            chapter(&mut g, s, 4, &mut d);
            stats(&mut g, y, 4, 4);
            resolve(&mut g, true);
            kill(&mut g, x);
            assert_eq!(count(&g, A, Subtype::Treasure), 2);
        }
        63974 => {
            let s = real(&mut g, c);
            let x = body(&mut g, A);
            let t = g.create_object_from_definition(&named("Grizzly Bears"), A, Lib);
            attach(&mut g, s, x);
            assert!(at(&g, A, t).is_none());
            fund(&mut g, "1g");
            assert!(at(&g, A, t).is_some());
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            assert!(at(&g, A, t).is_none());
        }
        63977 => {
            for n in [1, 4, 7] {
                let mut g = game();
                fill(&mut g, n);
                cast(&mut g, &c.def, vec![]);
                let mut d = Pick::default();
                pop(&mut g, &mut d);
                assert_eq!(d.views.len(), n);
                assert_eq!(g.battlefield.len(), 1);
                assert_eq!(g.player(A).unwrap().library.len(), n - 1);
            }
        }
        63992 => {
            let s = real(&mut g, c);
            let y = body(&mut g, B);
            attack_one(&mut g, s);
            assert!(g.object_has_ability(s, &SA::horsemanship()));
            assert!(!can(&g, s, y));
            change(&mut g, y, Modification::AddAbility(SA::horsemanship()));
            assert!(can(&g, s, y));
        }
        _ => unreachable!(),
    }
}
fn split(g: &mut GameState, n: &str, a: &str, b: &str, p: PlayerId, z: Zone) -> ObjectId {
    let f = subject(&json!({"route":n,"faces":[a,b]}));
    for d in &f {
        g.register_linked_face_definition(d);
    }
    g.create_object_from_definition(&f[0], p, z)
}
fn sun(c: &Case) {
    let mut g = game();
    let mut d = Pick::default();
    match c.id {
        64025 => {
            for f in &c.faces {
                g.register_linked_face_definition(f);
            }
            let s = place(&mut g, A, &c.faces[1]);
            for n in ["Progenitus", "Grizzly Bears", "Opt"] {
                let y = g.create_object_from_definition(&named(n), A, Exile);
                g.add_exiled_with_source_link(s, y);
            }
            refresh(&mut g);
            assert_eq!(pow(&g, s), 5);
            assert_eq!(g.current_toughness(s), Some(5));
            mana(&mut g, s);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 5);
        }
        64027 => {
            fill(&mut g, 7);
            announce(&mut g, &c.def, "5r", &mut d);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().library.len(), 7);
            announce(&mut g, &named("Grizzly Bears"), "1g", &mut d);
            assert_eq!(g.stack.len(), 2);
        }
        64030 => {
            real(&mut g, c);
            card(&mut g, A, Lib);
            announce(&mut g, &named("Ornithopter"), "", &mut d);
            assert_eq!(g.stack.len(), 2);
            pop(&mut g, &mut d);
            assert!(d.views.is_empty());
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.player(A).unwrap().library.len(), 1);
        }
        64032 => {
            for yes in [true, false] {
                let mut g = game();
                real(&mut g, c);
                let t = g.create_object_from_definition(&named("Ornithopter"), A, Lib);
                announce(&mut g, &named("Grizzly Bears"), "1g", &mut d);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, yes);
                assert_eq!(g.stack.len(), 1 + usize::from(yes));
                if !yes {
                    assert!(g.player(A).unwrap().library.contains(&t));
                    assert!(at(&g, A, t).is_none());
                }
            }
        }
        64034 => {
            real(&mut g, c);
            let t = split(&mut g, "fire-ice", "Fire", "Ice", A, Lib);
            announce(&mut g, &named("Grizzly Bears"), "1g", &mut d);
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 1);
            assert!(g.player(A).unwrap().library.contains(&t));
        }
        64043..=64046 => {
            let x = place(&mut g, A, &named("Devoted Druid"));
            g.tap(x);
            if c.id == 64046 {
                assert!(at(&g, A, x).is_some());
            }
            let s = real(&mut g, c);
            let e = entry(&g, s, false, 0, vec![O(x)]).with_chosen_modes(Some(vec![0]));
            g.push_to_stack(e);
            resolve(&mut g, true);
            if c.id == 64046 {
                assert!(at(&g, A, x).is_none());
            } else {
                let n = match c.id {
                    64043 => "Glistener Elf",
                    64044 => "Boggart Ram-Gang",
                    _ => "Soul-Scar Mage",
                };
                let y = place(&mut g, B, &named(n));
                extra(
                    &mut g,
                    y,
                    Effect::deal_damage(2, ChooseSpec::SpecificObject(x)),
                );
                assert_eq!(g.damage_on(x), 0);
                assert_eq!(g.counter_count(x, CounterType::MinusOneMinusOne), 0);
            }
        }
        64077 | 64080 => {
            for red in [false, true] {
                let mut g = game();
                let t = body(&mut g, A);
                if !red {
                    place(&mut g, A, &named("Chromatic Orrery"));
                }
                let mut d = Pick {
                    batch: vec![P(A), P(B), O(t)],
                    parts2: vec![(P(A), 1), (P(B), 2), (O(t), 4)],
                    ..Default::default()
                };
                announce(&mut g, &c.def, if red { "rrrrrrr" } else { "7" }, &mut d);
                resolve(&mut g, true);
                assert_eq!(
                    (life(&g, A), life(&g, B), g.damage_on(t)),
                    if red { (13, 13, 7) } else { (19, 18, 4) }
                );
            }
        }
        64095 | 64096 => {
            let s = real(&mut g, c);
            fund(&mut g, "1");
            if c.id == 64095 {
                let z = place(&mut g, A, &named("Phyrexian Arena"));
                let q = timing(&mut g, A, Step::Upkeep);
                check(&mut g, q, z, 1);
            } else {
                before(&mut g, B, &named("Obliterate"), vec![]);
            }
            play(&mut g, A, s, &mut d);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert!(g.stack.is_empty() && g.turn_store.end_turn_procedure_pending);
            assert_eq!(life(&g, A), 20);
            assert_eq!(g.exile.len(), usize::from(c.id == 64096));
        }
        64102 => {
            let x = body(&mut g, A);
            let s = real(&mut g, c);
            attach(&mut g, s, x);
            let q = attack_one(&mut g, x);
            check(&mut g, q, x, 1);
            assert!(g.stack[0].targets.is_empty());
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&s));
            let q = drain(&mut g);
            all(&mut g, q, &mut Pick::aim(P(B)));
            assert_eq!(g.stack[0].targets, vec![P(B)]);
            resolve(&mut g, true);
            assert_eq!(life(&g, B), 18);
        }
        64103 => {
            for died in [false, true] {
                let mut g = game();
                let s = real(&mut g, c);
                g.create_object_from_definition(&c.def, A, GY);
                fund(&mut g, "1r");
                play(&mut g, A, s, &mut Pick::aim(P(B)));
                if died {
                    kill(&mut g, s);
                } else {
                    exile(&mut g, s);
                }
                resolve(&mut g, true);
                assert_eq!(life(&g, B), if died { 18 } else { 19 });
            }
        }
        64125 => {
            for pay in [false, true] {
                let mut g = game();
                let x = place(&mut g, A, &named("Island"));
                let s = real(&mut g, c);
                attach(&mut g, s, x);
                let t = before(&mut g, B, &unit(), vec![]);
                play(&mut g, A, x, &mut Pick::aim(O(t)));
                g.player_mut(B)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Colorless, 1);
                let mut d = Pick {
                    skip: !pay,
                    ..Default::default()
                };
                pop(&mut g, &mut d);
                assert!(d.asked.contains(&B));
                assert_eq!(g.stack.len(), usize::from(pay));
            }
        }
        64129 | 64131 | 64134 | 64136 => {
            let s = real(&mut g, c);
            for _ in 0..7 {
                card(&mut g, A, GY);
            }
            fund(&mut g, "1u");
            mana(&mut g, s);
            assert_eq!(g.exile.len(), 7);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            let split = c.id == 64131;
            let permanent = c.id == 64134;
            if split {
                d.batch = vec![P(A), P(B)];
                d.parts2 = vec![(P(A), 1), (P(B), 1)];
            }
            if permanent {
                place(&mut g, A, &named("Parallel Lives"));
            }
            let spell = announce(
                &mut g,
                &named(if split {
                    "Electrolyze"
                } else if permanent {
                    "Merfolk of the Pearl Trident"
                } else {
                    "Opt"
                }),
                if split { "1r" } else { "" },
                &mut d,
            );
            assert_eq!(g.stack.len(), 2);
            if c.id == 64129 {
                extra(
                    &mut g,
                    s,
                    Effect::counter(ChooseSpec::SpecificObject(spell)),
                );
            }
            resolve(&mut g, false);
            assert_eq!(g.stack.len(), if c.id == 64129 { 1 } else { 2 });
            assert_ne!(g.stack.last().unwrap().object_id, spell);
            assert_eq!(g.turn_store.turn_history.total_spells_cast_this_turn(), 1);
            if split {
                fill(&mut g, 2);
                resolve(&mut g, true);
                assert_eq!((life(&g, A), life(&g, B)), (19, 19));
            }
            if permanent {
                resolve(&mut g, true);
                assert_eq!(tokens(&g).len(), 1);
            }
        }
        64178 => {
            let s = enter(&mut g, A, &c.def);
            triggered(&mut g, s, 1);
            g.add_counters(s, PLUS, 3).unwrap();
            let n = pow(&g, s);
            resolve(&mut g, true);
            assert_eq!(life(&g, A), 20 + n);
        }
        _ => unreachable!(),
    }
}
fn mismatch(c: &Case) {
    let mut g = game();
    let s = real(&mut g, c);
    assert!(g.current_is_creature(s));
    let x = body(&mut g, A);
    g.add_counters(x, PLUS, 2).unwrap();
    fill(&mut g, 8);
    let y = place(&mut g, A, &named("Susur Secundi, Void Altar"));
    g.add_counters(y, CounterType::Charge, 12).unwrap();
    refresh(&mut g);
    fund(&mut g, "1b");
    let a = ironsmith::compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==y))
        .last()
        .unwrap();
    let mut d = Pick {
        chosen: vec![x],
        ..Default::default()
    };
    act(&mut g, A, a, &mut d).unwrap();
    assert!(!g.battlefield.contains(&x));
    resolve(&mut g, true);
    assert_eq!(hand(&g, A), 5);
    assert!(c.scenario.starts_with("unsupported:"));
}
fn superior(c: &Case) {
    let mut g = game();
    let mut d = Pick::default();
    match c.id {
        64203 => {
            let mut g = multi();
            let x = body(&mut g, C);
            body(&mut g, A);
            body(&mut g, A);
            d.batch = vec![O(x), P(B)];
            d.match_groups = true;
            announce(&mut g, &c.def, "gg", &mut d);
            assert!(
                g.stack[0].targets.contains(&O(x)) && g.stack[0].targets.contains(&P(B)),
                "{:?}",
                g.stack[0].targets
            );
            resolve(&mut g, true);
            assert_eq!(g.damage_on(x), 2);
        }
        64206 => {
            let x = g.create_object_from_definition(&named("Arcbound Worker"), B, GY);
            d.chosen = vec![x];
            cast(&mut g, &c.def, vec![]);
            pop(&mut g, &mut d);
            let s = last(&g);
            assert_eq!(g.current_name(s).unwrap(), c.name);
            assert_eq!(g.counter_count(s, PLUS), 1);
            assert_eq!(pow(&g, s), 5);
        }
        64210 => {
            let x = place(&mut g, B, &named("Llanowar Elves"));
            let k = g.object(x).unwrap().stable_id;
            kill(&mut g, x);
            card(&mut g, B, GY);
            cast(&mut g, &c.def, vec![]);
            resolve(&mut g, true);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.current_controller(y), Some(A));
            assert_eq!(g.current_name(y).unwrap(), "Llanowar Elves");
            assert!(
                g.current_has_subtype(y, Subtype::Food)
                    && !g.current_is_creature(y)
                    && !g.current_has_subtype(y, Subtype::Elf)
            );
            mana(&mut g, y);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
        }
        64227 => {
            for n in [4, 5] {
                let mut g = game();
                let s = real(&mut g, c);
                g.add_counters(s, CounterType::Quest, n).unwrap();
                let x = enter(&mut g, A, &unit());
                triggered(&mut g, s, 1);
                exile(&mut g, s);
                resolve(&mut g, true);
                assert_eq!(g.counter_count(x, PLUS), if n == 5 { 2 } else { 1 });
            }
        }
        64229 => {
            let x = place(&mut g, B, &named("Sol Ring"));
            let y = place(&mut g, B, &named("Island"));
            d = Pick::aim(O(x));
            announce(&mut g, &c.def, "3w", &mut d);
            assert!(!d.legal.contains(&O(y)));
            resolve(&mut g, true);
            assert_eq!(
                g.object(last(&g)).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
            g.turn.priority_player = Some(B);
            assert!(
                !ironsmith::compute_legal_actions(&g, B)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x))
            );
        }
        64248 | 64249 => {
            let mut g = multi();
            let s = place(&mut g, B, &c.def);
            let x = body(&mut g, A);
            let q = if c.id == 64249 {
                let w = place(&mut g, C, &named("Ajani Goldmane"));
                let y = body(&mut g, A);
                attack(&mut g, &[(x, At::Player(B)), (y, At::Planeswalker(w))]).unwrap()
            } else {
                attack_one(&mut g, x)
            };
            check(&mut g, q, s, 1);
            if c.id == 64248 {
                assert!(g.leave_game(C).unwrap());
            }
            resolve(&mut g, true);
            block(&mut g, &[]);
            deal(&mut g);
            assert_eq!(life(&g, B), if c.id == 64248 { 17 } else { 20 });
        }
        64263 => {
            let s = real(&mut g, c);
            fund(&mut g, "4uu");
            let indices = |g: &GameState| {
                ironsmith::compute_legal_actions(g, A)
                    .unwrap()
                    .into_iter()
                    .filter_map(|a| {
                        if let LegalAction::ActivateAbility {
                            source,
                            ability_index,
                        } = a
                        {
                            (source == s).then_some(ability_index)
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(indices(&g).len(), 1);
            change(&mut g, s, Modification::RemoveAbility(SA::defender()));
            assert!(!g.object_has_ability(s, &SA::defender()));
            assert_eq!(indices(&g).len(), 2);
            change(
                &mut g,
                s,
                Modification::SetColors(ironsmith::ColorSet::BLUE),
            );
            assert_eq!(indices(&g).len(), 3);
        }
        64324 | 64326 => {
            let s = real(&mut g, c);
            fill(&mut g, 4);
            g.add_counters(s, CounterType::Charge, 3).unwrap();
            attack_one(&mut g, s);
            block(&mut g, &[]);
            let q = deal(&mut g);
            check(&mut g, q, s, 1);
            if c.id == 64324 {
                kill(&mut g, s);
            }
            let mut h = g.clone();
            resolve(&mut h, false);
            assert_eq!(hand(&h, A), 0);
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 3);
        }
        64327 | 64338 => {
            let mut ids = vec![];
            for name in ["Opt", "Shock", "Consider"] {
                ids.push(g.create_object_from_definition(&named(name), A, GY));
            }
            let y = card(&mut g, A, GY);
            cast(&mut g, &c.def, vec![]);
            d.public_check = c.id == 64327;
            pop(&mut g, &mut d);
            assert_eq!(hand(&g, A), 1);
            assert!(g.player(A).unwrap().graveyard.contains(&y));
            assert_eq!(
                ids.iter()
                    .filter(|x| g.player(A).unwrap().graveyard.contains(x))
                    .count(),
                2
            );
            if c.id == 64327 {
                // Removal from a public graveyard identifies the randomly chosen card.
                // A separate reveal prompt is unnecessary if the public zone event identifies it.
                let removed = *ids
                    .iter()
                    .find(|i| !g.players[0].graveyard.contains(i))
                    .unwrap();
                let hand = g.players[0].hand[0];
                let public_move = g
                    .take_pending_trigger_events()
                    .iter()
                    // Resolution may already have dispatched the movement.
                    .chain(g.turn_store.turn_history.event_records.iter().map(|r| &r.event))
                    .filter_map(|e| e.downcast::<ironsmith::events::ZoneChangeEvent>())
                    .any(|e| {
                        e.from == GY
                            && e.from.is_public()
                            && e.to == Hand
                            && e.objects.contains(&removed)
                            && e.result_objects.contains(&hand)
                    });
                assert!(public_move || d.views.contains(&removed) || d.views.contains(&hand));
            }
        }
        64362 => {
            let s = real(&mut g, c);
            let x = place(&mut g, A, &named("Crystal Vein"));
            fund(&mut g, "7");
            fill(&mut g, 4);
            d.batch = vec![P(B), P(A)];
            play(&mut g, A, s, &mut d);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            resolve(&mut g, true);
            assert_eq!((life(&g, A), life(&g, B), hand(&g, A)), (23, 17, 3));
        }
        64459 => {
            let s = real(&mut g, c);
            let y = body(&mut g, B);
            extra(
                &mut g,
                y,
                Effect::deal_damage(21, ChooseSpec::SpecificPlayer(A)),
            );
            assert_eq!(life(&g, A), 1);
            extra(&mut g, s, Effect::lose_life(1));
            assert_eq!(life(&g, A), 0);
        }
        64464 => {
            g.create_object_from_definition(&named("Psychosis Crawler"), A, GY);
            card(&mut g, A, Hand);
            cast(&mut g, &c.def, vec![]);
            resolve(&mut g, true);
            let s = last(&g);
            assert_eq!(pow(&g, s), 1);
            card(&mut g, A, Hand);
            refresh(&mut g);
            assert_eq!(pow(&g, s), 2);
        }
        64465 => {
            for z in [Hand, GY, Lib, Exile] {
                let x = g.create_object_from_definition(&c.def, A, z);
                assert_eq!(
                    (g.current_power(x), g.current_toughness(x)),
                    (Some(0), Some(0))
                );
            }
        }
        64466 => {
            let s = g.create_object_from_definition(&c.def, A, GY);
            let k = g.object(s).unwrap().stable_id;
            let donor = card(&mut g, A, GY);
            let dk = g.object(donor).unwrap().stable_id;
            cast(&mut g, &named("Reanimate"), vec![O(s)]);
            d.chosen = vec![donor];
            d.reject_self = Some(s);
            pop(&mut g, &mut d);
            assert!(
                g.exile.contains(&g.find_object_by_stable_id(dk).unwrap()),
                "other creature should have been exiled"
            );
            let y = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&y));
            assert_eq!(g.exile.len(), 1);
            assert_eq!(pow(&g, y), 3);
        }
        _ => unreachable!(),
    }
}
fn swamp(c: &Case) {
    let mut g = game();
    let mut d = Pick::default();
    match c.id {
        64484 => {
            let s = real(&mut g, c);
            for _ in 0..3 {
                card(&mut g, A, Lib);
            }
            let x = g.create_object_from_definition(&named("Shock"), A, Lib);
            d.chosen = vec![x];
            d.batch = vec![P(B)];
            d.library_order = g
                .player(A)
                .unwrap()
                .library
                .iter()
                .copied()
                .filter(|&z| z != x)
                .collect();
            let e = entry(&g, s, true, 1, vec![]);
            g.push_to_stack(e);
            pop(&mut g, &mut d);
            assert!(d.order_checked);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.player(A).unwrap().library.len(), 3);
            resolve(&mut g, true);
            assert_eq!(life(&g, B), 18);
        }
        64495 => {
            let s = real(&mut g, c);
            let x = place(&mut g, A, &named("Merfolk of the Pearl Trident"));
            place(&mut g, A, &named("Merfolk of the Pearl Trident"));
            refresh(&mut g);
            g.mark_damage(s, 5);
            sba(&mut g);
            assert!(g.battlefield.contains(&s));
            kill(&mut g, x);
            sba(&mut g);
            assert!(!g.battlefield.contains(&s));
        }
        64497 | 64498 => {
            let s = real(&mut g, c);
            let x = body(&mut g, A);
            let a = place(&mut g, A, &named("Firebreathing"));
            attach(&mut g, a, x);
            timing(&mut g, A, Step::Upkeep);
            fund(&mut g, "uur");
            play(&mut g, A, s, &mut Pick::aim(O(x)));
            resolve(&mut g, true);
            assert!(g.object_has_ability(x, &SA::shroud()));
            assert_eq!(
                g.object(a).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
            play(&mut g, A, a, &mut d);
            resolve(&mut g, true);
            assert_eq!(pow(&g, x), 4);
        }
        64503 | 64505 => {
            for gone in [false, true] {
                let mut g = game();
                let t = body(&mut g, B);
                g.tap(t);
                let id = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "w");
                assert!(at(&g, A, id).is_none());
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                d = Pick::aim(O(t));
                d.chosen.push(x);
                play(&mut g, A, id, &mut d);
                assert!(g.is_tapped(x) && !g.is_tapped(y));
                if gone {
                    kill(&mut g, x);
                } else {
                    g.untap(x);
                }
                resolve(&mut g, true);
                assert_eq!(g.exile.len(), 1);
                if !gone {
                    assert_eq!(g.counter_count(x, PLUS), 1);
                }
            }
        }
        64508 => {
            let s = real(&mut g, c);
            for z in [Hand, GY, Lib, Exile, BF] {
                let x = g.create_object_from_definition(&named("Island"), A, z);
                refresh(&mut g);
                assert_eq!(g.current_has_subtype(x, Subtype::Swamp), z == BF);
            }
            assert_eq!(pow(&g, s), 1);
        }
        64547 => {
            let x = body(&mut g, B);
            let y = place(&mut g, A, &named("Daggerfang Duo"));
            let n = pow(&g, y);
            cast(&mut g, &c.def, vec![]);
            resolve(&mut g, true);
            assert_eq!(pow(&g, x), 0);
            assert_eq!(pow(&g, y), n);
            assert_eq!(count(&g, A, Subtype::Squirrel), 3);
        }
        64560 => {
            fill(&mut g, 2);
            announce(&mut g, &c.def, "1u", &mut d);
            assert!(g.stack[0].targets.is_empty());
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 1);
        }
        64562 => {
            let x = body(&mut g, A);
            extra(
                &mut g,
                x,
                Effect::create_token_copy(ChooseSpec::SpecificObject(x)),
            );
            assert_eq!(tokens(&g).len(), 1);
            for p in [A, B] {
                for _ in 0..10 {
                    card(&mut g, p, Lib);
                }
            }
            cast(&mut g, &c.def, vec![]);
            resolve(&mut g, true);
            sba(&mut g);
            assert!(g.battlefield.is_empty());
            assert_eq!(hand(&g, A), 7);
            assert_eq!(g.player(A).unwrap().library.len(), 4);
            assert_eq!(g.player(B).unwrap().library.len(), 3);
            assert_eq!(life(&g, A), 7);
        }
        64585 => {
            let x = enter(&mut g, A, &named("Sol Ring"));
            change(
                &mut g,
                x,
                Modification::SetCardTypes(vec![CardType::Artifact, CardType::Creature]),
            );
            stats(&mut g, x, 2, 2);
            let s = enter(&mut g, A, &c.def);
            let q = drain(&mut g);
            watch(&mut g, q, s, 1, &mut Pick::aim(O(x)));
            resolve(&mut g, true);
            assert_eq!(g.counter_count(x, PLUS), 3);
        }
        64611 | 64612 => {
            use ironsmith::grant_registry::{GrantSource, PlayFromConstraints};
            let y = body(&mut g, B);
            g.tap(y);
            let id = g.create_object_from_definition(&c.def, A, GY);
            g.effect_store.grant_registry.grant_play_from_to_card(
                id,
                GY,
                A,
                PlayFromConstraints::default(),
                GrantSource::Effect {
                    source_id: y,
                    expires_end_of_turn: 2,
                },
            );
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            fund(&mut g, "1w");
            assert!(at(&g, A, id).is_none(), "before other spells");
            g.create_object_from_definition(&named("Shock"), A, GY);
            if c.id == 64611 {
                assert!(at(&g, A, id).is_none(), "one other spell");
            }
            let z = g.create_object_from_definition(&named("Opt"), A, GY);
            play(&mut g, A, id, &mut Pick::aim(O(y)));
            exile(&mut g, z);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&y));
        }
        64619 => {
            let x = g.create_object_from_definition(&named("Willbender"), A, Hand);
            d.chosen.push(x);
            let s = enter(&mut g, A, &c.def);
            triggered(&mut g, s, 1);
            pop(&mut g, &mut d);
            let t = last(&g);
            assert_ne!(s, t);
            assert!(!g.is_face_down(t));
            assert_eq!(g.current_name(t).unwrap(), "Willbender");
            assert!(g.object_has_ability(t, &SA::haste()));
        }
        _ => unreachable!(),
    }
}
fn visit(c: &Case) {
    use ironsmith::{TurnRunner, TurnRunnerState as State};
    let mut g = game();
    let s = real(&mut g, c);
    let p = if c.id == 64632 { B } else { A };
    let other = if p == A { B } else { A };
    turn(&mut g, p);
    let x = body(&mut g, p);
    let t = body(&mut g, p);
    attack(&mut g, &[(x, At::Player(other))]).unwrap();
    if c.id == 64634 {
        g.combat
            .as_mut()
            .unwrap()
            .attackers
            .push(ironsmith::AttackerInfo {
                creature: t,
                target: At::Player(other),
            });
        g.tap(t);
        assert!(!g.creature_attacked_this_turn(t));
    }
    let n = if c.id == 64633 { 2 } else { 1 };
    if c.id == 64631 {
        g.turn.step = Some(Step::EndCombat);
        let mut r = TurnRunner::from_state_for_sync(State::EndCombatPriority);
        r.advance(&mut g, &mut TriggerQueue::new()).unwrap();
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        g.mark_main_phase_started();
    }
    for _ in 0..n {
        stage(&mut g, s, false, 0, vec![]);
    }
    if c.id == 64631 {
        assert!(g.turn_store.additional_phases.is_empty());
    } else {
        assert_eq!(g.turn_store.additional_phases, vec![Phase::Combat; n]);
        g.turn.step = Some(Step::EndCombat);
        let mut r = TurnRunner::from_state_for_sync(State::EndCombatPriority);
        let mut q = TriggerQueue::new();
        r.advance(&mut g, &mut q).unwrap();
        assert!(matches!(r.state(), State::BeginCombat));
        r.advance(&mut g, &mut q).unwrap();
        all(&mut g, q, &mut Pick::default());
        while !g.stack.is_empty() {
            resolve(&mut g, true);
        }
        assert!(!g.is_tapped(x));
        if c.id == 64634 {
            assert!(g.is_tapped(t));
        }
    }
}
fn sword(c: &Case) {
    let mut g = game();
    let mut d = Pick::default();
    match c.id {
        64629 => {
            let s = real(&mut g, c);
            let n = pow(&g, s);
            for p in [A, B] {
                for _ in 0..10 {
                    card(&mut g, p, GY);
                }
                refresh(&mut g);
                assert_eq!(pow(&g, s), n + 3);
            }
        }
        64630 => {
            let s = real(&mut g, c);
            let x = g.create_object_from_definition(&named("Opt"), A, Lib);
            let t = g.create_object_from_definition(&named("Shock"), B, Hand);
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ironsmith::ManaSymbol::Red, 1);
            play(&mut g, B, t, &mut Pick::aim(P(A)));
            assert_eq!(g.stack.last().unwrap().object_id, s);
            d.skip = true;
            pop(&mut g, &mut d);
            assert!(d.views.is_empty());
            assert!(g.player(A).unwrap().library.contains(&x));
            assert_eq!(g.stack.len(), 1);
        }
        64631..=64634 => visit(c),
        64635 | 64636 => {
            cast(&mut g, &c.def, vec![]);
            d.prefer = "Red".into();
            pop(&mut g, &mut d);
            let s = last(&g);
            let x = enter(&mut g, A, &named("White Knight"));
            let y = place(&mut g, B, &named("Goblin Piker"));
            g.remove_summoning_sickness(x);
            attack_one(&mut g, x);
            assert!(!can(&g, x, y));
            if c.id == 64636 {
                exile(&mut g, s);
                assert!(can(&g, x, y));
            }
        }
        64649 => {
            let x = body(&mut g, B);
            let y = place(&mut g, B, &named("Forest"));
            let s = enter(&mut g, A, &c.def);
            let q = drain(&mut g);
            watch(&mut g, q, s, 1, &mut Pick::aim(O(x)));
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            resolve(&mut g, true);
            assert_eq!(g.current_controller(x), Some(A));
            let q = timing(&mut g, A, Step::End);
            all(&mut g, q, &mut Pick::aim(O(y)));
            assert_eq!(g.stack[0].targets, vec![O(y)]);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(x), 3);
        }
        64664 => {
            let x = place(&mut g, A, &c.faces[0]);
            let y = body(&mut g, B);
            attack_one(&mut g, x);
            block(&mut g, &[(y, x)]);
            announce(&mut g, &named("Opt"), "u", &mut d);
            assert!(ironsmith::combat_state::is_blocked(
                g.combat.as_ref().unwrap(),
                x
            ));
            fill(&mut g, 2);
            resolve(&mut g, true);
            deal(&mut g);
            assert_eq!(life(&g, B), 20);
            assert!(g.damage_on(y) > 0);
        }
        64677..=64712 => {
            let s = real(&mut g, c);
            let x = body(&mut g, A);
            attach(&mut g, s, x);
            if c.id == 64677 {
                use ironsmith::events::{DamageEvent, DamageTarget, EventCause};
                turn(&mut g, B);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::CombatDamage);
                let mut keys = vec![];
                for n in ["Island", "Opt"] {
                    let t = g.create_object_from_definition(&named(n), A, Lib);
                    keys.push(g.object(t).unwrap().stable_id);
                }
                let ev = ironsmith::TriggerEvent::new_with_provenance(
                    DamageEvent::with_cause(
                        x,
                        DamageTarget::Player(B),
                        5,
                        true,
                        EventCause::combat_damage(x),
                    ),
                    Default::default(),
                );
                g.queue_trigger_event(ev.provenance(), ev);
                triggered(&mut g, s, 1);
                resolve(&mut g, true);
                g.turn.priority_player = Some(A);
                fund(&mut g, "u");
                assert_eq!(g.exile.len(), 2);
                let land = g.find_object_by_stable_id(keys[0]).unwrap();
                let spell = g.find_object_by_stable_id(keys[1]).unwrap();
                assert!(at(&g, A, spell).is_some());
                assert!(
                    !ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::PlayLand{land_id}if *land_id==land))
                );
            } else {
                let y = if c.id == 64680 || c.id == 64682 {
                    g.create_object_from_definition(&named("Plains"), A, Lib);
                    place(&mut g, A, &named("Steppe Lynx"))
                } else {
                    body(&mut g, B)
                };
                if c.id == 64697 {
                    change(&mut g, x, Modification::AddAbility(SA::trample()));
                    stats(&mut g, y, 8, 1);
                }
                if c.id == 64687 {
                    stats(&mut g, y, 8, 8);
                }
                if c.id == 64695 {
                    stats(&mut g, y, 1, 12);
                }
                let q = attack_one(&mut g, x);
                if c.id == 64687 {
                    check(&mut g, q, s, 1);
                    resolve(&mut g, true);
                }
                if matches!(c.id, 64687 | 64695 | 64697) {
                    block(&mut g, &[(y, x)]);
                } else {
                    block(&mut g, &[]);
                }
                let k = g.object(x).unwrap().stable_id;
                let q = deal(&mut g);
                sba(&mut g);
                match c.id {
                    64680 | 64682 => {
                        let z = g.object(y).unwrap().stable_id;
                        watch(&mut g, q, s, 1, &mut Pick::aim(O(y)));
                        if c.id == 64682 {
                            kill(&mut g, y);
                        }
                        resolve(&mut g, true);
                        if c.id == 64682 {
                            assert_eq!(g.player(A).unwrap().library.len(), 1);
                        } else {
                            let t = g.find_object_by_stable_id(z).unwrap();
                            assert_ne!(t, y);
                            assert_eq!(count(&g, A, Subtype::Plains), 1);
                            triggered(&mut g, t, 1);
                            resolve(&mut g, true);
                            assert_eq!(pow(&g, t), 2);
                        }
                    }
                    64687 => {
                        check(&mut g, q, s, 1);
                        assert!(!g.battlefield.contains(&x));
                        resolve(&mut g, true);
                        let z = g.find_object_by_stable_id(k).unwrap();
                        assert_eq!(g.object(z).unwrap().zone, GY);
                        assert_eq!(g.counter_count(z, PLUS), 0);
                    }
                    64695 => {
                        check(&mut g, q, s, 1);
                        assert!(g.battlefield.contains(&y));
                        resolve(&mut g, true);
                        assert!(!g.battlefield.contains(&y) && g.battlefield.contains(&x));
                        assert_eq!(g.exile.len(), 1);
                    }
                    64697 => {
                        let z = g.find_object_by_stable_id(k).unwrap();
                        assert_eq!(g.object(z).unwrap().zone, GY);
                        watch(&mut g, q, s, 1, &mut Pick::aim(O(z)));
                        resolve(&mut g, true);
                        assert_eq!(hand(&g, A), 1);
                        assert_eq!(life(&g, A), 23);
                    }
                    64700 => {
                        check(&mut g, q, s, 1);
                        for mill in [true, false] {
                            let mut h = g.clone();
                            fill(&mut h, 2);
                            let z = h.create_object_from_definition(
                                &named("Opt"),
                                A,
                                if mill { Lib } else { GY },
                            );
                            let k = h.object(z).unwrap().stable_id;
                            let mut dm = Pick {
                                mill,
                                ..Default::default()
                            };
                            pop(&mut h, &mut dm);
                            assert_eq!(h.stack.len(), 1);
                            assert_eq!(h.object(h.stack[0].object_id).unwrap().stable_id, k);
                        }
                    }
                    64712 => {
                        check(&mut g, q, s, 1);
                        let n = life(&g, B);
                        card(&mut g, A, Hand);
                        card(&mut g, B, Hand);
                        card(&mut g, B, Hand);
                        resolve(&mut g, true);
                        assert_eq!((life(&g, A), life(&g, B)), (21, n - 2));
                    }
                    _ => unreachable!(),
                }
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "summon" => summon(c),
        "sun" => sun(c),
        "superior" => superior(c),
        "swamp" => swamp(c),
        "sword" => sword(c),
        "unsupported:subject-mismatch" => mismatch(c),
        _ => unreachable!(),
    }
}
