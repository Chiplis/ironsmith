//! Protean Thaumaturge through Pyrophobia.
use super::myriad::fund;
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CardType as T, CombatState,
    DecisionMaker, ManaCost, SelectObjectsContext, StackEntry, Step, Subtype, Target, TriggerQueue,
    Until,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
const P: CounterType = CounterType::PlusOnePlusOne;
fn table(n: usize) -> GameState {
    let mut g = GameState::new((0..n).map(|i| format!("Player {i}")).collect(), 40);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn named(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn stack(g: &mut GameState, mut q: TriggerQueue, id: ObjectId) -> usize {
    q.entries.retain(|e| e.source == id);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn ready(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
}
fn attack(g: &mut GameState, ds: &[(ObjectId, At)]) -> TriggerQueue {
    ready(g);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut combat, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(combat);
    q
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, x: ObjectId, n: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn fighter(g: &mut GameState, p: PlayerId, sub: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Fighter")
        .card_types(vec![T::Creature])
        .subtypes(vec![sub])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    place(g, &d, p)
}
fn named_a(g: &mut GameState, n: &str, r: &str) -> ObjectId {
    place(g, &named(n, r), A)
}
fn vanilla(g: &mut GameState) -> ObjectId {
    fighter(g, A, Subtype::Goblin)
}
fn go(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    attack(
        g,
        &ids.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    )
}
fn filler(g: &mut GameState, p: PlayerId, t: T, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Filler")
        .card_types(vec![t])
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn body(sub: Subtype, n: i32, mv: u32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Guest")
        .card_types(vec![T::Creature])
        .subtypes(vec![sub])
        .mana_cost(ManaCost::from_generic(mv))
        .power_toughness(PowerToughness::fixed(n, n))
}
use Target::{Object as O, Player as Pl};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L, Stack as Z};
use ironsmith::{Effect, EffectContext, EffectExecutor, LegalAction};
#[derive(Default)]
struct Decide {
    red: bool,
    reverse: bool,
    options: Vec<String>,
    seen: Vec<(PlayerId, usize, usize)>,
    targets: Vec<Target>,

    no: bool,
    prefer: Vec<ObjectId>,
    public: Vec<ObjectId>,
    choices: Vec<PlayerId>,
    limits: Vec<Option<usize>>,
    allowed: Vec<ObjectId>,
    record: Vec<(PlayerId, usize, usize, usize)>,
}
impl DecisionMaker for Decide {
    fn decide_distribute(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        if let Some(t) = self.targets.first()
            && c.targets.iter().any(|v| &v.target == t)
        {
            return vec![(t.clone(), c.total)];
        }
        First.decide_distribute(g, c)
    }

    fn decide_order(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        let mut v = c.items.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        if self.reverse {
            assert_eq!(c.player, A);
            v.reverse();
        }
        v
    }

    fn decide_colors(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::ColorsContext,
    ) -> Vec<ironsmith::Color> {
        vec![
            if self.red {
                ironsmith::Color::Red
            } else {
                ironsmith::Color::Green
            };
            c.count as usize
        ]
    }
    fn decide_text(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::TextInputContext,
    ) -> String {
        "Grizzly Bears".into()
    }

    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        c.min.max(c.max.min(1))
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.choices.push(c.player);
        self.options.extend(
            c.options
                .iter()
                .filter(|o| o.legal)
                .map(|o| o.description.clone()),
        );
        for o in &c.options {
            if o.legal
                && (o.description == "Warrior"
                    || o.description == if self.red { "Red" } else { "Green" })
            {
                return vec![o.index];
            }
        }
        for o in &c.options {
            if o.legal
                && (o.description == "Confirm payment"
                    || o.description.to_lowercase() == if self.no { "snitch" } else { "silence" })
            {
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        _: PlayerId,
        ids: &[ObjectId],
        ctx: &ironsmith::decisions::context::ViewCardsContext,
    ) {
        if ctx.public {
            self.public.extend(ids);
        }
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.seen.push((
            c.player,
            g.players[0].hand.len(),
            g.players[0].graveyard.len(),
        ));
        assert!(self.seen.len() < 4);
        if !self.targets.is_empty() {
            return self.targets.clone();
        }
        let r = &c.requirements[0];
        self.limits.push(r.max_targets);
        for &i in &self.prefer {
            if r.legal_targets.contains(&O(i)) {
                return vec![O(i)];
            }
        }
        if r.legal_targets.contains(&Pl(B)) {
            return vec![Pl(B)];
        }
        First.decide_targets(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.record.push((
            c.player,
            g.players[0].hand.len() + g.players[1].hand.len(),
            g.battlefield.len(),
            g.players[0].life as usize,
        ));
        let mut v = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect::<Vec<_>>();
        if !self.allowed.is_empty() {
            v.retain(|id| self.allowed.contains(id));
        }
        v.sort_by_key(|x| {
            self.prefer
                .iter()
                .position(|i| i == x)
                .unwrap_or(usize::MAX)
        });
        v.truncate(if self.no {
            c.min
        } else {
            c.max.unwrap_or(v.len())
        });
        v
    }
}
fn pop(g: &mut GameState, dm: &mut Decide) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn yes(g: &mut GameState) {
    pop(g, &mut Decide::default());
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>, n: u32) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Z);
    if n > 0 {
        g.object_mut(x).unwrap().x_value = Some(n);
    }
    g.push_to_stack(StackEntry::new(x, p).with_targets(ts).with_x(n));
    x
}
fn ability(g: &mut GameState, x: ObjectId, trig: bool, ts: Vec<Target>) {
    let (i, prog) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if !trig => Some((i, a.effects)),
            AbilityKind::Triggered(t) if trig => Some((i, t.effects)),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(x, A, prog)
            .with_ability_index(i)
            .with_targets(ts),
    );
}
fn activate(g: &mut GameState, x: ObjectId, dm: &mut Decide) {
    let action = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
        .unwrap();
    super::myriad::act(g, A, action, dm).unwrap();
}
fn plain(t: T, n: u32) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Test")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(n));
    if t == T::Creature {
        d = d.power_toughness(PowerToughness::fixed(3, 3));
    }
    if matches!(t, T::Instant | T::Sorcery) {
        d = d.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    d.build()
}
fn cast(g: &mut GameState, x: ObjectId, dm: &mut Decide) {
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .unwrap();
    super::myriad::act(g, A, a, dm).unwrap();
}
fn cards(g: &mut GameState, n: usize) {
    for _ in 0..n {
        filler(g, A, T::Land, L);
    }
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn offers(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
        .collect()
}
fn after(g: &mut GameState, x: ObjectId) -> usize {
    let q = drain(g);
    stack(g, q, x)
}
fn enter(g: &mut GameState, d: &CardDefinition, dm: &mut Decide) -> ObjectId {
    let t = spell(g, d, A, vec![], 0);
    let k = g.object(t).unwrap().stable_id;
    pop(g, dm);
    g.find_object_by_stable_id(k).unwrap()
}
fn draw(g: &mut GameState, n: i32) {
    let src = g.new_object_id();
    let result = ironsmith::effects::DrawCardsEffect::you(n)
        .execute(g, &mut EffectContext::new(src, A, &mut Decide::default()))
        .unwrap();
    for e in result.events {
        g.queue_trigger_event(e.provenance(), e);
    }
}
fn start(g: &mut GameState, x: ObjectId) -> usize {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, q, x)
}
fn modes(g: &mut GameState, c: &Case, ms: Vec<usize>) {
    let e = g.stack.last().unwrap();
    if !e.targets.is_empty() {
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(e.object_id),
            Some(&ms),
        );
        let assignments =
            ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
        g.stack.last_mut().unwrap().target_assignments = assignments;
    }
    g.stack.last_mut().unwrap().chosen_modes = Some(ms);
}
use ironsmith::{
    combat_state::declare_blockers, decision::BlockerDeclaration,
    game_loop::apply_blocker_declarations,
};
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let ds = ds
        .iter()
        .map(|&(b, x)| BlockerDeclaration {
            blocker: b,
            blocking: x,
        })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    apply_blocker_declarations(g, &mut combat, &mut q, &ds, B).unwrap();
    g.combat = Some(combat);
    q
}
fn damage(g: &mut GameState) {
    g.turn.step = Some(Step::CombatDamage);
    let state = g.combat.clone().unwrap();
    ironsmith::execute_combat_damage_step(g, &state, false);
}

fn legal(g: &GameState, ds: &[(ObjectId, ObjectId)]) -> bool {
    let mut h = g.clone();
    h.turn.step = Some(Step::DeclareBlockers);
    let mut co = h.combat.take().unwrap();
    h.combat = Some(co.clone());
    declare_blockers(&h, &mut co, ds.to_vec()).is_ok()
}
fn upkeep(g: &mut GameState, x: ObjectId) {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    assert!(stack(g, q, x) > 0);
}
fn step(g: &mut GameState, st: Step) -> TriggerQueue {
    g.turn.phase = if st == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(st);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn runq(g: &mut GameState, mut q: TriggerQueue, d: &mut Decide) {
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap();
}
fn wrath(g: &mut GameState) {
    spell(
        g,
        &named("Akroma's Vengeance", "akroma-s-vengeance"),
        A,
        vec![],
        0,
    );
    yes(g);
}
fn pro(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        50517 => {
            let x = place(&mut g, &c.def, A);
            let y = enter(&mut g, &named("Hopeful Eidolon", "hopeful-eidolon"), &mut d);
            let q = drain(&mut g);
            d.prefer.push(y);
            runq(&mut g, q, &mut d);
            assert_eq!(g.stack[0].targets, vec![O(y)]);
            yes(&mut g);
            assert_eq!(g.current_name(x).unwrap(), "Hopeful Eidolon");
        }
        50574 => {
            let y = fighter(&mut g, B, Subtype::Elf);
            let x = enter(&mut g, &c.def, &mut d);
            assert_eq!(after(&mut g, x), 1);
            g.move_object_by_effect(x, G).unwrap();
            for knight in [true, false] {
                let mut h = g.clone();
                if knight {
                    fighter(&mut h, A, Subtype::Knight);
                }
                yes(&mut h);
                assert!(h.is_tapped(y));
                assert_eq!(h.counter_count(y, CounterType::Stun), u32::from(knight));
            }
        }
        50595 | 50597 => {
            let x = place(&mut g, &c.def, A);
            let mut b = body(Subtype::Elf, 8, 3);
            if c.id == 50597 {
                b = b.protection_from(ironsmith::ColorSet::GREEN);
            }
            let y = place(&mut g, &b.build(), B);
            go(&mut g, &[x]);
            block(&mut g, &[(y, x)]);
            let cs = g.combat.clone().unwrap();
            g.turn.step = Some(Step::CombatDamage);
            let n = g.current_power(x).unwrap();
            // The damage step consumes recorded allocations. Put nothing
            // on the blocker and let the legality check validate assigning
            // all remaining damage to the defending player.
            g.set_combat_damage_assignment_for_player(A, x, y, 0).unwrap();
            ironsmith::execute_combat_damage_step_with_dm(&mut g, &cs, false, &mut d);
            assert_eq!(g.players[1].life, 20 - n);
            assert_eq!(g.damage_on(y), 0);
        }
        50604 => {
            g.turn.turn_number = 1;
            for _ in 0..2 {
                let x = put(&mut g, &c.def, H);
                let p = c
                    .def
                    .abilities
                    .iter()
                    .find_map(|a| match &a.kind {
                        AbilityKind::Static(s) => s.pregame_action_effects(),
                        _ => None,
                    })
                    .unwrap()
                    .to_vec();
                g.reveal_opening_hand_card(x);
                g.push_to_stack(StackEntry::ability(x, A, p));
                yes(&mut g);
            }
            let q = step(&mut g, Step::Upkeep);
            assert_eq!(q.entries.len(), 2);
            runq(&mut g, q, &mut d);
            for _ in 0..2 {
                yes(&mut g);
                assert_eq!(g.players[0].life, 26);
            }
        }
        50614 => {
            let s = place(&mut g, &c.def, A);
            fighter(&mut g, A, Subtype::Elf);
            wrath(&mut g);
            assert!(g.battlefield.is_empty());
            assert_eq!(after(&mut g, s), 1);
            yes(&mut g);
            assert_eq!(g.battlefield.len(), 1);
            assert!(g.current_has_subtype(g.battlefield[0], Subtype::Elf));
        }
        50629 => {
            for face in &c.faces {
                g.register_linked_face_definition(face);
            }
            let x = place(&mut g, &c.def, A);
            let y = place(&mut g, &plain(T::Creature, 0), A);
            g.tap(y);
            let q = go(&mut g, &[x]);
            d.prefer.push(y);
            runq(&mut g, q, &mut d);
            yes(&mut g);
            let z = g.exile[0];
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            g.combat = None;
            cards(&mut g, 1);
            for remove in [false, true] {
                let mut h = g.clone();
                if remove {
                    h.move_object_by_effect(x, G).unwrap();
                }
                cast(&mut h, z, &mut d);
                after(&mut h, x);
                assert_eq!(h.stack.len(), if remove { 1 } else { 2 });
                if !remove {
                    yes(&mut h);
                    assert_eq!(h.players[0].hand.len(), 1);
                    assert_eq!(h.current_name(x).unwrap(), "Prowl, Pursuit Vehicle");
                }
            }
        }
        50637 => {
            let x = place(&mut g, &c.def, A);
            let y = place(&mut g, &body(Subtype::Elf, 4, 2).build(), B);
            go(&mut g, &[x]);
            let mut h = g.clone();
            set(&mut h, y, 1);
            assert!(!legal(&h, &[(y, x)]));
            block(&mut g, &[(y, x)]);
            set(&mut g, y, 1);
            damage(&mut g);
            assert_eq!(g.players[1].life, 20);
            assert_eq!(g.damage_on(x), 1);
        }
        50641 => {
            let s = place(&mut g, &c.def, A);
            let y = g.create_token_object_from_definition(&plain(T::Creature, 1), B, F);
            change(&mut g, y, Modification::ChangeController(A));
            g.push_to_stack(StackEntry::ability(y, A, vec![Effect::sacrifice_source()]));
            yes(&mut g);
            assert_eq!(after(&mut g, s), 1);
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            yes(&mut g);
            assert_eq!(g.counter_count(s, P), 1);
        }
        50659 => {
            let x = put(&mut g, &c.def, H);
            fund(&mut g, "2b");
            cast(&mut g, x, &mut d);
            yes(&mut g);
            assert_eq!(g.players[1].life, 17);
            assert!(g.players[1].library.is_empty());
        }
        50660 => {
            for i in 0..2 {
                let x = put(&mut g, &plain(T::Enchantment, 1), H);
                fund(&mut g, "1");
                cast(&mut g, x, &mut d);
                assert_eq!(g.stack.len(), 1);
                yes(&mut g);
                if i == 0 {
                    place(&mut g, &c.def, A);
                }
            }
            assert_eq!(g.battlefield.len(), 3);
        }
        50661 => {
            let x = place(&mut g, &c.def, A);
            let n = g.current_power(x).unwrap();
            for _ in usize::from(g.current_card_types(x).unwrap().contains(&T::Enchantment))..4 {
                filler(&mut g, A, T::Enchantment, F);
            }
            assert_eq!(start(&mut g.clone(), x), 0);
            let y = filler(&mut g, A, T::Enchantment, F);
            assert_eq!(start(&mut g, x), 1);
            for before in [false, true] {
                let mut h = g.clone();
                if before {
                    h.move_object_by_effect(y, G).unwrap();
                }
                yes(&mut h);
                if !before {
                    h.move_object_by_effect(y, G).unwrap();
                }
                assert_eq!(h.current_power(x), Some(if before { n } else { n + 4 }));
            }
        }
        _ => unreachable!(),
    }
}
fn discard(g: &mut GameState, p: PlayerId) {
    spell(g, &named("Mind Rot", "mind-rot"), p, vec![Pl(A)], 0);
    yes(g);
}
fn psychic(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        50668..=50671 => {
            let s = place(&mut g, &c.def, A);
            let a = vanilla(&mut g);
            let b = vanilla(&mut g);
            let x = vanilla(&mut g);
            let y = vanilla(&mut g);
            let t = put(
                &mut g,
                &named("Dauntless Onslaught", "dauntless-onslaught"),
                H,
            );
            if c.id == 50671 {
                let mut split = subject(&json!({"route":"fire-ice","faces":["Fire","Ice"]}));
                for face in &split {
                    g.register_linked_face_definition(face);
                }
                put(&mut g, &split.remove(0), L);
                g.create_object_from_definition(&plain(T::Creature, 3), B, L);
            } else {
                put(&mut g, &plain(T::Artifact, 1), L);
            }
            fund(&mut g, "2w");
            d.targets = vec![O(a), O(b)];
            cast(&mut g, t, &mut d);
            after(&mut g, s);
            assert_eq!(g.stack.len(), 2);
            let old = d.targets.clone();
            let choices = match c.id {
                50669 => vec![old.clone(), vec![O(x), O(b)], vec![O(x), O(y)]],
                50670 => vec![vec![O(a)], vec![O(x), O(x)], vec![O(x), O(s)]],
                _ => vec![vec![O(x), O(y)]],
            };
            for choice in choices {
                let mut h = g.clone();
                let mut dm = Decide {
                    targets: choice.clone(),
                    ..Default::default()
                };
                let out = resolve_stack_entry_with(&mut h, &mut dm);
                assert!(dm.seen.iter().any(|&(p, _, _)| p == A));
                if c.id == 50670 {
                    assert_eq!(h.stack[0].targets, old);
                } else {
                    out.unwrap().expect_complete();
                    assert_eq!(h.stack[0].targets, choice);
                    assert_eq!(h.stack.len(), 1);
                }
            }
        }
        50680 => {
            let x = place(&mut g, &c.def, A);
            let y = vanilla(&mut g);
            fund(&mut g, "2");
            activate(&mut g, x, &mut d);
            pop(&mut g, &mut d);
            assert!(g.current_has_subtype(y, Subtype::Warrior));
            assert!(
                !d.options
                    .iter()
                    .any(|s| s == "Artifact" || s == "Legendary")
            );
        }
        50685 => {
            let y = vanilla(&mut g);
            put(&mut g, &plain(T::Artifact, 2), L);
            let s = enter(&mut g, &c.def, &mut d);
            d.prefer.push(y);
            let q = drain(&mut g);
            runq(&mut g, q, &mut d);
            assert!(d.seen.is_empty());
            pop(&mut g, &mut d);
            assert_eq!(g.counter_count(s, P), 1);
            let q = drain(&mut g);
            runq(&mut g, q, &mut d);
            assert_eq!(d.seen, vec![(A, 0, 1)]);
            assert_eq!(g.stack[0].targets, vec![O(y)]);
            yes(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
        }
        50696 => {
            let x = put(&mut g, &c.def, H);
            place(&mut g, &named("Glacial Chasm", "glacial-chasm"), B);
            discard(&mut g, B);
            let q = drain(&mut g);
            assert_eq!(q.entries.len(), 1);
            runq(&mut g, q, &mut d);
            yes(&mut g);
            assert_eq!(g.players[1].life, 15);
            assert!(!g.players[0].hand.contains(&x));
        }
        50708 => {
            for _ in 0..3 {
                filler(&mut g, A, T::Land, G);
                filler(&mut g, B, T::Land, L);
            }
            filler(&mut g, B, T::Land, L);
            spell(&mut g, &c.def, A, vec![Pl(B)], 0);
            yes(&mut g);
            assert_eq!(g.players[1].graveyard.len(), 3);
            assert_eq!(g.players[0].library.len(), 3);
            assert_eq!(g.players[0].graveyard.len(), 1);
            assert_eq!(g.current_name(g.players[0].graveyard[0]).unwrap(), c.name);
        }
        50719 => {
            for life in [3, 4] {
                let mut h = game();
                named_a(&mut h, "Platinum Angel", "platinum-angel");
                h.players[0].life = -2;
                h.players[1].life = life;
                spell(&mut h, &c.def, A, vec![Pl(B)], 0);
                yes(&mut h);
                assert_eq!(
                    (h.players[0].life, h.players[1].life),
                    if life == 3 { (3, -2) } else { (-2, 4) }
                );
            }
        }
        50725 => {
            let s = place(&mut g, &c.def, A);
            filler(&mut g, A, T::Land, H);
            cards(&mut g, 3);
            draw(&mut g, 3);
            assert_eq!(after(&mut g, s), 3);
            for _ in 0..3 {
                yes(&mut g);
            }
            assert_eq!(g.players[1].life, 17);
        }
        _ => unreachable!(),
    }
}
fn pulse(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        50749 => {
            let s = place(&mut g, &c.def, A);
            fund(&mut g, "3");
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .filter(|v| matches!(v,LegalAction::ActivateAbility{source,..} if *source==s))
                .last()
                .unwrap();
            super::myriad::act(&mut g, A, a, &mut d).unwrap();
            let town = CardDefinitionBuilder::new(CardId::new(), "Town")
                .card_types(vec![T::Land])
                .subtypes(vec![Subtype::Town])
                .build();
            for _ in 0..3 {
                put(&mut g, &town, F);
            }
            yes(&mut g);
            put(&mut g, &town, F);
            assert_eq!(g.current_power(s), Some(3));
        }
        50753 => {
            let y = put(&mut g, &c.def, H);
            super::myriad::act(&mut g, A, LegalAction::PlayLand { land_id: y }, &mut d).unwrap();
            let x = g.battlefield[0];
            assert!(g.is_tapped(x));
            after(&mut g, x);
            assert_eq!(g.stack.len(), 1);
            g.untap(x);
            yes(&mut g);
            assert!(g.battlefield.contains(&x) && g.is_tapped(x));
        }
        50755 => {
            let s = place(&mut g, &c.def, A);
            let x = vanilla(&mut g);
            let y = fighter(&mut g, B, Subtype::Human);
            let q = step(&mut g, Step::Upkeep);
            d.targets = vec![O(x), O(y)];
            runq(&mut g, q, &mut d);
            assert_eq!(g.stack.len(), 1, "two legal MV-zero nonland permanents");
            assert_eq!(g.stack[0].targets, d.targets);
            d.no = true;
            pop(&mut g, &mut d);
            assert_eq!(g.current_controller(x), Some(A));
            g.move_object_by_effect(y, G).unwrap();
            let q = step(&mut g, Step::Upkeep);
            stack(&mut g, q, s);
            assert!(g.stack.is_empty());
        }
        50758 => {
            let x = place(&mut g, &c.def, A);
            let q = go(&mut g, &[x]);
            assert_eq!(stack(&mut g, q, x), 1);
            fighter(&mut g, A, Subtype::Dinosaur);
            yes(&mut g);
            assert_eq!(g.counter_count(x, CounterType::Stun), 1);
        }
        50764 => {
            let x = place(&mut g, &named("Blind Hunter", "blind-hunter"), A);
            let y = vanilla(&mut g);
            g.move_object_by_effect(x, G).unwrap();
            let q = drain(&mut g);
            d.prefer.push(y);
            runq(&mut g, q, &mut d);
            yes(&mut g);
            let z = g.exile[0];
            for pull in [true, false] {
                let mut h = g.clone();
                if pull {
                    spell(&mut h, &c.def, A, vec![O(z)], 0);
                    yes(&mut h);
                    assert!(h.exile.is_empty());
                }
                h.move_object_by_effect(y, G).unwrap();
                assert_eq!(drain(&mut h).entries.len(), usize::from(!pull));
            }
        }
        50771 | 50772 => {
            let x = place(&mut g, &c.def, A);
            let y = fighter(&mut g, A, Subtype::Sliver);
            for t in [x, y] {
                g.mark_damage(t, 42);
            }
            let mut reversed = g.clone();
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::check_and_apply_sbas_with(&mut g, &mut q, &mut d).unwrap();
            if c.id == 50771 {
                let mut rev = Decide {
                    reverse: true,
                    ..Default::default()
                };
                ironsmith::game_loop::check_and_apply_sbas_with(
                    &mut reversed,
                    &mut TriggerQueue::new(),
                    &mut rev,
                )
                .unwrap();
                assert!(rev.public.is_empty());
                assert_eq!(reversed.players[0].library.len(), 2);
                assert_eq!(
                    g.current_name(g.players[0].library[0]),
                    reversed.current_name(reversed.players[0].library[1])
                );
            }
            assert_eq!(g.players[0].library.len(), 2);
            assert!(d.public.is_empty());
            assert!(g.players[0].graveyard.is_empty());
        }
        50773..=50775 => {
            place(&mut g, &c.def, A);
            let mut n = 0;
            for red in if c.id == 50774 {
                vec![true, false]
            } else {
                vec![c.id == 50773]
            } {
                let x = named_a(&mut g, "Forest", "forest");
                let idx = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find_map(|a| match a {
                        LegalAction::ActivateManaAbility {
                            source,
                            ability_index,
                        } if source == x => Some(ability_index),
                        _ => None,
                    })
                    .unwrap();
                d.red = red;
                ironsmith::special_actions::perform_activate_mana_ability(
                    &mut g, A, x, idx, &mut d,
                )
                .unwrap();
                n += 1;
                let p = &g.players[0].mana_pool;
                assert_eq!(p.total(), n);
                assert_eq!(p.red, u64::from(c.id != 50775));
                assert_eq!(p.green, u64::from(!red));
            }
        }
        _ => unreachable!(),
    }
}
fn puppet(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        50781 => {
            let t = creature(&mut g, "Target", 4, 4);
            spell(&mut g, &c.def, A, vec![O(t)], 0);
            yes(&mut g);
            assert_eq!(g.damage_on(t), 0);
            assert_eq!(g.counter_count(t, CounterType::MinusOneMinusOne), 3);
            spell(&mut g, &c.def, A, vec![Pl(B)], 0);
            yes(&mut g);
            assert_eq!(g.players[1].life, 17);
        }
        50784 => {
            let t = vanilla(&mut g);
            g.mark_damage(t, 2);
            spell(&mut g, &c.def, A, vec![O(t)], 0);
            yes(&mut g);
            assert_eq!(g.counter_count(t, CounterType::MinusOneMinusOne), 1);
            assert_eq!(g.damage_on(t), 3);
        }
        50791 => {
            let x = put(&mut g, &c.def, H);
            fund(&mut g, "4r");
            assert!(offers(&g, x).is_empty());
            let t = vanilla(&mut g);
            d.targets = vec![Pl(B), O(t)];
            cast(&mut g, x, &mut d);
            yes(&mut g);
            assert_eq!(g.damage_on(t), 3);
            assert_eq!(g.players[1].life, 17);
        }
        50795 | 50796 => {
            let s = place(&mut g, &c.def, A);
            let t = vanilla(&mut g);
            if c.id == 50796 {
                fighter(&mut g, A, Subtype::Homunculus);
            }
            upkeep(&mut g, s);
            yes(&mut g);
            assert!(g.battlefield.contains(&t) && g.battlefield.contains(&s));
            assert_eq!(g.players[0].graveyard.len(), usize::from(c.id == 50796));
            assert_eq!(g.players[0].life, 20);
        }
        50798 => {
            let s = place(&mut g, &c.def, A);
            let t = vanilla(&mut g);
            attach(&mut g, s, t);
            let y = g.move_object_by_effect(t, G).unwrap();
            let mut q = drain(&mut g);
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
            assert_eq!(stack(&mut g, q, s), 1);
            fund(&mut g, "uuu");
            for gone in [true, false] {
                let mut h = g.clone();
                if gone {
                    h.move_object_by_effect(y, X).unwrap();
                }
                yes(&mut h);
                assert_eq!(h.players[0].hand.len(), if gone { 0 } else { 2 });
                assert_eq!(h.players[0].mana_pool.total(), if gone { 3 } else { 0 });
            }
        }
        50799 => {
            let s = place(&mut g, &c.def, A);
            let t = vanilla(&mut g);
            d.prefer.push(t);
            fund(&mut g, "u");
            activate(&mut g, s, &mut d);
            assert!(!g.is_tapped(t));
            for no in [false, true] {
                let mut h = g.clone();
                pop(
                    &mut h,
                    &mut Decide {
                        no,
                        ..Default::default()
                    },
                );
                assert_eq!(h.is_tapped(t), !no);
            }
        }
        50822..=50825 => {
            if c.id == 50824 {
                for p in [A, B] {
                    let mut h = game();
                    spell(&mut h, &c.def, A, vec![], 0);
                    yes(&mut h);
                    put(&mut h, &plain(T::Artifact, 1), H);
                    spell(
                        &mut h,
                        &named("Duress", "duress"),
                        p,
                        vec![Pl(if p == B { A } else { B })],
                        0,
                    );
                    if p == A {
                        h.create_object_from_definition(&plain(T::Artifact, 1), B, H);
                    }
                    yes(&mut h);
                    let q = drain(&mut h);
                    assert_eq!(q.entries.len(), usize::from(p == B));
                    if p == B {
                        runq(&mut h, q, &mut d);
                        yes(&mut h);
                        assert_eq!(h.players[0].hand.len(), 1);
                    }
                }
            }
            let delayed = c.id == 50824 || c.id == 50825;
            if delayed {
                spell(&mut g, &c.def, A, vec![], 0);
                yes(&mut g);
            } else {
                put(&mut g, &c.def, H);
            }
            filler(&mut g, A, T::Land, H);
            if delayed {
                filler(&mut g, A, T::Land, H);
            }
            let p = if c.id == 50822 { A } else { B };
            discard(&mut g, p);
            assert!(g.players[0].hand.is_empty());
            let q = drain(&mut g);
            assert_eq!(q.entries.len(), usize::from(p == B));
            runq(&mut g, q, &mut d);
            if p == B {
                yes(&mut g);
            }
            assert_eq!(g.players[0].hand.len(), if delayed { 2 } else { 0 });
            let q = step(&mut g, Step::End);
            assert_eq!(q.entries.len(), usize::from(c.id == 50823));
            if c.id == 50823 {
                runq(&mut g, q, &mut d);
                yes(&mut g);
                assert_eq!(g.players[0].hand.len(), 1);
                assert_eq!(g.current_name(g.players[0].hand[0]).unwrap(), c.name);
            }
        }
        _ => unreachable!(),
    }
}
fn purge(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        50831 | 50832 | 50834 => {
            let s = place(&mut g, &c.def, A);
            let t = vanilla(&mut g);
            if c.id == 50832 {
                wrath(&mut g);
            } else {
                g.move_object_by_effect(t, G).unwrap();
            }
            assert_eq!(after(&mut g, s), 1);
            yes(&mut g);
            assert_eq!(g.exile.len(), 1);
            if c.id == 50832 {
                assert!(g.battlefield.is_empty());
                assert!(step(&mut g, Step::Upkeep).entries.is_empty());
            } else {
                let p = if c.id == 50831 { B } else { A };
                if p == B {
                    change(&mut g, s, Modification::ChangeController(B));
                }
                g.turn.active_player = p;
                g.player_mut(p)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Colorless, 4);
                upkeep(&mut g, s);
                if p == A {
                    change(&mut g, s, Modification::ChangeController(B));
                }
                yes(&mut g);
                assert_eq!(g.player(p).unwrap().life, 18);
                let y = *g.battlefield.iter().find(|&&i| i != s).unwrap();
                assert_eq!(g.current_controller(y), Some(p));
            }
        }
        50836 => {
            let s = place(&mut g, &c.def, A);
            let t = place(&mut g, &body(Subtype::Human, 1, 1).shroud().build(), B);
            vanilla(&mut g);
            upkeep(&mut g, s);
            assert!(g.stack[0].targets.is_empty());
            yes(&mut g);
            assert_eq!(g.damage_on(t), 2);
        }
        50847 => {
            let x = put(&mut g, &c.def, H);
            for _ in 0..2 {
                filler(&mut g, B, T::Land, G);
            }
            let y = g.create_object_from_definition(&c.def, B, H);
            g.players[1].mana_pool.add(ironsmith::ManaSymbol::White, 1);
            fund(&mut g, "ww");
            cast(&mut g, x, &mut d);
            yes(&mut g);
            let z = g.players[0].graveyard[0];
            assert_eq!(g.turn.priority_player, Some(A));
            cast(&mut g, z, &mut d);
            assert!(!g.players[0].graveyard.contains(&z));
            assert!(g.players[1].hand.contains(&y));
        }
        50864 => {
            let t = named_a(&mut g, "Stuffy Doll", "stuffy-doll");
            spell(&mut g, &c.def, A, vec![O(t)], 3);
            modes(&mut g, c, vec![1]);
            yes(&mut g);
            assert_eq!(g.damage_on(t), 6);
            assert_eq!(after(&mut g, t), 1);
        }
        50917 => {
            let t = vanilla(&mut g);
            spell(&mut g, &c.def, A, vec![O(t)], 0);
            change(&mut g, t, Modification::SetCardTypes(vec![T::Artifact]));
            yes(&mut g);
            assert_eq!(g.players[0].graveyard.len(), 2);
        }
        50923 => {
            use ironsmith::special_actions::{SpecialAction, TurnFaceUpMethod, can_perform};
            let t = place(&mut g, &c.def, A);
            assert!(g.set_face_down(t));
            put(&mut g, &body(Subtype::Elf, 1, 1).build(), H);
            let action = SpecialAction::TurnFaceUp {
                permanent_id: t,
                method: TurnFaceUpMethod::TurnFaceUpAbility,
            };
            assert!(can_perform(&action, &g, A, &mut First).is_err());
            change(
                &mut g,
                t,
                Modification::RewriteText(
                    ironsmith_core::TextChange::creature_type(Subtype::Zombie, Subtype::Elf)
                        .unwrap(),
                ),
            );
            assert!(can_perform(&action, &g, A, &mut First).is_ok());
        }
        50944 => {
            let s = place(&mut g, &c.def, A);
            let x = place(&mut g, &body(Subtype::Elf, 2, 2).build(), A);
            change(&mut g, x, Modification::SetSubtypes(vec![Subtype::Goblin]));
            let bad = put(&mut g, &body(Subtype::Elf, 3, 3).build(), L);
            let wrong = put(&mut g, &body(Subtype::Goblin, 3, 4).build(), L);
            put(&mut g, &body(Subtype::Goblin, 3, 3).build(), L);
            fund(&mut g, "2");
            d.prefer = vec![x, bad, wrong];
            activate(&mut g, s, &mut d);
            pop(&mut g, &mut d);
            assert!(g.players[0].library.contains(&bad) && g.players[0].library.contains(&wrong));
            assert_eq!(g.battlefield.len(), 2);
            assert!(!g.battlefield.contains(&x));
        }
        50958 => {
            for t in [T::Creature, T::Artifact] {
                let mut h = game();
                let s = place(&mut h, &c.faces[1], A);
                let x = place(&mut h, &plain(t, 1), B);
                h.move_object_by_effect(s, G).unwrap();
                assert_eq!(after(&mut h, s), 1);
                yes(&mut h);
                assert!(!h.battlefield.contains(&x));
                assert_eq!(h.players[1].graveyard.len(), 1);
            }
        }
        50986 => {
            let x = put(&mut g, &c.def, H);
            put(&mut g, &named("Lightning Bolt", "lightning-bolt"), H);
            named_a(
                &mut g,
                "Thalia, Guardian of Thraben",
                "thalia-guardian-of-thraben",
            );
            assert!(offers(&g, x).is_empty());
            fund(&mut g, "1");
            d.targets = vec![O(*g.battlefield.last().unwrap())];
            cast(&mut g, x, &mut d);
            assert_eq!(g.exile.len(), 1);
            assert_eq!(g.players[0].mana_pool.total(), 0);
        }
        _ => unreachable!(),
    }
}
fn pyro(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        51000 | 51013 => {
            place(&mut g, &c.def, A);
            spell(&mut g, &named("Blaze", "blaze"), A, vec![Pl(B)], 0);
            yes(&mut g);
            assert_eq!(g.players[1].life, 20);
        }
        51001 | 51014 => {
            place(&mut g, &c.def, A);
            let a = vanilla(&mut g);
            let b = fighter(&mut g, B, Subtype::Elf);
            spell(&mut g, &named("Pyroclasm", "pyroclasm"), A, vec![], 0);
            yes(&mut g);
            for t in [a, b] {
                assert_eq!(g.damage_on(t), 4);
            }
        }
        51002 | 51015 => {
            let s = place(&mut g, &c.def, A);
            let t = spell(
                &mut g,
                &named("Lightning Bolt", "lightning-bolt"),
                A,
                vec![Pl(B)],
                0,
            );
            yes(&mut g);
            assert_eq!(g.players[1].life, 15);
            let hist = &g.turn_store.turn_history;
            assert!(hist.source_dealt_damage_to_player_this_turn(t, None, B));
            assert!(!hist.source_dealt_damage_to_player_this_turn(s, None, B));
        }
        51016 | 51017 => {
            let s = place(&mut g, &c.def, A);
            put(&mut g, &named("Blaze", "blaze"), H);
            if c.id == 51017 {
                put(&mut g, &plain(T::Artifact, 3), H);
            }
            fund(&mut g, "3");
            activate(&mut g, s, &mut d);
            let n = if c.id == 51017 { 2 } else { 1 };
            assert_eq!(d.seen, vec![(A, n, 0)]);
            let id = g.players[0].graveyard[0];
            let mv = if g.current_name(id).unwrap() == "Blaze" {
                1
            } else {
                3
            };
            yes(&mut g);
            assert_eq!(g.players[1].life, 20 - mv);
        }
        51018 => {
            let x = vanilla(&mut g);
            let y = fighter(&mut g, B, Subtype::Human);
            spell(&mut g, &c.def, A, vec![O(y)], 0);
            yes(&mut g);
            let z = fighter(&mut g, B, Subtype::Coward);
            let w = fighter(&mut g, B, Subtype::Human);
            go(&mut g, &[x]);
            assert!(!legal(&g, &[(z, x)]));
            assert!(legal(&g, &[(w, x)]));
            change(&mut g, w, Modification::SetSubtypes(vec![Subtype::Coward]));
            assert!(!legal(&g, &[(w, x)]));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "pro" => pro(c),
        "psychic" => psychic(c),
        "pulse" => pulse(c),
        "puppet" => puppet(c),
        "purge" => purge(c),
        "pyro" => pyro(c),
        _ => unreachable!(),
    }
}
